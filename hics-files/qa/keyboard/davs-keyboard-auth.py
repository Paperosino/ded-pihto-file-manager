"""Private DAVS authentication. No credential material in argv, environment or logs."""
import base64
from http.server import BaseHTTPRequestHandler, HTTPServer
import os
from pathlib import Path
import secrets
import ssl
import subprocess
import threading
import time

WORK = Path("/work")
STEPS = ["denied", "closed", "timed-out", "listed"]
LISTING = b'''<?xml version="1.0"?>
<d:multistatus xmlns:d="DAV:"><d:response><d:href>/docs/private.txt</d:href>
<d:propstat><d:prop><d:resourcetype/><d:getetag>"a1"</d:getetag></d:prop>
<d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response></d:multistatus>'''


def basic(token):
    return base64.b64encode(b"reader:" + token)


class Dav(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_PROPFIND(self):
        step = len(self.server.trace)
        length = int(self.headers.get("Content-Length", "0"))
        if (step >= len(STEPS) or self.path != "/docs/" or self.headers.get("Depth") != "1"
                or not 0 < length < 4096 or b"propfind" not in self.rfile.read(length)):
            raise ValueError("unexpected DAV request")
        expected = "Basic " + basic(self.server.tokens[int(step != 0)]).decode()
        if self.headers.get_all("Authorization") != [expected]:
            raise ValueError("missing or incorrect authorization")
        if step in (1, 2):
            start = time.monotonic()
            (WORK / f"held-{step}").touch(exist_ok=False)
            self.connection.settimeout(8 if step == 1 else 38)
            try:
                if self.connection.recv(1):
                    raise ValueError("unexpected DAV bytes")
            except (ConnectionResetError, ssl.SSLEOFError):
                pass
            seconds = time.monotonic() - start
            if step == 1 and not (WORK / "escape").is_file():
                raise ValueError("socket closed before Escape")
            if step == 2 and seconds < 19:
                raise ValueError("premature timeout disconnect")
            self.server.trace.append(STEPS[step])
            (WORK / f"ended-{step}").touch(exist_ok=False)
            return
        body = LISTING if step == 3 else b""
        self.send_response(207 if body else 401)
        if not body:
            self.send_header("WWW-Authenticate", 'Basic realm="isolated"')
        self.send_header("Content-Type", "application/xml")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)
        self.server.trace.append(STEPS[step])

    def send_error(self, *args, **kwargs):
        self.server.trace.append("unexpected-method")
        self.close_connection = True


class Server(HTTPServer):
    def handle_error(self, request, client_address):
        self.trace.append("handler-error")


def verify(work, tokens, trace):
    if trace != STEPS:
        raise ValueError("wrong authentication or connection sequence")
    home = work / "home"
    neighbor = home / "neighbor"
    if list(home.iterdir()) != [neighbor] or neighbor.is_symlink() or neighbor.read_bytes() != b"untouched\n":
        raise ValueError("local home changed")
    if (work / "config/hics-files/connections.toml").exists():
        raise ValueError("unexpected saved connection")
    forbidden = [needle for token in tokens for needle in
                 (token, token.decode().encode("utf-16le"), token.decode().encode("utf-16be"), basic(token))]
    for file in work.rglob("*"):
        if file.is_symlink() or not file.is_file():
            continue
        with file.open("rb") as stream:
            if file.suffix == ".bin" and stream.peek(10).startswith(b"HICS-LIST\x02"):
                raise ValueError("unexpected saved snapshot")
            tail = b""
            while chunk := stream.read(65536):
                data = tail + chunk
                if any(needle in data for needle in forbidden):
                    raise ValueError("credential persisted")
                tail = data[-128:]
    log = (work / "app.log").read_text(errors="replace")
    if ([line for line in log.splitlines() if line.startswith("DAVS-KEY ")] !=
            ["DAVS-KEY " + step for step in STEPS] or "hics-fm-qml:" in log or "Ambiguous shortcut" in log):
        raise ValueError("unexpected keyboard outcome")
    for step in ("denied", "timed-out", "listed"):
        if not (work / (step + ".png")).read_bytes().startswith(b"\x89PNG\r\n\x1a\n"):
            raise ValueError("missing frame")


def main():
    from dav_fixture import test_tls

    tls, ca = test_tls(os.environ, WORK)
    tokens = (secrets.token_hex(16).encode(), secrets.token_hex(16).encode())
    if tokens[0] == tokens[1]:
        raise ValueError("credential collision")
    with Server(("127.0.0.1", 0), Dav) as server:
        server.trace = []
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
        verify(WORK, tokens, server.trace)
        print("PASS DAVS server denied closed timed-out listed")


if __name__ == "__main__":
    main()
