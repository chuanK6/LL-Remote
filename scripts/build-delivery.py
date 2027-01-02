"""Make both Windows distributions from the same clean, verified release build."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import stat
import subprocess
import sys
import zipfile

from PIL import Image, ImageDraw


ROOT = Path(__file__).resolve().parents[1]
SCRIPTS = ROOT / 'scripts'
OUT = ROOT / '.work/package-current'
VERSION = json.loads((ROOT / 'package.json').read_bytes())['version']


def digest(path):
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def checksum(path):
    value = digest(path)
    path.with_name(path.name + '.sha256.txt').write_text(
        f'{value}  {path.name}\n', encoding='ascii', newline='\n')
    print(f'{path.name}  {value}', flush=True)


def refuse_link(path):
    if os.path.lexists(path) and path.lstat().st_file_attributes & stat.FILE_ATTRIBUTE_REPARSE_POINT:
        raise ValueError(f'Delivery paths must not contain links: {path.name}')


def compiler():
    choices = [os.getenv('MAKENSIS'), shutil.which('makensis.exe'),
               Path(os.environ['LOCALAPPDATA']) / 'tauri/NSIS/makensis.exe',
               Path(os.environ['ProgramFiles(x86)']) / 'NSIS/makensis.exe']
    for path in choices:
        if path and Path(path).is_file():
            return Path(path).resolve()
    raise SystemExit('Install NSIS 3 Unicode or set MAKENSIS to makensis.exe.')


def archive_portable(stage, files):
    archive = stage.with_name(stage.name + '.zip')
    refuse_link(archive)
    refuse_link(archive.with_name(archive.name + '.sha256.txt'))
    with zipfile.ZipFile(archive, 'w', zipfile.ZIP_DEFLATED, compresslevel=6) as z:
        z.mkdir(stage.name + '/Data/')
        for name, path in files.items():
            z.write(path, f'{stage.name}/{name}')
    # Read every decompressed entry to EOF (CRC check) and compare to the clean files.
    with zipfile.ZipFile(archive) as z:
        expected = [f'{stage.name}/Data/', *(f'{stage.name}/{name}' for name in files)]
        if z.namelist() != expected:
            raise ValueError('Portable ZIP inventory changed')
        for name, path in files.items():
            with z.open(f'{stage.name}/{name}') as stream:
                if hashlib.file_digest(stream, 'sha256').hexdigest() != digest(path):
                    raise ValueError('ZIP contents differ from the clean package')
    print(f'ZIP read back and verified: {len(files)} files and empty Data/', flush=True)
    checksum(archive)


def branding(build):
    """Generate standard MUI2 bitmaps using the same artwork as the application."""
    with Image.open(ROOT / 'src-tauri/icons/logo.png') as source:
        logo = source.convert('RGBA')
    header = Image.new('RGB', (150, 57), 'white')
    small = logo.resize((54, 54), Image.Resampling.LANCZOS)
    header.paste(small, (82, 1), small)
    header.save(build / 'header.bmp')
    side = Image.new('RGB', (164 * 3, 314 * 3))
    pen = ImageDraw.Draw(side)
    for y in range(side.height):
        t = y / side.height
        pen.line((0, y, side.width, y), fill=(8, round(24 + t * 38), round(61 + t * 92)))
    for i in range(8):
        pen.ellipse((-1100 - i * 26, 560 + i * 13, 670 + i * 22, 1520 + i * 13),
                    outline=(26, 97 + i * 6, 192 + i * 5), width=2)
    mark = logo.resize((354, 354), Image.Resampling.LANCZOS)
    side.paste(mark, (69, 206), mark)
    side.resize((164, 314), Image.Resampling.LANCZOS).save(build / 'welcome.bmp')


def quote_nsis(value):
    text = str(value)
    if any(c in text for c in '"\n\r'):
        raise ValueError('Invalid NSIS file path')
    return '"' + text.replace('$', '$$') + '"'


def installer(stage, files, delivery, makensis):
    build = OUT / 'nsis'
    refuse_link(build)
    build.mkdir(exist_ok=True)
    for item in build.iterdir():
        refuse_link(item)
    branding(build)
    setup = OUT / f'LLRemote-Setup-x64-{delivery}.exe'
    for item in (setup, setup.with_name(setup.name + '.sha256.txt')):
        refuse_link(item)
    manifest = json.loads(files['component-manifest.json'].read_bytes())
    manifest.update(portable=False, delivery='nsis-current-user')
    (build / 'component-manifest.json').write_text(
        json.dumps(manifest, ensure_ascii=False, indent=2) + '\n', encoding='utf-8')
    (build / 'README.md').write_text(
        f"""# LL远程 {delivery} · Windows 安装版

从开始菜单打开 LL远程，接受 Windows 管理员授权。请使用系统 Evergreen WebView2。
当前用户的设置、配对和凭据保存在 %LOCALAPPDATA%\\LLRemote。跨电脑或 Windows 用户需重新认证。
在「设置 → 组件与存储」检查更新。在线更新会退出 LL远程，安装完成后自动打开。
手动升级前请从托盘完全退出，运行新版安装程序。可在 Windows 已安装的应用中卸载，默认保留资料。
第三方许可和版权声明见 licenses/THIRD-PARTY-NOTICES.md。对应源码单独提供为 LLRemote-Sources-{delivery}.zip。

https://github.com/chuanK6/LL-Remote
""", encoding='utf-8')
    payload = {name: path for name, path in files.items() if name != 'portable.flag'}
    for name in ('README.md', 'component-manifest.json'):
        payload[name] = build / name
    inventory = {'product': 'cn.llremote.desktop', 'version': VERSION, 'files': []}
    instructions = []
    last = None
    for name, source in sorted(payload.items()):
        relative = Path(name)
        if relative.parent != last:
            folder = '' if relative.parent == Path('.') else '\\' + str(relative.parent)
            instructions.append('SetOutPath "$PLUGINSDIR\\payload' + folder.replace('$', '$$') + '"')
            last = relative.parent
        instructions.append('File ' + quote_nsis(source))
        inventory['files'].append({'path': str(relative), 'sha256': digest(source)})
    # This list is embedded independently in the uninstaller. Uninstallation
    # must not trust a writable list of files supplied by an installation.
    index = build / 'install-files.json'
    index.write_text(json.dumps(inventory, ensure_ascii=False, separators=(',', ':')), encoding='utf-8')
    (build / 'payload.nsh').write_text('\n'.join(instructions) + '\n', encoding='utf-8-sig')
    size = sum(file.stat().st_size for file in payload.values()) // 1024
    defines = dict(VERSION=VERSION, DELIVERY=delivery, SETUP=setup, ICON=ROOT / 'src-tauri/icons/icon.ico',
                   INVENTORY_SHA256=digest(index), SIZE_KB=size)
    (build / 'settings.nsh').write_text(
        ''.join(f'!define LL_{key} {quote_nsis(value)}\n' for key, value in defines.items()),
        encoding='utf-8-sig')
    subprocess.run([makensis, '/V3', '/NOCD', SCRIPTS / 'installer/LLRemote.nsi'], cwd=build, check=True)
    if not setup.is_file() or not setup.stat().st_size:
        raise ValueError('NSIS did not produce an installer')
    checksum(setup)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--trial', help='Optional delivery suffix (v1, v2, ...)')
    parser.add_argument('--installer-only', action='store_true', help='Recheck existing stage and rebuild only the installer')
    args = parser.parse_args()
    if not re.fullmatch(r'\d+\.\d+\.\d+', VERSION) or args.trial and not re.fullmatch(r'v[1-9]\d*', args.trial):
        parser.error('Invalid delivery version or trial suffix')
    delivery = VERSION + ('-' + args.trial if args.trial else '')
    stage = OUT / f'LLRemote-Portable-x64-{delivery}'
    sources = OUT / f'LLRemote-Sources-{delivery}.zip'
    makensis = compiler()
    for path in (OUT.parent, OUT, stage, sources, sources.with_name(sources.name + '.sha256.txt')):
        refuse_link(path)
    if not args.installer_only:
        subprocess.run(['powershell.exe', '-NoProfile', '-ExecutionPolicy', 'Bypass', '-File',
                        SCRIPTS / 'package.ps1', '-Portable', '-OutputRoot', '.work/package-current',
                        *(['-TrialSuffix', args.trial] if args.trial else [])], cwd=ROOT, check=True)
    subprocess.run([sys.executable, SCRIPTS / 'verify-bundle.py', stage, '--reference', ROOT,
                    '--require-clean-data', '--kind', 'portable', '--sources', sources], check=True)
    files = {path.relative_to(stage).as_posix(): path for path in sorted(stage.rglob('*')) if path.is_file()}
    if not args.installer_only:
        archive_portable(stage, files)
    installer(stage, files, delivery, makensis)


if __name__ == '__main__':
    main()
