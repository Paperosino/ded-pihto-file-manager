"""Loopback-only WebDAV acceptance fixture. The client must trust a private test CA."""
from fixture_checks import verify_network_picker
from fixture_checks import fixture_check
import base64
import hashlib
import os
import ssl
import subprocess
import threading
import time
from http.server import BaseHTTPRequestHandler, HTTPServer
from urllib.parse import urlsplit

from private_keyring import isolated


def test_tls(env, case, server_dir=None):
    key = case / 'test.key'
    cert = case / 'test.crt'
    ca = case / 'ca.crt'
    ca_key = case / 'ca.key'
    csr = case / 'test.csr'
    extensions = case / 'server.ext'
    extensions.write_text("subjectAltName=IP:127.0.0.1\nbasicConstraints=critical,CA:FALSE\nextendedKeyUsage=serverAuth\nsubjectKeyIdentifier=hash\nauthorityKeyIdentifier=keyid:always\n")

    def openssl(*args):
        subprocess.run(['openssl', *args], env=env, check=True, capture_output=True, timeout=12)

    openssl('req', '-x509', '-newkey', 'rsa:2048', '-noenc', '-days', '1',
            '-subj', '/CN=Private DAV test root', '-addext', 'basicConstraints=critical,CA:TRUE',
            '-addext', 'subjectKeyIdentifier=hash', '-addext', 'keyUsage=critical,keyCertSign,cRLSign',
            '-keyout', ca_key, '-out', ca)
    openssl('req', '-new', '-newkey', 'rsa:2048', '-noenc', '-subj', '/CN=localhost',
            '-keyout', key, '-out', csr)
    openssl('x509', '-req', '-in', csr, '-CA', ca, '-CAkey', ca_key, '-set_serial', '1',
            '-days', '1', '-extfile', extensions, '-out', cert)
    ca_key.unlink()
    server = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    server.minimum_version = ssl.TLSVersion.TLSv1_2
    if env.get("LANGUAGE") == "ru":
        server.maximum_version = ssl.TLSVersion.TLSv1_2
    elif env.get("LANGUAGE") == "en":
        server.minimum_version = ssl.TLSVersion.TLSv1_3
    server.load_cert_chain(cert, key)
    if server_dir is not None:
        import shutil
        shutil.copyfile(cert, server_dir / "public.crt")
        shutil.copyfile(key, server_dir / "private.key")
        (server_dir / "private.key").chmod(0o600)
    key.unlink()
    return server, ca


def check_tls(stream, env):
    fixture_check(stream.version(), '==', "TLSv1.2" if env["LANGUAGE"] == "ru" else "TLSv1.3")
    cipher = stream.cipher()[0]
    assert "GCM" in cipher or "CHACHA20" in cipher, cipher


def exercise(env, binary, case):
    fixed_length = os.environ.get('HICS_FM_DAV_FIXED') == '1'
    restart_first = os.environ.get('HICS_FM_DAV_RESTART_FIRST') == '1'
    server, ca = test_tls(env, case)
    calls = []
    files = {'/docs/Notes/read%20me.txt': b'Hello from WebDAV'}
    pending = {}
    expected = 'Basic ' + base64.b64encode(b'fixture:sample-only-42').decode()

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *args):
            pass

        def respond(self, code, payload=b''):
            check_tls(self.connection, env)
            self.send_response(code)
            if self.command == 'PUT':
                self.send_header('ETag', '"staged"')
            self.send_header('Content-Length', str(len(payload)))
            self.end_headers()
            self.wfile.write(payload)

        def do_PROPFIND(self):
            request = self.rfile.read(int(self.headers['Content-Length']))
            fixture_check(b'quota-available-bytes' in request and b'quota-used-bytes' in request)
            if self.headers.get('Authorization') != expected:
                calls.append('denied')
                self.respond(401)
                return
            fixture_check(self.headers['Depth'], '==', '1')
            fixture_check(self.path, 'in', ('/docs/', '/docs/Notes/'))
            if calls.count('/docs/') == 3:
                calls.append('outage')
                self.respond(503)
                return
            calls.append(self.path)
            current = {'/docs/Notes/': None} if self.path == '/docs/' else files
            fragments = []
            if calls.count('/docs/') == 1 and self.path == '/docs/':
                # Exercise the streaming path beyond the old 8 MiB response ceiling.
                fragments.append(("<!--" + "x" * 16384 + "-->") * 528)
            if self.path == '/docs/Notes/':
                fragments.append("""<d:response><d:href>/docs/Notes/</d:href><d:propstat><d:prop>
                <d:quota-available-bytes>1073741824</d:quota-available-bytes>
                <d:quota-used-bytes>536870912</d:quota-used-bytes>
                </d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>""")
            for href, content in current.items():
                tag = 'v2' if href.endswith('/remote-copy.txt') and 'replace' in calls else 'v1'
                kind = '<d:collection/>' if content is None else ''
                fragments.append(f"""<d:response><d:href>{href}</d:href><d:propstat><d:prop>
                <d:resourcetype>{kind}</d:resourcetype><d:getetag>"{tag}"</d:getetag></d:prop>
                <d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>""")
            self.respond(207, ('<d:multistatus xmlns:d="DAV:">' + ''.join(fragments) + '</d:multistatus>').encode())

        def do_GET(self):
            if self.path in pending:
                fixture_check(self.headers.get('Authorization') == expected and fixed_length)
                calls.append('verify-stage')
                self.send_response(200)
                self.send_header('ETag', '"staged"')
                self.send_header('Content-Length', str(len(pending[self.path])))
                self.end_headers()
                self.wfile.write(pending[self.path])
                return
            fixture_check(self.headers.get('If-Match'), '==', '"v1"')

            fixture_check(self.path, '==', '/docs/Notes/read%20me.txt')
            fixture_check(self.headers.get('Authorization'), '==', expected)
            requested = self.headers.get('Range')
            body = files[self.path]
            if requested == 'bytes=0-0' and calls.count('offline') < 2:
                calls.append('drop-manual')
                self.send_response(200)
                self.send_header('Content-Length', str(len(body)))
                self.end_headers()
                self.wfile.write(body[:7])
                self.wfile.flush()
                self.close_connection = True
                return
            if requested == 'bytes=7-' and calls[-1] == 'drop-manual':
                calls.append('offline')
                self.respond(503)
                return
            if requested == 'bytes=0-0' and (calls.count('download') == 0) != restart_first:
                calls.append('probe')
                self.send_response(206)
                self.send_header('Content-Range', f'bytes 0-0/{len(body)}')
                self.send_header('Content-Length', '1')
                self.end_headers()
                self.wfile.write(body[:1])
            elif requested in ('bytes=1-', 'bytes=0-0'):
                offset = int(requested == 'bytes=1-')
                fixture_check(offset, '==', int(calls[-1] == 'probe'))
                calls.append('download')
                self.send_response(206 if offset else 200)
                if offset:
                    self.send_header('Content-Range', f'bytes 1-{len(body)-1}/{len(body)}')
                self.send_header('Content-Length', str(len(body)-offset))
                self.end_headers()
                self.wfile.write(body[offset:7])
                self.wfile.flush()
                self.close_connection = True
            elif requested == 'bytes=0-65535':
                calls.append('read')
                if restart_first:
                    self.send_response(206)
                    self.send_header('Content-Range', f'bytes 0-{len(body)-1}/{len(body)}')
                    self.send_header('Content-Length', str(len(body)))
                    self.end_headers()
                    self.wfile.write(body)
                else:
                    self.respond(200, body)
            else:
                assert requested == 'bytes=7-', requested
                if calls.count('download') == 1:
                    time.sleep(11)  # Controlled network stall, not UI synchronization.
                if (calls.count('download') == 1) != restart_first:
                    calls.append('resume')
                    self.send_response(206)
                    self.send_header('Content-Range', f'bytes 7-{len(body)-1}/{len(body)}')
                    self.send_header('Content-Length', str(len(body)-7))
                    self.end_headers()
                    self.wfile.write(body[7:])
                else:
                    calls.append('restart')
                    self.respond(200, body)

        def do_LOCK(self):
            fixture_check(self.path == '/docs/Notes/remote-copy.txt' and self.headers['Authorization'] == expected)
            fixture_check(self.headers['If-Match'] == '"v1"' and self.headers['Depth'] == '0')
            fixture_check(b'<D:exclusive/>', 'in', self.rfile.read(int(self.headers['Content-Length'])))
            calls.append('lock')
            self.send_response(200)
            self.send_header('Lock-Token', '<opaquelocktoken:test>')
            self.end_headers()

        def do_UNLOCK(self):
            fixture_check(self.path == '/docs/Notes/remote-copy.txt' and self.headers['Authorization'] == expected)
            fixture_check(self.headers['Lock-Token'], '==', '<opaquelocktoken:test>')
            calls.append('unlock')
            self.respond(204)

        def do_OPTIONS(self):
            if self.path == '/docs/Notes/remote-copy.txt':
                fixture_check(self.headers['Authorization'], '==', expected)
                calls.append('lock-options')
                if fixed_length:
                    self.respond(405)
                    return
                self.send_response(200)
                self.send_header('DAV', '1, 2')
                self.end_headers()
                return
            fixture_check(self.headers.get('Authorization') == expected and self.path == '/docs/Notes/')
            calls.append('options')
            if fixed_length:
                self.respond(405)
                return
            self.send_response(200)
            self.send_header('DAV', '1, 2')
            self.end_headers()

        def do_PUT(self):
            fixture_check(self.headers.get('Authorization'), '==', expected)
            if self.path.endswith('/remote-copy.txt'):
                fixture_check(self.headers.get('If-Match'), '==', '"v1"')
                fixture_check(self.headers.get('If'), '==', None if fixed_length else '(<opaquelocktoken:test>)')
                fixture_check(files[self.path], '==', b'Hello from WebDAV')
                files[self.path] = self.rfile.read(int(self.headers['Content-Length']))
                calls.append('replace')
                self.respond(204)
                return
            fixture_check(self.headers['If-None-Match'] == '*' and self.path.startswith('/docs/Notes/.hics-'))
            if 'drop-upload' not in calls:
                if fixed_length:
                    pending[self.path] = self.rfile.read(int(self.headers['Content-Length']))
                calls.append('drop-upload')
                self.close_connection = True
                return
            if fixed_length:
                fixture_check(self.headers.get('Transfer-Encoding'), 'is', None)
                fixture_check(pending[self.path], '==', self.rfile.read(int(self.headers['Content-Length'])))
                calls.append('put')
                self.respond(412)
                return
            fixture_check(self.headers['Transfer-Encoding'], '==', 'chunked')
            data = bytearray()
            while True:
                size = int(self.rfile.readline(), 16)
                data.extend(self.rfile.read(size))
                fixture_check(self.rfile.read(2), '==', b'\r\n')
                if not size:
                    break
            pending[self.path] = bytes(data)
            calls.append('put')
            self.respond(201)

        def do_DELETE(self):
            fixture_check(self.headers.get('Authorization'), '==', expected)
            if self.path == '/docs/Notes/read%20me.txt':
                fixture_check(self.headers.get('If-Match'), '==', '"v1"')
                files[self.path] = b'changed independently'
                calls.append('stale')
                self.respond(423 if restart_first else 412)
                return
            fixture_check(self.path, '==', '/docs/Notes/remote-copy.txt')
            fixture_check(self.headers.get('If-Match'), '==', '"v2"')
            fixture_check(files.pop(self.path), '==', b'a.txt\x00\xff')
            calls.append('delete')
            self.respond(204)

        def destination(self):
            fixture_check(self.headers.get('Authorization') == expected and self.headers['Overwrite'] == 'F')
            url = urlsplit(self.headers['Destination'])
            fixture_check(url.netloc == self.headers['Host'] and url.scheme == 'https')
            fixture_check(url.path, 'not in', files)
            return url.path

        def do_MOVE(self):
            fixture_check(self.headers.get('If-Match'), '==', '"staged"')

            files[self.destination()] = pending.pop(self.path)
            calls.append('move')
            self.respond(201)

        def do_COPY(self):
            fixture_check(self.headers.get('If-Match'), '==', '"v1"')

            files[self.destination()] = files[self.path]
            calls.append('copy')
            self.respond(201)

        def do_MKCOL(self):
            fixture_check(self.headers.get('Authorization') == expected and self.headers['If-None-Match'] == '*')
            fixture_check(self.path, '==', '/docs/Notes/folder')
            files[self.path + '/'] = None
            calls.append('mkdir')
            self.respond(201)

    class CountingServer(HTTPServer):
        accepted = 0

        def get_request(self):
            request = super().get_request()
            self.accepted += 1
            return request

    with CountingServer(('127.0.0.1', 0), Handler) as http:
        http.socket = server.wrap_socket(http.socket, server_side=True)
        thread = threading.Thread(target=http.serve_forever, daemon=True)
        thread.start()
        try:
            env.update(HICS_FM_DAV_RESTART_FIRST=str(int(restart_first)), SSL_CERT_FILE=str(ca), NO_PROXY='127.0.0.1', no_proxy='127.0.0.1',
                       HICS_DAV_TEST_PORT=str(http.server_port), HICS_DAV_PICKER=str(int(not fixed_length)))
            with isolated(env, case):
                run = subprocess.run([binary, '--smoke-test'], env=env, check=False, capture_output=True, timeout=40)
        finally:
            http.shutdown()
            thread.join()
    fixture_check(b'sample-only-42' not in run.stderr + run.stdout and expected.encode() not in run.stderr + run.stdout)
    print(f"DAV accepted connections: {http.accepted}")
    (case / 'dav.log').write_bytes(run.stderr)
    assert run.returncode == 0 and b'PASS: local DAV' in run.stderr, run.stderr[-1700:]
    fixture_check(b'hics-fm-qml:', 'not in', run.stderr)
    from net_metrics import check_runtime
    check_runtime(run.stderr, case, 'davs')
    first, second = ('restart', 'resume') if restart_first else ('resume', 'restart')
    transfers = ['download', first, 'download', second]
    transfers.insert(2 if restart_first else 0, 'probe')
    replacement = ['replace'] if fixed_length else ['lock', 'replace', 'unlock']
    verify = ['verify-stage'] if fixed_length else []
    assert calls == ['denied', '/docs/', '/docs/Notes/', 'read', *(['drop-manual', 'offline'] * 2), *transfers,
                     'copy', '/docs/Notes/', 'mkdir', '/docs/Notes/', 'options', 'drop-upload', 'put', *verify, 'move', '/docs/Notes/', 'lock-options', *replacement, '/docs/Notes/',
                     'delete', '/docs/Notes/', 'stale',
                     '/docs/', '/docs/', 'outage'], calls
    # The original panel selection stays a.txt for subsequent replacement.
    chosen = 'a.txt' if fixed_length else 'b.txt'
    fixture_check(not pending and files['/docs/Notes/' + chosen] == chosen.encode() + b'\x00\xff')
    if not fixed_length:
        verify_network_picker(run.stderr, case)
        fixture_check((case / 'frame.picker.png').stat().st_size > 0)
    fixture_check('/docs/Notes/remote-copy.txt', 'not in', files)
    fixture_check(files['/docs/Notes/read%20me.txt'], '==', b'changed independently')
    downloaded = case / 'home/read me.txt'
    fixture_check(hashlib.sha256(downloaded.read_bytes()).digest(), '==', hashlib.sha256(b'Hello from WebDAV').digest())
    downloaded.unlink()
