"""Private FTP and DAV reference services. No host mounts or external accounts."""
from fixture_checks import fixture_check
import os
import secrets
import subprocess
import tempfile
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

from dav_fixture import test_tls
from protocol_fixture import exercise


def dav(binary, root, env):
    tls, ca = test_tls(env, root)
    files = {f"file-{i:04}.txt": b"x" * (65536 if not i else 1) for i in range(1000)}
    prefix = "/fixture/budget/"

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *args):
            pass

        def reply(self, code, payload=b""):
            self.send_response(code)
            self.send_header("Content-Length", str(len(payload)))
            self.send_header("ETag", '"v1"')
            self.end_headers()
            self.wfile.write(payload)

        def do_PROPFIND(self):
            fixture_check(self.path, '==', prefix)
            self.rfile.read(int(self.headers["Content-Length"]))
            rows = "".join(
                f"<d:response><d:href>{prefix}{name}</d:href><d:propstat><d:prop>"
                f"<d:resourcetype/><d:getcontentlength>{len(data)}</d:getcontentlength>"
                '<d:getetag>"v1"</d:getetag></d:prop>'
                "<d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>"
                for name, data in files.items()
            )
            self.reply(207, f'<d:multistatus xmlns:d="DAV:">{rows}</d:multistatus>'.encode())

        def do_OPTIONS(self):
            self.reply(200)

        def do_PUT(self):
            name = self.path.removeprefix(prefix)
            fixture_check(name.startswith(".hics-") and name not in files)
            fixture_check(self.headers["If-None-Match"], '==', "*")
            fixture_check(self.headers["Content-Length"], '==', "100000000")
            files[name] = self.rfile.read(100000000)
            self.reply(201)

        def do_MOVE(self):
            fixture_check(self.headers["Overwrite"], '==', "F")
            fixture_check(self.headers["Destination"].endswith(prefix + "transfer.bin"))
            fixture_check("transfer.bin", 'not in', files)
            files["transfer.bin"] = files.pop(self.path.removeprefix(prefix))
            self.reply(201)

        def do_GET(self):
            self.reply(200, files[self.path.removeprefix(prefix)])

    with ThreadingHTTPServer(("127.0.0.1", 0), Handler) as server:
        server.socket = tls.wrap_socket(server.socket, server_side=True)
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            subprocess.run(
                [binary, "davs"],
                env=dict(env, HICS_BENCH_PORT=str(server.server_port), SSL_CERT_FILE=str(ca)),
                check=True, timeout=120,
            )
            fixture_check(len(files["transfer.bin"]), '==', 100000000)
        finally:
            server.shutdown()
            thread.join()


if __name__ == "__main__":
    exe = Path(os.environ["CARGO_TARGET_DIR"]) / "release/examples/network_budget"
    with tempfile.TemporaryDirectory(dir="/var/tmp/dpfm") as work:
        private = dict(os.environ, HOME=work, XDG_DATA_HOME=work, XDG_CONFIG_HOME=work,
                       LANGUAGE="ru", HICS_BENCH_SECRET=secrets.token_hex(12),
                       NO_PROXY="127.0.0.1", no_proxy="127.0.0.1")
        exercise(private, exe, Path(work), "ftp", benchmark=True)
        dav(exe, Path(work), private)
