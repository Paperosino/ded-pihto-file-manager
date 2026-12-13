"""Loopback-only WebDAV acceptance fixture. The client must trust a private test CA."""
import base64
from http.server import BaseHTTPRequestHandler, HTTPServer
import ssl
import subprocess
import threading


def exercise(env, binary, case):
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
    expected = 'Basic ' + base64.b64encode(b'fixture:sample-only-42').decode()

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *args):
            pass

        def respond(self, code, payload=b''):
            self.send_response(code)
            self.send_header('Content-Length', str(len(payload)))
            self.end_headers()
            self.wfile.write(payload)

        def do_PROPFIND(self):
            self.rfile.read(int(self.headers['Content-Length']))
            if self.headers.get('Authorization') != expected:
                calls.append('denied')
                self.respond(401)
                return
            assert self.headers['Depth'] == '1'
            assert self.path in ('/docs/', '/docs/Notes/')
            calls.append(self.path)
            folder = self.path == '/docs/'
            href = self.path + ('Notes/' if folder else 'read%20me.txt')
            kind = '<d:collection/>' if folder else ''
            self.respond(207, f"""<d:multistatus xmlns:d="DAV:">
              <d:response><d:href>{href}</d:href><d:propstat><d:prop>
              <d:resourcetype>{kind}</d:resourcetype></d:prop>
              <d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>
              </d:multistatus>""".encode())

        def do_GET(self):
            assert self.path == '/docs/Notes/read%20me.txt'
            assert self.headers.get('Authorization') == expected
            assert self.headers.get('Range') == 'bytes=0-65535'
            calls.append('read')
            self.respond(206, b'Hello from WebDAV')

    with HTTPServer(('127.0.0.1', 0), Handler) as http:
        http.socket = server.wrap_socket(http.socket, server_side=True)
        thread = threading.Thread(target=http.serve_forever, daemon=True)
        thread.start()
        try:
            env.update(SSL_CERT_FILE=str(ca), NO_PROXY='127.0.0.1', no_proxy='127.0.0.1',
                       HICS_DAV_TEST_PORT=str(http.server_port))
            run = subprocess.run([binary, '--smoke-test'], env=env, capture_output=True, timeout=40)
        finally:
            http.shutdown()
            thread.join()
    assert b'sample-only-42' not in run.stderr + run.stdout and expected.encode() not in run.stderr
    (case / 'dav.log').write_bytes(run.stderr)
    assert run.returncode == 0 and b'PASS: local DAV' in run.stderr, run.stderr[-1700:]
    assert b'hics-fm-qml:' not in run.stderr
    assert calls == ['denied', '/docs/', '/docs/Notes/', 'read', '/docs/'], calls
