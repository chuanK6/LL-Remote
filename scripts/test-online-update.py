"""Test the Windows update handoff with two tiny programs and an isolated HKCU registration."""
import base64
import importlib.util
import os
from pathlib import Path
import shutil
import subprocess
import time
import uuid
import winreg

SCRIPTS = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location('delivery', SCRIPTS / 'build-delivery.py')
delivery = importlib.util.module_from_spec(spec)
spec.loader.exec_module(delivery)
WORK = SCRIPTS.parent / '.work'
SUFFIX = uuid.uuid4().hex
ROOT = WORK / ('online-test-' + SUFFIX)
REG = r'Software\LLRemote-UpdateTest-' + SUFFIX
REAL = r'Software\Microsoft\Windows\CurrentVersion\Uninstall\LL远程'
TARGET = ROOT / '安装 & 测试'
EXE = TARGET / 'LLRemote.exe'
CSC = Path(os.environ['WINDIR']) / 'Microsoft.NET/Framework64/v4.0.30319/csc.exe'
PS = Path(os.environ['WINDIR']) / 'System32/WindowsPowerShell/v1.0/powershell.exe'


def isolated_source(name):
    text = (SCRIPTS / 'installer' / name).read_text(encoding='utf-8-sig')
    if text.count(REAL) != 1:
        raise RuntimeError('Expected one installation key in ' + name)
    return text.replace(REAL, REG)


def build(version, code):
    stage = ROOT / version
    (stage / 'engines').mkdir(parents=True)
    for path in ('component-manifest.json', 'engines/manifest.json'):
        (stage / path).write_text('{}')
    source = ROOT / 'fixture.cs'
    source.write_text('using System; using System.IO; class Test { static void Main() {' + code + '} }')
    target = 'exe' if version == '0.0.1' else 'winexe'
    subprocess.run([CSC, '/nologo', '/target:' + target, '/out:' + str(stage / 'LLRemote.exe'), source],
                   check=True, creationflags=subprocess.CREATE_NO_WINDOW)
    delivery.VERSION = version
    files = {p.relative_to(stage).as_posix(): p for p in stage.rglob('*') if p.is_file()}
    delivery.installer(stage, files, version, delivery.compiler())
    return ROOT / f'LLRemote-Setup-x64-{version}.exe'


def run():
    # Never download WebView2 or change a real installation as part of this test.
    webview = r'Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}'
    for hive, prefix in [(winreg.HKEY_LOCAL_MACHINE, 'Software\\WOW6432Node\\'),
                         (winreg.HKEY_CURRENT_USER, 'Software\\')]:
        try:
            with winreg.OpenKey(hive, prefix + webview) as key:
                if winreg.QueryValueEx(key, 'pv')[0] not in ('', '0.0.0.0'):
                    break
        except FileNotFoundError:
            pass
    else:
        raise RuntimeError('A system WebView2 runtime is required.')
    delivery.SCRIPTS = delivery.OUT = ROOT
    (ROOT / 'installer').mkdir()
    for file in ('LLRemote.nsi', 'Maintenance.ps1'):
        text = isolated_source(file)
        if file.endswith('.nsi'):
            text = text.replace('Local\\LLRemoteSetup-cn.llremote.desktop', 'Local\\LLTest-' + SUFFIX)
        (ROOT / 'installer' / file).write_text(text, encoding='utf-8-sig')
    old = build('0.0.1', 'Console.ReadLine();')
    new = build('0.0.2', 'File.WriteAllText("started.txt", "new");')
    subprocess.run(f'"{old}" /S /NS /D={TARGET}', check=True, timeout=60)
    before = delivery.digest(EXE)
    assert before == delivery.digest(ROOT / '0.0.1/LLRemote.exe')
    marker = TARGET / 'started.txt'
    user_file = TARGET / 'untouched.txt'
    user_file.write_text('keep')
    script = isolated_source('Update.ps1')
    # Avoid interactive error messages in the test harness.
    script = script.replace('if ($committed) {', 'if ($false) {')
    script = script.replace('    exit 1\n} finally', "    [Console]::Error.WriteLine($_.Exception.Message)\n    exit 1\n} finally")
    script = script.replace('$start.UseShellExecute = $false', '$start.UseShellExecute = $false\n    $start.WindowStyle = "Hidden"')
    encoded = base64.b64encode(script.encode('utf-16le')).decode()
    with subprocess.Popen([EXE], stdin=subprocess.PIPE, creationflags=subprocess.CREATE_NO_WINDOW) as parent:
        for case in ('bad-hash', 'cancel', 'upgrade'):
            setup = ROOT / ('LLRemote-Update-' + uuid.uuid4().hex + '.exe')
            shutil.copyfile(new, setup)
            env = dict(os.environ, TEMP=str(ROOT), TMP=str(ROOT), LL_UPDATE_EXE=str(EXE),
                       LL_UPDATE_SETUP=str(setup), LL_UPDATE_PARENT=str(parent.pid),
                       LL_UPDATE_FROM='0.0.1', LL_UPDATE_TO='0.0.2',
                       LL_UPDATE_SHA256=delivery.digest(new) if case != 'bad-hash' else '0' * 64)
            with subprocess.Popen([PS, '-NoLogo', '-NoProfile', '-NonInteractive', '-EncodedCommand', encoded],
                                  stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                                  env=env, cwd=PS.parents[2], creationflags=subprocess.CREATE_NO_WINDOW) as helper:
                ready = helper.stdout.readline().strip()
                if case == 'bad-hash':
                    assert not ready and helper.wait(timeout=15) != 0
                else:
                    if ready != b'READY':
                        raise RuntimeError('Helper did not become ready: ' + str(helper.stderr.read()[:300]))
                    if case == 'upgrade':
                        helper.stdin.write(b'INSTALL\n')
                        helper.stdin.flush()
                        time.sleep(0.4)
                        assert not marker.exists() and helper.poll() is None
                        parent.stdin.close()
                        parent.wait(timeout=5)
                    helper.stdin.close()
                    if helper.wait(timeout=90) != 0:
                        raise RuntimeError('Update failed: ' + str(helper.stderr.read()[:300]))
                assert not setup.exists() and user_file.read_text() == 'keep'
                if case != 'upgrade':
                    assert not marker.exists() and delivery.digest(EXE) == before
    for _ in range(60):
        if marker.exists():
            break
        time.sleep(0.1)
    assert marker.read_text() == 'new'
    assert delivery.digest(EXE) == delivery.digest(ROOT / '0.0.2/LLRemote.exe')
    print('Verified bad digest, cancellation, parent wait, update in place, automatic restart and cleanup.')


if __name__ == '__main__':
    delivery.refuse_link(WORK)
    ROOT.mkdir()
    try:
        run()
    finally:
        try:
            winreg.DeleteKey(winreg.HKEY_CURRENT_USER, REG)
        except FileNotFoundError:
            pass
        if ROOT.resolve() != WORK.resolve() / ('online-test-' + SUFFIX):
            raise RuntimeError('Unexpected test root')
        delivery.refuse_link(ROOT)
        for child in ROOT.rglob('*'):
            delivery.refuse_link(child)
        shutil.rmtree(ROOT)
