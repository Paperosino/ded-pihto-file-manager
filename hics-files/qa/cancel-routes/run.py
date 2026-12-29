"""Private peers for the real volume and multipart workers. No host bus or cloud account."""
import argparse
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import os
from pathlib import Path
import secrets
import socket
import subprocess
import sys
import threading
from urllib.parse import parse_qs, urlsplit
from xml.sax.saxutils import escape

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "scripts"))


def require(ok, reason):
    if not ok:
        raise RuntimeError(reason)


@contextmanager
def client(binary, mode, root, env):
    env["HICS_CANCEL_ROOT"] = str(root)
    with subprocess.Popen([binary, mode], env=env, cwd=root, stdin=subprocess.PIPE) as child:
        try:
            yield child
            require(child.wait(timeout=25) == 0, f"{mode} client failed")
        finally:
            if child.poll() is None:
                child.kill()


def udisks(binary, root, env):
    from storage_fixture import DBusGMainLoop, FS, GLib, Manager, ROOT, Volume, dbus

    class PendingVolume(dbus.service.Object):
        mounted = False
        mount_points = Volume.mount_points

        @dbus.service.method(FS, in_signature="a{sv}", out_signature="s",
                             async_callbacks=("success", "failure"))
        def Mount(self, options, success, failure):
            require(not options, "unexpected mount options")
            self.calls.append("pending")
            self.pending = (success, failure)
            child.stdin.write(b"mount-pending\n")
            child.stdin.flush()

    address = "unix:path=" + str(root / "mock-bus")
    env.update(DBUS_SYSTEM_BUS_ADDRESS=address, DBUS_SESSION_BUS_ADDRESS=address, GIO_USE_VFS="local")
    config = root / "bus.conf"
    config.write_text(f"""<busconfig><type>session</type><listen>{escape(address)}</listen>
        <policy context="default"><allow user="*"/><allow own="*"/>
        <allow send_destination="*"/><allow receive_sender="*"/></policy></busconfig>""")
    DBusGMainLoop(set_as_default=True)
    with subprocess.Popen(["dbus-daemon", "--nofork", "--config-file=" + str(config),
                           "--print-address=1"], stdout=subprocess.PIPE, env=env) as daemon:
        try:
            require(daemon.stdout.readline().startswith(address.encode()), "unexpected private bus")
            bus = dbus.bus.BusConnection(address)
            require(bus.request_name("org.freedesktop.UDisks2", dbus.bus.NAME_FLAG_DO_NOT_QUEUE)
                    == dbus.bus.REQUEST_NAME_REPLY_PRIMARY_OWNER, "private UDisks name unavailable")
            manager = Manager(bus, ROOT)
            volume = PendingVolume(bus, ROOT + "/block_devices/test")
            volume.calls = []
            volume.path = root
            manager.volume = volume
            loop = GLib.MainLoop()
            with client(binary, "udisks", root, env) as child:
                def finished():
                    if child.poll() is None:
                        return True
                    loop.quit()
                    return False

                def expired():
                    child.kill()
                    loop.quit()
                    return False

                GLib.timeout_add(50, finished)
                GLib.timeout_add_seconds(12, expired)
                loop.run()
            require(volume.calls == ["pending"], "expected exactly one held mount")
        finally:
            daemon.terminate()
    print("PASS pending UDisks2 Mount cancelled, same volume refreshed")


def multipart(binary, root, env):
    from dav_fixture import test_tls

    tls, ca = test_tls(env, root)
    env.update(SSL_CERT_FILE=str(ca), NO_PROXY="127.0.0.1", HICS_S3_FIXTURE=secrets.token_hex(24))
    block = 8 * 1024 * 1024
    payload = root / "payload.bin"
    payload.write_bytes(b"a" * block + b"b" * block + b"end")
    events = []
    errors = []
    aborted = threading.Event()

    class Server(ThreadingHTTPServer):
        daemon_threads = False

        def handle_error(self, request, client_address):
            errors.append(type(sys.exception()).__name__)

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *args):
            pass

        def reply(self, body=b"", status=200, tag=None):
            self.send_response(status)
            if tag:
                self.send_header("ETag", tag)
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            if body:
                self.wfile.write(body)

        def query(self, path="/fixture/docs/a.txt"):
            parsed = urlsplit(self.path)
            require(parsed.path.rstrip("/") == path, "unexpected object")
            require(self.headers.get("Authorization", "").startswith("AWS4-HMAC-SHA256 Credential=fixture/"),
                    "missing private credentials")
            return parse_qs(parsed.query, keep_blank_values=True)

        def do_GET(self):
            require(self.query("/fixture").get("prefix") == ["docs/"], "wrong listing")
            self.reply(b"<ListBucketResult><IsTruncated>false</IsTruncated></ListBucketResult>")

        def do_POST(self):
            require(self.query() == {"uploads": [""]} and not events, "unexpected start or completion")
            events.append("start")
            self.reply(b"<InitiateMultipartUploadResult><Bucket>fixture</Bucket>"
                       b"<Key>docs/a.txt</Key><UploadId>stop-42</UploadId></InitiateMultipartUploadResult>")

        def do_PUT(self):
            query = self.query()
            n = len(events)
            require(n in (1, 2) and query == {"uploadId": ["stop-42"], "partNumber": [str(n)]},
                    "unexpected part or retry")
            require(int(self.headers["Content-Length"]) == block, "wrong part size")
            require(self.rfile.read(block) == (b"a" if n == 1 else b"b") * block, "wrong part bytes")
            events.append(f"part{n}")
            if n == 1:
                self.reply(tag='"tag-1"')
                return
            control.sendall(b"\x01")
            require(aborted.wait(12), "no abort while part 2 was waiting")
            self.close_connection = True

        def do_DELETE(self):
            require(self.query() == {"uploadId": ["stop-42"]}, "wrong upload aborted")
            require(events == ["start", "part1", "part2"], "premature or duplicate abort")
            events.append("abort")
            self.reply(status=204)
            control.sendall(b"\x02")
            aborted.set()

    with socket.socket(socket.AF_UNIX) as listener, Server(("127.0.0.1", 0), Handler) as server:
        listener.bind(str(root / "control.sock"))
        listener.settimeout(8)
        listener.listen(1)
        server.socket = tls.wrap_socket(server.socket, server_side=True)
        env["HICS_S3_PORT"] = str(server.server_port)
        with client(binary, "multipart", root, env):
            control, _ = listener.accept()
            with control:
                thread = threading.Thread(target=server.serve_forever)
                thread.start()
                try:
                    require(aborted.wait(20), "missing AbortMultipartUpload")
                finally:
                    server.shutdown()
                    thread.join()
    require(not errors and events == ["start", "part1", "part2", "abort"], f"{errors} {events}")
    require(payload.read_bytes() == b"a" * block + b"b" * block + b"end", "local source changed")
    print("PASS multipart cancelled at part 2, original UploadId aborted once")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("mode", choices=["udisks", "multipart"])
    parser.add_argument("binary", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    root = args.output.resolve()
    os.umask(0o077)
    fs = subprocess.check_output(["findmnt", "-n", "-T", root.parent, "-o", "FSTYPE"], text=True).strip()
    require(fs not in ("tmpfs", "ramfs", ""), "disk-backed output required")
    root.mkdir(mode=0o700)
    env = dict(PATH="/usr/bin", LANG="en_US.UTF-8", HOME=str(root), TMPDIR=str(root),
               XDG_RUNTIME_DIR=str(root), XDG_CONFIG_HOME=str(root / "config"),
               XDG_DATA_HOME=str(root / "data"), XDG_CACHE_HOME=str(root / "cache"),
               XDG_STATE_HOME=str(root / "state"))
    probe = udisks if args.mode == "udisks" else multipart
    probe(args.binary.resolve(strict=True), root, env)


if __name__ == "__main__":
    main()
