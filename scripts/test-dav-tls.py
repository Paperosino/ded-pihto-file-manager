"""Local mutual TLS, SPKI rotation and key permission acceptance."""
from fixture_checks import fixture_check
import hashlib
import os
import re
import ssl
import subprocess
import tempfile
import threading
import time
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path


def exercise(root):
    binary = Path(os.environ["CARGO_TARGET_DIR"]) / "debug/examples/dav_tls"
    profile = root / "dpfm-storage/tls.toml"
    profile.parent.mkdir(mode=0o700)

    def openssl(*args, data=None):
        return subprocess.run(["openssl", *args], input=data, cwd=root, capture_output=True,
                              check=True, timeout=10).stdout

    openssl("req", "-x509", "-newkey", "rsa:2048", "-noenc", "-days", "1", "-subj",
            "/CN=Fixture", "-keyout", "ca.key", "-out", "ca.pem",
            "-addext", "basicConstraints=critical,CA:TRUE")

    for n, identity in enumerate(("client", "original", "replacement"), 1):
        openssl("req", "-new", "-newkey", "rsa:2048", "-noenc", "-subj", "/CN="+identity,
                "-keyout", identity+".key", "-out", "req")
        (root / "ext").write_text("basicConstraints=critical,CA:FALSE\n" +
            ("extendedKeyUsage=clientAuth\n" if n == 1 else
             "extendedKeyUsage=serverAuth\nsubjectAltName=IP:127.0.0.1\n"))
        openssl("x509", "-req", "-in", "req", "-CA", "ca.pem", "-CAkey", "ca.key",
                "-set_serial", str(n), "-days", "1", "-extfile", "ext", "-out", identity+".pem")

    def pin(identity):
        pub = openssl("x509", "-in", identity+".pem", "-pubkey", "-noout")
        return hashlib.sha256(openssl("pkey", "-pubin", "-outform", "DER", data=pub)).hexdigest()

    requests = []
    children = b"".join(
        (f"<d:response><d:href>/docs/item-{i:04}.txt</d:href><d:propstat><d:prop>"
         "<d:resourcetype/><d:getcontentlength>12</d:getcontentlength></d:prop>"
         "<d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>").encode()
        for i in range(1000)
    )

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *args):
            pass

        def do_GET(self):
            fixture_check(self.path.split("?")[0].rstrip("/"), '==', "/fixture")
            requests.append("s3")
            body = b"<ListBucketResult></ListBucketResult>"
            self.send_response(200)
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

        def do_PROPFIND(self):
            fixture_check(self.connection.getpeercert()["subject"][0][0][1], '==', "client")
            self.rfile.read(int(self.headers["Content-Length"]))
            requests.append(self.path)
            body = (b'<d:multistatus xmlns:d="DAV:"><d:response><d:href>/docs/</d:href>'
                    b'<d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype></d:prop>'
                    b'<d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>' + children + b'</d:multistatus>')
            self.send_response(207)
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

    with HTTPServer(("127.0.0.1", 0), Handler) as server:
        port = server.server_port
        env = dict(os.environ, XDG_CONFIG_HOME=str(root), SSL_CERT_FILE=str(root/"ca.pem"),
                   HICS_DAV_TEST_PORT=str(port), NO_PROXY="127.0.0.1")
        tls = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        tls.load_verify_locations(root/"ca.pem")
        tls.verify_mode = ssl.CERT_REQUIRED
        tls.load_cert_chain(root/"original.pem", root/"original.key")
        server.socket = tls.wrap_socket(server.socket, server_side=True)
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()

        def run(expected, identity="original"):
            profile.write_text(f'[[webdav]]\norigin="davs://127.0.0.1:{port}"\n'
                               f'spki_sha256="{pin(identity)}"\n'
                               f'client_certificate="{root}/client.pem"\nclient_key="{root}/client.key"\n')
            profile.chmod(0o600)
            before = len(requests)
            command = [binary, expected]
            trace = os.environ.get("HICS_TRACE_RUNTIME") == "1"
            if trace:
                # Keep per-thread traces. S3 can connect inside its page worker.
                # Identify the current-thread runtime by execve, never by PID order.
                log = root / f"runtime-{time.monotonic_ns()}.trace"
                command = ["strace", "-qq", "-ff", "-T", "-e",
                           "trace=execve,openat,connect,read,write,recvfrom,sendto,newfstatat,statx,getdents64",
                           "-e", "raw=read,write,recvfrom,sendto", "-o", log, *command]
            subprocess.run(command, env=env, check=True, timeout=10)
            if trace:
                threads = [path.read_text() for path in root.glob(log.name + ".*")]
                lines, = [data for data in threads if "execve(" in data]
                fixture_check(any("connect(" in data for data in threads) or expected == "bad-key")
                if expected not in ("s3", "bad-key"):
                    fixture_check("connect(", 'in', lines)
                assert all(str(root / f) not in lines for f in ("ca.pem", "client.pem", "client.key", "dpfm-storage/tls.toml")), expected
                longest = max(float(x) for x in re.findall(r"<([0-9.]+)>", lines))
                print(f"{expected} runtime max selected syscall {longest * 1000:.3f} ms")
                fixture_check(longest, '<=', .010)
            fixture_check(len(requests), '==', before + int(expected in ("ok", "s3")))

        try:
            for file in ("client.pem", "client.key"):
                (root / file).chmod(0o600)
            run("ok")
            for file in ("client.key", "client.pem"):
                (root / file).chmod(0o640)
                run("bad-key")
                (root / file).chmod(0o400)
            tls.load_cert_chain(root/"replacement.pem", root/"replacement.key")
            run("reject")
            run("ok", "replacement")
            tls.verify_mode = ssl.CERT_NONE
            run("s3")
        finally:
            server.shutdown()
            thread.join()
    fixture_check(requests, '==', ["/docs/", "/docs/", "s3"])
    print("PASS: WebDAV mutual TLS, SPKI rotation and private files")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(dir="/var/tmp/dpfm") as work:
        exercise(Path(work))
