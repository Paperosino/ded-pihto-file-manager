"""Private WebDAV directory fixture. Only run inside the isolated network."""
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path
import subprocess
import threading


class Folder(BaseHTTPRequestHandler):
    def answer(self, status, data=b""):
        self.send_response(status)
        self.send_header("DAV", "1, 2")
        self.send_header("Allow", "OPTIONS, PROPFIND, HEAD")
        self.send_header("Content-Type", "application/xml")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def do_OPTIONS(self):
        self.answer(200)

    def do_HEAD(self):
        self.answer(200)

    def do_PROPFIND(self):
        self.answer(207, b"""<?xml version="1.0"?>
<D:multistatus xmlns:D="DAV:"><D:response><D:href>/</D:href><D:propstat>
<D:prop><D:resourcetype><D:collection/></D:resourcetype>
<D:displayname>fixture</D:displayname></D:prop>
<D:status>HTTP/1.1 200 OK</D:status></D:propstat></D:response></D:multistatus>""")


with HTTPServer(("127.0.0.1", 0), Folder) as server:
    threading.Thread(target=server.serve_forever, daemon=True).start()
    uri = f"dav://127.0.0.1:{server.server_port}/"
    subprocess.run(["gio", "mount", uri], check=True)
    try:
        root = Path("/runtime/gvfs")
        if not root.is_mount():
            raise SystemExit("missing FUSE")
        mount, = root.glob("dav:*")
        print("GVfs", mount, flush=True)
        subprocess.run(["bash", "/inner", str(mount)], check=True)
    finally:
        subprocess.run(["gio", "mount", "-u", uri], check=True)
        server.shutdown()
