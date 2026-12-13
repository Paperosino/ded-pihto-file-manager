"""Loopback-only WebDAV acceptance fixture. The client must trust a private test CA."""
import base64
import hashlib
import os
from http.server import BaseHTTPRequestHandler, HTTPServer
import ssl
import subprocess
import threading
import time
from urllib.parse import urlsplit
from private_keyring import isolated


def exercise(env, binary, case):
    restart_first = os.environ.get('HICS_FM_DAV_RESTART_FIRST') == '1'
    key = case / 'test.key'
    cert = case / 'test.crt'
    ca = case / 'ca.crt'
    ca_key = case / 'ca.key'
    csr = case / 'test.csr'
    extensions = case / 'server.ext'
    extensions.write_text("subjectAltName=IP:127.0.0.1\nbasicConstraints=critical,CA:FALSE\nextendedKeyUsage=serverAuth\n")

    def openssl(*args):
        subprocess.run(['openssl', *args], env=env, check=True, capture_output=True, timeout=12)

    openssl('req', '-x509', '-newkey', 'rsa:2048', '-noenc', '-days', '1',
            '-subj', '/CN=Private DAV test root', '-addext', 'basicConstraints=critical,CA:TRUE',
            '-keyout', ca_key, '-out', ca)
    openssl('req', '-new', '-newkey', 'rsa:2048', '-noenc', '-subj', '/CN=localhost',
            '-keyout', key, '-out', csr)
    openssl('x509', '-req', '-in', csr, '-CA', ca, '-CAkey', ca_key, '-set_serial', '1',
            '-days', '1', '-extfile', extensions, '-out', cert)
    ca_key.unlink()
    server = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    server.minimum_version = ssl.TLSVersion.TLSv1_2
    server.load_cert_chain(cert, key)
    key.unlink()
    calls = []
    files = {'/docs/Notes/read%20me.txt': b'Hello from WebDAV'}
    pending = {}
    expected = 'Basic ' + base64.b64encode(b'fixture:sample-only-42').decode()

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *args):
            pass

        def respond(self, code, payload=b''):
            self.send_response(code)
            if self.command == 'PUT':
                self.send_header('ETag', '"staged"')
            self.send_header('Content-Length', str(len(payload)))
            self.end_headers()
            self.wfile.write(payload)

        def do_PROPFIND(self):
            request = self.rfile.read(int(self.headers['Content-Length']))
            assert b'quota-available-bytes' in request and b'quota-used-bytes' in request
            if self.headers.get('Authorization') != expected:
                calls.append('denied')
                self.respond(401)
                return
            assert self.headers['Depth'] == '1'
            assert self.path in ('/docs/', '/docs/Notes/')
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
                kind = '<d:collection/>' if content is None else ''
                fragments.append(f"""<d:response><d:href>{href}</d:href><d:propstat><d:prop>
                <d:resourcetype>{kind}</d:resourcetype><d:getetag>"v1"</d:getetag></d:prop>
                <d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>""")
            self.respond(207, ('<d:multistatus xmlns:d="DAV:">' + ''.join(fragments) + '</d:multistatus>').encode())

        def do_GET(self):
            assert self.headers.get('If-Match') == '"v1"'

            assert self.path == '/docs/Notes/read%20me.txt'
            assert self.headers.get('Authorization') == expected
            requested = self.headers.get('Range')
            body = files[self.path]
            if requested == 'bytes=0-0' and (calls.count('download') == 0) != restart_first:
                calls.append('probe')
                self.send_response(206)
                self.send_header('Content-Range', f'bytes 0-0/{len(body)}')
                self.send_header('Content-Length', '1')
                self.end_headers()
                self.wfile.write(body[:1])
            elif requested in ('bytes=1-', 'bytes=0-0'):
                offset = int(requested == 'bytes=1-')
                assert offset == int(calls[-1] == 'probe')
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
                    time.sleep(5)  # Controlled network stall, not UI synchronization.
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

        def do_PUT(self):
            assert self.headers.get('Authorization') == expected
            assert self.headers['If-None-Match'] == '*' and self.path.startswith('/docs/Notes/.hics-')
            pending[self.path] = self.rfile.read(int(self.headers['Content-Length']))
            calls.append('put')
            self.respond(201)

        def destination(self):
            assert self.headers.get('Authorization') == expected and self.headers['Overwrite'] == 'F'
            url = urlsplit(self.headers['Destination'])
            assert url.netloc == self.headers['Host'] and url.scheme == 'https'
            assert url.path not in files
            return url.path

        def do_MOVE(self):
            assert self.headers.get('If-Match') == '"staged"'

            files[self.destination()] = pending.pop(self.path)
            calls.append('move')
            self.respond(201)

        def do_COPY(self):
            assert self.headers.get('If-Match') == '"v1"'

            files[self.destination()] = files[self.path]
            calls.append('copy')
            self.respond(201)

        def do_MKCOL(self):
            assert self.headers.get('Authorization') == expected and self.headers['If-None-Match'] == '*'
            assert self.path == '/docs/Notes/folder'
            files[self.path + '/'] = None
            calls.append('mkdir')
            self.respond(201)

    with HTTPServer(('127.0.0.1', 0), Handler) as http:
        http.socket = server.wrap_socket(http.socket, server_side=True)
        thread = threading.Thread(target=http.serve_forever, daemon=True)
        thread.start()
        try:
            env.update(SSL_CERT_FILE=str(ca), NO_PROXY='127.0.0.1', no_proxy='127.0.0.1',
                       HICS_DAV_TEST_PORT=str(http.server_port))
            with isolated(env, case):
                run = subprocess.run([binary, '--smoke-test'], env=env, capture_output=True, timeout=40)
        finally:
            http.shutdown()
            thread.join()
    assert b'sample-only-42' not in run.stderr + run.stdout and expected.encode() not in run.stderr
    (case / 'dav.log').write_bytes(run.stderr)
    assert run.returncode == 0 and b'PASS: local DAV' in run.stderr, run.stderr[-1700:]
    assert b'hics-fm-qml:' not in run.stderr
    first, second = ('restart', 'resume') if restart_first else ('resume', 'restart')
    transfers = ['download', first, 'download', second]
    transfers.insert(2 if restart_first else 0, 'probe')
    assert calls == ['denied', '/docs/', '/docs/Notes/', 'read', *transfers,
                     'copy', '/docs/Notes/', 'mkdir', '/docs/Notes/', 'put', 'move',
                     '/docs/Notes/', '/docs/', '/docs/'], calls
    assert not pending and files['/docs/Notes/a.txt'] == b'a.txt\x00\xff'
    assert files['/docs/Notes/remote-copy.txt'] == b'Hello from WebDAV'
    downloaded = case / 'home/read me.txt'
    assert hashlib.sha256(downloaded.read_bytes()).digest() == hashlib.sha256(b'Hello from WebDAV').digest()
    downloaded.unlink()
