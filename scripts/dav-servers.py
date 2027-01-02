"""Exercise the real client against disposable DAV servers through loopback TLS."""

from fixture_checks import fixture_check
import base64
import http.client
import os
import secrets
import subprocess
import sys
import tempfile
import threading
import time
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path
from urllib.parse import quote

from dav_fixture import test_tls


def docker(*args):
    return subprocess.check_output(["docker", *args], text=True).strip()


app = sys.argv[1]
binary = Path(sys.argv[2]).resolve()
image, port, prefix = {
    "apache": ("httpd:2.4", 80, ""),
    "nextcloud": ("nextcloud:31-apache", 80, "/remote.php/dav/files/fixture"),
}[app]
password = secrets.token_urlsafe(24)
headers = {}
opts = []
cmd = []
if app == "apache":
    cmd = [
        "sh",
        "-ec",
        """sed -i 's/^#LoadModule dav_module/LoadModule dav_module/;s/^#LoadModule dav_fs_module/LoadModule dav_fs_module/' conf/httpd.conf
mkdir -p /var/dav && chown www-data /var/dav htdocs
printf '\\nDavLockDB /var/dav/lock\\n<Directory "/usr/local/apache2/htdocs">\\nDav On\\n</Directory>\\n' >>conf/httpd.conf
exec httpd-foreground""",
    ]
else:
    headers["Authorization"] = (
        "Basic " + base64.b64encode(("fixture:" + password).encode()).decode()
    )
    settings = {
        "NEXTCLOUD_ADMIN_USER": "fixture",
        "NEXTCLOUD_ADMIN_PASSWORD": password,
        "NEXTCLOUD_TRUSTED_DOMAINS": "127.0.0.1",
        "SQLITE_DATABASE": "fixture",
    }
    os.environ.update(settings)
    for key in settings:
        opts += ["-e", key]
cid = docker(
    "run", "-d", "--pull=never", "-p", f"127.0.0.1::{port}", *opts, image, *cmd
)
try:
    local = int(docker("port", cid, str(port)).split(":")[-1])

    def request(method, path, data=b"", extra=None):
        c = http.client.HTTPConnection("127.0.0.1", local, timeout=8)
        try:
            c.request(
                method,
                quote(prefix + path),
                body=data,
                headers={**headers, **(extra or {})},
            )
            res = c.getresponse()
            return res.status, res.read()
        finally:
            c.close()

    for attempt in range(120):
        try:
            status, body = request("MKCOL", "/docs")
            if status in [201, 405]:
                break
            if attempt % 10 == 0:
                print("waiting", status, flush=True)
        except OSError:
            pass
        time.sleep(1)
    else:
        raise RuntimeError("startup")
    puts = []
    conflicts = []
    sessions = []
    attempts = {}
    cleaned = []
    generic_drop = []

    class Bridge(BaseHTTPRequestHandler):
        def log_message(self, *args):
            pass

        def blocks(self):
            while True:
                size = int(self.rfile.readline(), 16)
                if not size:
                    self.rfile.readline()
                    return
                yield self.rfile.read(size)
                fixture_check(self.rfile.read(2), '==', b"\r\n")

        def forward(self):
            upstream = http.client.HTTPConnection("127.0.0.1", local, timeout=25)
            try:
                forwarded = {k.lower(): v for k, v in self.headers.items()}
                forwarded["host"] = f"127.0.0.1:{local}"
                if "destination" in forwarded:
                    forwarded["destination"] = forwarded["destination"].replace(
                        "https://" + self.headers["host"], "http://" + forwarded["host"]
                    )
                chunked = self.headers.get("Transfer-Encoding") == "chunked"
                payload = (
                    self.blocks()
                    if chunked
                    else self.rfile.read(int(self.headers.get("Content-Length", 0)))
                )
                if self.path.endswith("/result.bin") and self.command in (
                    "PUT",
                    "DELETE",
                ):
                    fixture_check(app == "nextcloud" and self.headers.get(
                        "If-Match", ""
                    ).startswith('"'))
                    conflicts.append(self.command)
                    self.send_response(412)
                    self.send_header("Content-Length", "0")
                    self.end_headers()
                    return
                if self.command == "MKCOL":
                    sessions.append(self.path)
                if self.command == "DELETE":
                    assert self.path in sessions, self.path
                lose_reply = False
                if self.command == "PUT":
                    attempts[self.path] = attempts.get(self.path, 0) + 1
                    if app == "apache" and not generic_drop:
                        fixture_check(chunked and self.headers["If-None-Match"] == "*")
                        next(payload)
                        generic_drop.append(self.path)
                        self.close_connection = True
                        return
                    if self.path.endswith("/00002") and attempts[self.path] == 1:
                        if len(sessions) in (2, 5):
                            self.close_connection = True
                            return
                        if len(sessions) == 3:
                            lose_reply = True
                        if len(sessions) == 4:
                            self.send_response(507)
                            self.end_headers()
                            return
                upstream.request(
                    self.command,
                    self.path,
                    body=payload,
                    headers=forwarded,
                    encode_chunked=chunked,
                )
                response = upstream.getresponse()
                print(
                    self.command,
                    self.path,
                    response.status,
                    response.getheader("Content-Range"),
                    response.getheader("Content-Length"),
                    flush=True,
                )
                if self.command == "PUT":
                    puts.append((self.path, chunked))
                data = response.read()
                if lose_reply:
                    fixture_check(response.status, '==', 201)
                    self.close_connection = True
                    return
                if self.command == "DELETE":
                    fixture_check(response.status, 'in', (200, 204))
                    cleaned.append(self.path)
                    if len(sessions) == 5:
                        (case / '.cleaned').touch()
                self.send_response(response.status)
                for k, v in response.getheaders():
                    if k.lower() in (
                        "dav",
                        "content-type",
                        "etag",
                        "content-range",
                        "allow",
                    ):
                        self.send_header(k, v)
                self.send_header("Content-Length", str(len(data)))
                self.end_headers()
                self.wfile.write(data)
            finally:
                upstream.close()

        do_DELETE = do_OPTIONS = do_MKCOL = do_PUT = do_MOVE = do_GET = do_PROPFIND = (
            forward
        )

    with (
        tempfile.TemporaryDirectory(dir="/var/tmp/dpfm") as directory,
        HTTPServer(("127.0.0.1", 0), Bridge) as server,
    ):
        case = Path(directory)
        (case / ".dav-test").touch()
        (case / "source").write_bytes(bytes(range(256)) * 36864)
        env = dict(
            os.environ,
            HOME=directory,
            NO_PROXY="127.0.0.1",
            no_proxy="127.0.0.1",
            HICS_DAV_TEST_PORT=str(server.server_port),
            HICS_DAV_SERVER=app,
            HICS_DAV_TEST_PASS=password if app == "nextcloud" else "",
        )
        context, ca = test_tls(env, case)
        env["SSL_CERT_FILE"] = str(ca)
        server.socket = context.wrap_socket(server.socket, server_side=True)
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            subprocess.run([binary], env=env, check=True, timeout=90)
        finally:
            server.shutdown()
            thread.join()
        if app == "nextcloud":
            assert len(sessions) == 5 and cleaned == sessions[-2:], (sessions, cleaned)
            fixture_check(conflicts, '==', ["PUT", "DELETE"])
            for i, session in enumerate(sessions):
                fixture_check(attempts[session + "/00001"], '==', 1)
                fixture_check(attempts[session + "/00002"], '==', 2 if i in (1, 2) else 1)
            fixture_check(request("GET", "/docs/cancelled.bin")[0], '==', 404)
            fixture_check(request("GET", "/docs/rejected.bin")[0], '==', 404)
            for name in ["result", "interrupted", "lost-ack"]:
                code, body = request("GET", "/docs/" + name + ".bin")
                fixture_check(code == 200 and body == (case / "source").read_bytes())
        else:
            assert generic_drop and len(puts) == 1 and puts[0][1], puts
            fixture_check(attempts[generic_drop[0]], '==', 2)
finally:
    docker("rm", "-fv", cid)
