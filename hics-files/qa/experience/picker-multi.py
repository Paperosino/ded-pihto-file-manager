"""Private DAVS listings with a moved row, a replacement and a weak validator."""
from http.server import BaseHTTPRequestHandler, HTTPServer
import os
from pathlib import Path
import subprocess
import threading
from dav_fixture import test_tls


class Handler(BaseHTTPRequestHandler):
    def do_PROPFIND(self):
        self.rfile.read(int(self.headers['Content-Length']))
        number = self.server.count
        self.server.count += 1
        names = 'abc' if number == 0 else '0abc'
        body = '<d:multistatus xmlns:d="DAV:">'
        for name in names:
            tag = '"v2"' if number >= 2 and name == 'c' else '"v1"'
            if number >= 3 and name == 'a':
                tag = 'W/"weak"'
            body += (f'<d:response><d:href>/docs/{name}.txt</d:href><d:propstat>'
                     f'<d:prop><d:resourcetype/><d:getetag>{tag}</d:getetag></d:prop>'
                     '<d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>')
        data = (body + '</d:multistatus>').encode()
        self.send_response(207)
        self.send_header('Content-Type', 'application/xml')
        self.send_header('Content-Length', str(len(data)))
        self.end_headers()
        self.wfile.write(data)


root = Path('/work')
tls, ca = test_tls(os.environ, root)
with HTTPServer(('127.0.0.1', 0), Handler) as server:
    server.count = 0
    server.socket = tls.wrap_socket(server.socket, server_side=True)
    thread = threading.Thread(target=server.serve_forever)
    thread.start()
    try:
        env = dict(os.environ, SSL_CERT_FILE=str(ca), NO_PROXY='127.0.0.1',
                   DAV_URL=f'davs://127.0.0.1:{server.server_port}/docs/', LD_PRELOAD='/probe.so')
        with (root / 'app.log').open('xb') as log:
            subprocess.run(['/app'], env=env, stdout=log, stderr=subprocess.STDOUT, timeout=60, check=True)
    finally:
        server.shutdown()
        thread.join()
    log = (root / 'app.log').read_text()
    if server.count != 5 or 'PASS picker multi' not in log or 'hics-fm-qml:' in log:
        raise RuntimeError('missing results or QML error')
    print('PASS multi local reorder DAVS remap replacement weak validator')
