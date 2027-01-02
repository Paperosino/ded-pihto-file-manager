"""Private DAVS authentication. No credential material in argv, environment or logs."""
import base64
from http.server import BaseHTTPRequestHandler, HTTPServer
import os
from pathlib import Path
import secrets
import ssl
import subprocess
import threading

WORK = Path("/work")
LISTING = b'''<?xml version="1.0"?>
<d:multistatus xmlns:d="DAV:"><d:response><d:href>/docs/private.txt</d:href>
<d:propstat><d:prop><d:resourcetype/><d:getetag>"a1"</d:getetag></d:prop>
<d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response></d:multistatus>'''


def basic(token):
    return base64.b64encode(b"reader:" + token)


class Dav(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def reply(self, status, body=b""):
        if self.headers.get("Authorization") != "Basic " + basic(self.server.tokens[1]).decode():
            raise ValueError("wrong account")
        self.send_response(status)
        self.send_header("Content-Length", str(len(body)))
        self.send_header("ETag", self.server.tag)
        self.end_headers()
        self.wfile.write(body)

    def do_PROPFIND(self):
        self.rfile.read(int(self.headers["Content-Length"]))
        self.server.trace.append("list")
        self.reply(207, LISTING.replace(b'"a1"', self.server.tag.encode()))

    def do_GET(self):
        if self.path != "/docs/private.txt" or self.headers.get("If-Match") != self.server.tag:
            raise ValueError("unguarded GET")
        self.server.trace.append("download")
        self.reply(200, self.server.data)

    def do_OPTIONS(self):
        if self.server.trace.count("offline") == 0:
            self.server.trace.append("offline")
            self.close_connection = True
            return
        self.server.trace.append("options")
        self.reply(405)

    def do_PUT(self):
        if self.path != "/docs/private.txt" or self.headers.get("If-Match") not in ('"a1"', '"a2"'):
            raise ValueError("unguarded PUT")
        if self.rfile.read(int(self.headers["Content-Length"])) != b"local edit":
            raise ValueError("wrong working copy")
        if self.server.data == b"original":
            self.server.data, self.server.tag = b"parallel", '"a2"'
        if self.headers["If-Match"] != self.server.tag:
            self.server.trace.append("conflict")
            self.reply(412)
        else:
            self.server.data, self.server.tag = b"local edit", '"a3"'
            self.server.trace.append("accepted")
            self.reply(204)


class Server(HTTPServer):
    def handle_error(self, *args):
        self.trace.append("server error")


def main():
    from dav_fixture import test_tls

    tls, ca = test_tls(os.environ, WORK)
    tokens = (secrets.token_hex(16).encode(), secrets.token_hex(16).encode())
    if tokens[0] == tokens[1]:
        raise ValueError("credential collision")
    with Server(("127.0.0.1", 0), Dav) as server:
        server.trace = []
        server.data, server.tag = b"original", '"a1"'

        server.tokens = tokens
        server.socket = tls.wrap_socket(server.socket, server_side=True)
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        env = dict(os.environ, SSL_CERT_FILE=str(ca), NO_PROXY="127.0.0.1",
                   DAV_URL=f"davs://127.0.0.1:{server.server_port}/docs/", LD_PRELOAD="/probe.so")
        thread.start()
        try:
            with (WORK / "app.log").open("xb") as log:
                subprocess.run(["/app"], input=b"".join(tokens), env=env, stdout=log,
                               stderr=subprocess.STDOUT, timeout=70, check=True)
        finally:
            server.shutdown()
            thread.join()
            (WORK / "trace.log").write_text("\n".join(server.trace) + "\n")
        expected = ["list", "download", "offline", "options", "conflict", "list", "download", "options", "accepted", "list"]
        if server.trace != expected or server.data != b"local edit":
            raise RuntimeError(server.trace)
        paths = (WORK / "launches").read_text().splitlines()
        if len(paths) != 3 or paths[0] != paths[1] or paths[0] == paths[2]:
            raise RuntimeError("reopen identity")
        for path in map(Path, paths):
            if path.read_bytes() != b"local edit" or path.parent.stat().st_mode & 0o077:
                raise RuntimeError("working copy privacy or data")
        if any(secret in (WORK / "app.log").read_bytes() for secret in tokens):
            raise RuntimeError("credential disclosure")
        print("PASS E10 private TLS server guarded fetch, outage, 412, send")


if __name__ == "__main__":
    main()
