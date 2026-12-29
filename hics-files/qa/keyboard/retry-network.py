"""Private HTTPS DAV fixture. Run inside retry-network.sh's network namespace."""
from http.server import BaseHTTPRequestHandler, HTTPServer
import os
from pathlib import Path
import select
import subprocess
import threading

BODY = bytes(range(251)) * 131
LISTING = b'''<?xml version="1.0"?>
<d:multistatus xmlns:d="DAV:"><d:response><d:href>/docs/remote.txt</d:href>
<d:propstat><d:prop><d:resourcetype/><d:getetag>"v1"</d:getetag></d:prop>
<d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response></d:multistatus>'''
EXPECTED = ["list", "drop-after-7", "gui-event", "resume-503", "keyboard", "restart"]


def verify(work, trace):
    if trace != EXPECTED:
        raise ValueError(f"unexpected DAV trace {trace}")
    log = (work / "app.log").read_text(errors="replace")
    if (log.splitlines().count("keyboard DAV retry complete") != 1 or
            "hics-fm-qml:" in log or "Ambiguous shortcut" in log):
        raise ValueError("invalid application log")
    home = work / "home"
    expected = {"remote.txt": BODY, "neighbor": b"untouched\n"}
    if {p.name for p in home.iterdir()} != set(expected):
        raise ValueError("missing download or unexpected temporary entry")
    for name, data in expected.items():
        path = home / name
        if path.is_symlink() or not path.is_file() or path.read_bytes() != data:
            raise ValueError(f"wrong local contents: {name}")
    for frame in ("waiting.png", "download.png"):
        if not (work / frame).stat().st_size:
            raise ValueError("empty GUI frame")


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def reply(self, status, data=b"", length=None):
        self.send_response(status)
        self.send_header("Content-Length", str(len(data) if length is None else length))
        self.send_header("Content-Type", "application/xml" if status == 207 else "application/octet-stream")
        self.end_headers()
        self.wfile.write(data)
        self.wfile.flush()

    def reject(self):
        self.server.trace.append("unexpected-request")
        self.reply(400)

    def event(self, expected, timeout):
        fd = self.server.events
        if not select.select([fd], [], [], timeout)[0] or os.read(fd, 1) != expected:
            self.server.trace.append("missing-gui-event")
            return False
        return True

    def do_PROPFIND(self):
        self.rfile.read(int(self.headers.get("Content-Length", 0)))
        if self.path != "/docs/" or self.headers.get("Depth") != "1" or self.server.trace:
            return self.reject()
        self.server.trace.append("list")
        self.reply(207, LISTING)

    def do_GET(self):
        trace = self.server.trace
        if self.path != "/docs/remote.txt" or self.headers.get("If-Match") != '"v1"':
            return self.reject()
        requested = self.headers.get("Range")
        if trace == ["list"] and requested == "bytes=0-0":
            trace.append("drop-after-7")
            self.reply(200, BODY[:7], length=len(BODY))
            Path("/work/partial").touch(exist_ok=False)
            if self.event(b"U", 5):
                trace.append("gui-event")
            self.close_connection = True
        elif trace == EXPECTED[:3] and requested == "bytes=7-":
            trace.append("resume-503")
            self.reply(503)
        elif trace == EXPECTED[:4] and requested == "bytes=0-0" and self.event(b"R", 0):
            trace.extend(["keyboard", "restart"])
            self.reply(200, BODY)
        else:
            self.reject()


def main():
    from dav_fixture import test_tls

    work = Path("/work")
    tls, ca = test_tls(os.environ, work)
    os.mkfifo(work / "events", 0o600)
    with HTTPServer(("127.0.0.1", 0), Handler) as server:
        server.socket = tls.wrap_socket(server.socket, server_side=True)
        server.trace = []
        server.events = os.open(work / "events", os.O_RDWR | os.O_NONBLOCK)
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        env = dict(os.environ, SSL_CERT_FILE=str(ca), NO_PROXY="127.0.0.1",
                   DAV_URL=f"davs://127.0.0.1:{server.server_port}/docs/", LD_PRELOAD="/probe.so")
        thread.start()
        try:
            with (work / "app.log").open("xb") as log:
                subprocess.run(["/app"], env=env, stdout=log, stderr=subprocess.STDOUT,
                               timeout=60, check=True)
        finally:
            server.shutdown()
            thread.join()
            os.close(server.events)
            (work / "trace.log").write_text("\n".join(server.trace) + "\n")
        verify(work, server.trace)


if __name__ == "__main__":
    main()
