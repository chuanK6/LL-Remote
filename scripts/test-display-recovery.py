"""Check the real Windows Moonlight CLI against a loopback-only 503 fixture."""
from contextlib import ExitStack
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
import os
import shutil
import ssl
import subprocess
import sys
import tempfile
import threading
import uuid


ROOT = Path(__file__).resolve().parents[1]
QUIET = dict(stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
             creationflags=subprocess.CREATE_NO_WINDOW)


def check(moonlight, verb, http_error):
    requests = []
    host = str(uuid.uuid4())

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *args):
            # Never log request parameters.
            pass

        def do_GET(self):
            path = self.path.split('?', 1)[0]
            if path not in ['/serverinfo', '/applist', '/resume', '/launch']:
                self.send_error(404)
                return
            requests.append((path, isinstance(self.connection, ssl.SSLSocket)))
            if path == '/serverinfo':
                busy = verb == 'resume'
                content = (
                    f'<hostname>Test</hostname><uniqueid>{host}</uniqueid>'
                    f'<HttpsPort>{tls.server_port}</HttpsPort><PairStatus>1</PairStatus>'
                    f'<currentgame>{int(busy)}</currentgame>'
                    f'<state>SUNSHINE_SERVER_{"BUSY" if busy else "FREE"}</state>'
                    '<appversion>7.1.431.0</appversion><GfeVersion>3.23.0.74</GfeVersion>'
                    '<mac>00:00:00:00:00:00</mac><ServerCodecModeSupport>1</ServerCodecModeSupport>'
                )
            elif path == '/applist':
                content = '<App><AppTitle>Desktop</AppTitle><ID>1</ID><IsHdrSupported>0</IsHdrSupported></App>'
            else:
                content = ''
            failed = path in ('/resume', '/launch')
            if failed and http_error:
                body = b'Service unavailable'
            else:
                body = f'<root status_code="{503 if failed else 200}" status_message="test">{content}</root>'.encode()
            self.send_response(503 if failed and http_error else 200)
            self.send_header('Content-Type', 'application/xml')
            self.send_header('Content-Length', str(len(body)))
            self.end_headers()
            self.wfile.write(body)

    with tempfile.TemporaryDirectory(prefix='ll-wake-') as directory, ExitStack() as stack:
        tmp = Path(directory)
        cert, key = tmp / 'test.crt', tmp / 'test.key'
        openssl = shutil.which('openssl') or Path(shutil.which('git')).parents[1] / 'usr/bin/openssl.exe'
        subprocess.run([openssl, 'req', '-x509', '-newkey', 'rsa:2048', '-nodes', '-subj', '/CN=localhost',
                        '-days', '1', '-keyout', key, '-out', cert], check=True, **QUIET)
        tcp, tls = [stack.enter_context(ThreadingHTTPServer(('127.0.0.1', 0), Handler)) for _ in range(2)]
        context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        context.load_cert_chain(cert, key)
        tls.socket = context.wrap_socket(tls.socket, server_side=True)
        for server in [tcp, tls]:
            threading.Thread(target=server.serve_forever, daemon=True).start()
            stack.callback(server.shutdown)
        config = tmp / 'Moonlight Game Streaming Project/Moonlight.ini'
        config.parent.mkdir()
        pem = cert.read_text().replace('\n', '\\n')
        config.write_text(f'[hosts]\nsize=1\n1\\hostname=Test\n1\\uuid={host}\n'
                          f'1\\manualaddress=127.0.0.1\n1\\manualport={tcp.server_port}\n1\\srvcert=@ByteArray({pem})\n')
        env = {k: v for k, v in os.environ.items() if not k.startswith('LLREMOTE_')}
        env.update(LLREMOTE_DISPLAY_RECOVERY='1', LLREMOTE_MOONLIGHT_DATA_DIR=str(tmp),
                   LLREMOTE_TARGET_UUID=host, LLREMOTE_EXACT_ADDRESS='stream', QT_QPA_PLATFORM='offscreen',
                   QT_QPA_PLATFORM_PLUGIN_PATH=str(ROOT / '.tools/Qt/6.12.0/msvc2022_64/plugins/platforms'),
                   QT_QUICK_BACKEND='software')
        result = subprocess.run([moonlight, 'stream', f'127.0.0.1:{tcp.server_port}', 'Desktop',
                                 '--no-quit-after', '--resolution', '1280x720', '--video-codec', 'H.264'],
                                env=env, cwd=tmp, timeout=20, **QUIET)
        launches = [item for item in requests if item[0] in ('/launch', '/resume')]
        if result.returncode != 75 or launches != [('/' + verb, True)]:
            raise RuntimeError(f'Unexpected exit {result.returncode}, launch requests {launches}')
        print(verb, 'HTTP' if http_error else 'XML', '503 returned to LL without user interaction')


if __name__ == '__main__':
    executable = Path(sys.argv[1]).resolve() if len(sys.argv) > 1 else ROOT / 'engines/Moonlight/Moonlight.exe'
    for operation in ['launch', 'resume']:
        for http in [False, True]:
            check(executable, operation, http)
