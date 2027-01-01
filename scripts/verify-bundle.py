from pathlib import Path
import pefile, json, os, sys, hashlib, argparse, zipfile, struct, stat, io
import xml.etree.ElementTree as ET

parser = argparse.ArgumentParser(description='Verify native imports, pinned engines, and optional complete package resource hashes.')
parser.add_argument('root', nargs='?', default='.')
parser.add_argument('--reference', help='Compare all packaged engine and runtime files with this build workspace.')
parser.add_argument('--require-clean-data', action='store_true', help='Require a distribution with an empty Data directory and no native user configuration.')
parser.add_argument('--sources', help='Verify the matching companion source ZIP.')
parser.add_argument('--kind', choices=['portable', 'installed'], help='Require an exact distribution layout.')
args = parser.parse_args()
root = Path(args.root).resolve()
if args.kind:
    if not args.reference:
        parser.error('--kind requires --reference')
    for entry in [Path(args.root), *root.rglob('*')]:
        if entry.lstat().st_file_attributes & stat.FILE_ATTRIBUTE_REPARSE_POINT:
            raise SystemExit('Refusing a linked distribution file or directory')
engines = root / 'engines'
windows = Path(os.environ.get('WINDIR', 'C:/Windows'))
directories = [root, engines / 'Moonlight', engines / 'Sunshine', engines / 'Jiaoyuelian']
virtual_driver = root / 'component-tools/VirtualDisplayDriver'
if virtual_driver.exists():
    directories.append(virtual_driver)
runtime = root / 'runtimes' / 'WebView2'
missing = []
package_manifest_path = root / 'component-manifest.json'
package_metadata = json.loads(package_manifest_path.read_text(encoding='utf-8-sig')) if package_manifest_path.is_file() else {}
lean_layout = package_metadata.get('packaging', {}).get('layoutVersion') == 2
license_directory = 'licenses' if lean_layout else 'notices'
if lean_layout:
    for name in ['docs', 'notices']:
        if (root / name).exists():
            missing.append({'resource': name, 'error': 'Retired directory must not be included in the lean package'})
    for name in ['Moonlight-GPLv3.txt', 'Sunshine-GPLv3.txt', 'THIRD-PARTY-NOTICES.md',
                 'VirtualDisplayDriver-LICENSE.txt', 'Qt/GPL-3.0-only.txt', 'Qt/LGPL-3.0-only.txt']:
        if not (root / 'licenses' / name).is_file():
            missing.append({'resource': 'licenses/' + name, 'error': 'Third-party license or notice missing'})
    wallpapers = package_metadata.get('privacyWallpapers', {})
    expected_names = {f'{index}.png' for index in range(1, 14)}
    wallpaper_root = root / 'component-tools/privacy-wallpapers'
    if wallpapers.get('count') != 13 or wallpapers.get('format') != 'png' or set(wallpapers.get('sha256', {})) != expected_names:
        missing.append({'resource': 'privacyWallpapers', 'error': 'Expected 13 pinned PNG wallpapers'})
    for name, expected_hash in wallpapers.get('sha256', {}).items():
        path = wallpaper_root / name
        if name not in expected_names or not path.is_file():
            missing.append({'resource': 'privacyWallpapers', 'error': 'Pinned wallpaper missing or invalid name'})
            continue
        data = path.read_bytes()
        if hashlib.sha256(data).hexdigest() != expected_hash or len(data) < 24 or data[:8] != b'\x89PNG\r\n\x1a\n' or min(struct.unpack('>II', data[16:24])) < 1:
            missing.append({'resource': 'component-tools/privacy-wallpapers/' + name, 'error': 'Wallpaper hash or PNG dimensions invalid'})
private_extensions = {'.pem','.key','.p12','.pfx','.log','.ini','.bak','.dmp','.dpapi'}
private_names = {'config','sunshine_state.json','preferences.json','devices.json','sunshine.conf'}
def private_engine_file(path, base):
    relative = path.relative_to(base)
    return path.suffix.lower() in private_extensions or path.name.lower() in private_names or any(part.lower() in {'config','data','credentials','logs','cache','webview2'} for part in relative.parts[:-1])
if args.kind:
    portable = args.kind == 'portable'
    expected_version = json.loads((Path(args.reference) / 'package.json').read_bytes())['version']
    if (not lean_layout or package_metadata.get('version') != expected_version
            or package_metadata.get('portable') is not portable
            or package_metadata.get('delivery') != ('unpacked-directory' if portable else 'nsis-current-user')
            or package_metadata.get('windows', {}).get('requestedExecutionLevel') != 'requireAdministrator'
            or package_metadata.get('webview2') != {'mode': 'system-evergreen', 'bundled': False}
            or (root / 'portable.flag').exists() != portable or (root / 'Data').exists() != portable):
        missing.append({'resource': 'component-manifest.json', 'error': 'Version, mode or directory layout mismatch'})
    if portable and (not (root / 'portable.flag').is_file() or not (root / 'Data').is_dir()):
        missing.append({'resource': 'portable.flag', 'error': 'Portable layout incomplete'})
    if not portable and (not (root / 'uninstall.exe').is_file() or not (root / 'install-files.json').is_file()):
        missing.append({'resource': 'uninstall.exe', 'error': 'Installed maintenance files missing'})
if args.require_clean_data:
    if any(path.is_file() for path in (root / 'Data').rglob('*')):
        missing.append({'resource':'Data', 'error':'The distribution contains local application data'})
    if (root / 'config').exists():
        missing.append({'resource':'config', 'error':'Root user configuration must not be distributed'})
    for path in root.rglob('*'):
        if path.is_file() and private_engine_file(path, root):
            missing.append({'error':'Native user configuration must not be distributed'})
if runtime.exists() or (root / 'WebView2').exists():
    missing.append({'resource': 'runtimes/WebView2', 'error': 'The package must use system Evergreen WebView2 and must not ship a browser runtime'})
checked = 0
runtime_checked = 0
directory_cache = {}
application = root / 'LLRemote.exe'
if application.is_file():
    executable = pefile.PE(str(application))
    manifests = []
    resources = getattr(executable, 'DIRECTORY_ENTRY_RESOURCE', None)
    for resource in (resources.entries if resources else []):
        if resource.id == 24:
            for item in resource.directory.entries:
                for language in item.directory.entries:
                    data = language.data.struct
                    manifests.append(executable.get_data(data.OffsetToData, data.Size))
    try:
        if len(manifests) != 1:
            raise ValueError('The application must have one Windows manifest')
        application_manifest = ET.fromstring(manifests[0])
        package_manifest = root / 'component-manifest.json'
        if package_manifest.is_file():
            expected = json.loads(package_manifest.read_text(encoding='utf-8-sig')).get('windows', {}).get('requestedExecutionLevel')
            level = application_manifest.find('.//{urn:schemas-microsoft-com:asm.v3}requestedExecutionLevel')
            if expected and (level is None or level.get('level') != expected):
                raise ValueError('Windows execution level does not match the package manifest')
    except (ET.ParseError, ValueError) as error:
        missing.append({'binary': 'LLRemote.exe', 'error': str(error)})
    executable.close()
def names_in(directory):
    if directory not in directory_cache:
        directory_cache[directory] = {p.name.lower() for p in directory.iterdir() if p.is_file()} if directory.is_dir() else set()
    return directory_cache[directory]

for directory in directories:
    for path in directory.iterdir() if directory == root else directory.rglob('*'):
        if not path.is_file() or path.suffix.lower() not in ['.exe', '.dll']:
            continue
        checked += 1
        runtime_checked += int(directory == runtime)
        try:
            binary = pefile.PE(str(path), fast_load=True)
            binary.parse_data_directories(directories=[pefile.DIRECTORY_ENTRY['IMAGE_DIRECTORY_ENTRY_IMPORT']])
            system = windows / ('SysWOW64' if binary.FILE_HEADER.Machine == 0x14c else 'System32')
            search = [path.parent, directory, root, system]
            for entry in getattr(binary, 'DIRECTORY_ENTRY_IMPORT', []):
                name = entry.dll.decode(errors='replace').lower()
                if name.startswith(('api-ms-', 'ext-ms-')) or any(name in names_in(candidate) for candidate in search):
                    continue
                missing.append({'binary': str(path.relative_to(root)), 'dependency': name})
            binary.close()
        except pefile.PEFormatError:
            pass
manifest = json.loads((engines / 'manifest.json').read_text(encoding='utf-8-sig'))
for component in ['moonlight', 'sunshine', 'jiaoyuelian']:
    entry = manifest[component]
    executable = engines / entry['executable']
    if not executable.is_file() or hashlib.sha256(executable.read_bytes()).hexdigest().lower() != entry['sha256'].lower():
        missing.append({'component': component, 'error': 'Pinned executable hash mismatch'})
compared = 0
virtual_manifest = root / 'component-tools/virtual-display-package.json'
if virtual_manifest.exists():
    virtual_pin = json.loads(virtual_manifest.read_text(encoding='utf-8-sig'))
    for name, expected_hash in virtual_pin['files'].items():
        packaged = virtual_driver / name
        if not packaged.is_file() or hashlib.sha256(packaged.read_bytes()).hexdigest().lower() != expected_hash.lower():
            missing.append({'resource': 'component-tools/VirtualDisplayDriver/' + name, 'error': 'Pinned virtual display package mismatch'})
    for relative in ['component-tools/ConfigureVirtualDisplay.ps1', 'component-tools/VirtualDisplayDevice.cs',
                     'component-tools/VirtualDisplayTopology.cs', license_directory + '/VirtualDisplayDriver-LICENSE.txt']:
        if not (root / relative).is_file():
            missing.append({'resource': relative, 'error': 'Virtual display integration resource missing'})
    legacy_manifest = root / 'component-tools/virtual-display-win10-package.json'
    if not legacy_manifest.is_file():
        missing.append({'resource': 'component-tools/virtual-display-win10-package.json', 'error': 'Windows 10 virtual display manifest missing'})
    else:
        legacy_pin = json.loads(legacy_manifest.read_text(encoding='utf-8-sig'))
        for name, expected_hash in legacy_pin['files'].items():
            packaged = virtual_driver / 'Windows10' / name
            if not packaged.is_file() or hashlib.sha256(packaged.read_bytes()).hexdigest().lower() != expected_hash.lower():
                missing.append({'resource': 'component-tools/VirtualDisplayDriver/Windows10/' + name, 'error': 'Windows 10 virtual display package mismatch'})
nsis_marker_accepted = False
if args.reference:
    reference = Path(args.reference).resolve()
    pairs = [(reference / 'src-tauri/target/release/LLRemote.exe', root / 'LLRemote.exe'),
             (reference / 'LLRemote.EngineHost.exe', root / 'LLRemote.EngineHost.exe')]
    if virtual_manifest.exists():
        pairs.extend((reference / relative, root / relative) for relative in [
            'component-tools/ConfigureVirtualDisplay.ps1', 'component-tools/VirtualDisplayDevice.cs',
            'component-tools/VirtualDisplayTopology.cs', 'component-tools/virtual-display-package.json'])
        pairs.append((reference / 'notices/VirtualDisplayDriver-LICENSE.txt', root / license_directory / 'VirtualDisplayDriver-LICENSE.txt'))
        pairs.extend((reference / 'component-tools/VirtualDisplayDriver' / name, virtual_driver / name)
                     for name in virtual_pin['files'])
        pairs.append((reference / 'component-tools/virtual-display-win10-package.json', legacy_manifest))
        if legacy_manifest.is_file():
            pairs.extend((reference / 'component-tools/VirtualDisplayDriver/Windows10' / name, virtual_driver / 'Windows10' / name)
                         for name in legacy_pin['files'])
    for source, target in [(reference / 'engines', engines),
                           (reference / 'runtimes/VC/x64', root)]:
        pairs.extend((path, target / path.relative_to(source)) for path in source.rglob('*') if path.is_file() and not (source == reference / 'engines' and private_engine_file(path, source)))
    if lean_layout:
        pairs.extend((reference / 'component-tools/privacy-wallpapers' / name, root / 'component-tools/privacy-wallpapers' / name) for name in expected_names)
        notice_root = reference / 'notices'
        pairs.extend((path, root / 'licenses' / path.relative_to(notice_root)) for path in notice_root.rglob('*')
                     if path.is_file() and path.name != 'README.md' and 'sources' not in path.relative_to(notice_root).parts)
    if args.kind:
        pairs.extend((path, root / path.relative_to(reference)) for path in (reference / 'component-tools').rglob('*') if path.is_file())
        pairs.append((reference / 'CHANGELOG.md', root / 'CHANGELOG.md'))
        pairs = list(dict.fromkeys(pairs))
        expected_files = {target.relative_to(root).as_posix() for _, target in pairs}
        expected_files.update(['README.md', 'component-manifest.json'])
        expected_files.update(['portable.flag'] if portable else ['uninstall.exe', 'install-files.json'])
        actual_files = {path.relative_to(root).as_posix() for path in root.rglob('*') if path.is_file()}
        if actual_files != expected_files:
            missing.append({'error': 'Unexpected or missing files in distribution', 'count': len(actual_files ^ expected_files)})
        if not portable:
            index = json.loads((root / 'install-files.json').read_bytes())
            contents = expected_files - {'uninstall.exe', 'install-files.json'}
            indexed = {entry['path'].replace('\\', '/'): entry['sha256'] for entry in index['files']}
            if (index.get('product') != 'cn.llremote.desktop' or index.get('version') != expected_version
                    or set(indexed) != contents or len(index['files']) != len(contents)
                    or any(hashlib.sha256((root / name).read_bytes()).hexdigest() != indexed[name] for name in contents)):
                missing.append({'error': 'Installed file ownership list differs from actual payload'})
    def digest(path):
        value = hashlib.sha256()
        with path.open('rb') as stream:
            for chunk in iter(lambda: stream.read(1024 * 1024), b''):
                value.update(chunk)
        return value.digest()
    for source, target in pairs:
        compared += 1
        matches = target.is_file() and digest(source) == digest(target)
        if not matches and not args.kind and target == root / 'LLRemote.exe' and target.is_file():
            source_bytes, target_bytes = source.read_bytes(), target.read_bytes()
            marker = b'__TAURI_BUNDLE_TYPE_VAR_UNK'
            matches = source_bytes.count(marker) == 1 and source_bytes.replace(marker, b'__TAURI_BUNDLE_TYPE_VAR_NSS', 1) == target_bytes
            nsis_marker_accepted = matches
        if not matches:
            missing.append({'resource': str(target.relative_to(root)), 'error': 'Build resource missing or hash mismatch'})
sources_verified = False
if args.sources:
    source_archive = Path(args.sources).resolve()
    try:
        if lean_layout and source_archive.name != package_metadata['packaging']['sources']:
            raise ValueError('Companion source archive name does not match package metadata')
        with zipfile.ZipFile(source_archive) as archive:
            if archive.testzip() is not None:
                raise ValueError('Companion source ZIP CRC mismatch')
            source_pins = json.loads(archive.read('sources/manifest.json').decode('utf-8-sig'))
            for pin in source_pins:
                if Path(pin['file']).name != pin['file']:
                    raise ValueError('Source manifest contains an invalid filename')
                data = archive.read('sources/' + pin['file'])
                if len(data) != pin['bytes'] or hashlib.sha256(data).hexdigest() != pin['sha256']:
                    raise ValueError('Corresponding source hash mismatch')
                if args.reference and data != (Path(args.reference) / 'notices/sources' / pin['file']).read_bytes():
                    raise ValueError('Source archive does not match workspace inputs')
                if args.kind:
                    with zipfile.ZipFile(io.BytesIO(data)) as nested:
                        if nested.testzip() is not None:
                            raise ValueError('Nested source archive CRC mismatch')
                        if pin['file'].startswith('Moonlight-'):
                            for extension in (reference / 'third-party/moonlight-extension').iterdir():
                                if extension.is_file() and nested.read('LLRemote-extension/' + extension.name) != extension.read_bytes():
                                    raise ValueError('Stale Moonlight extension in companion archive')
        sources_verified = True
    except (OSError, ValueError, KeyError, zipfile.BadZipFile) as error:
        missing.append({'resource': source_archive.name, 'error': str(error)})
if missing:
    print(json.dumps({'checked': checked, 'missing': missing}, ensure_ascii=False, indent=2))
    sys.exit(1)
print(json.dumps({'checkedNativeBinaries': checked, 'bundledWebView2Binaries': runtime_checked, 'webview2Delivery': 'system-evergreen', 'nestedQtPluginsChecked': True, 'pinnedComponentHashesMatch': True, 'resourceFilesCompared': compared, 'nsisBundleMarkerAccepted': nsis_marker_accepted, 'leanPackage': lean_layout, 'sourceArchiveVerified': sources_verified, 'missingDependencies': 0, 'systemBaseline': 'Current local Windows; clean Windows acceptance deferred'}, ensure_ascii=False))
