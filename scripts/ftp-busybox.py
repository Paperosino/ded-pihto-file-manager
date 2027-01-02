"""Pass the real FTP client's control stream to a disposable BusyBox ftpd."""

from fixture_checks import fixture_check
import os
import socket
import socketserver
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path


def docker(*args):
    return subprocess.check_output(["docker", *args])


with socket.socket() as probe:
    probe.bind(("127.0.0.1", 0))
    port = probe.getsockname()[1]
commands = []


class Control(socketserver.StreamRequestHandler):
    def handle(self):
        with socket.create_connection(("127.0.0.1", port), 5) as peer:

            def relay():
                while chunk := peer.recv(65536):
                    self.wfile.write(chunk)

            replies = threading.Thread(target=relay, daemon=True)
            replies.start()
            try:
                for line in self.rfile:
                    command = line.split(b" ", 1)[0].strip()
                    commands.append(line.strip() if command == b"TYPE" else command)
                    peer.sendall(line)
            finally:
                peer.shutdown(socket.SHUT_WR)
                replies.join(timeout=5)


# The server's ephemeral passive ports and its control port must share loopback.
cid = (
    docker(
        "run",
        "-d",
        "--pull=never",
        "--network=host",
        "busybox:1.37",
        "sh",
        "-ec",
        'mkdir /files; echo hello >/files/test.txt; exec tcpsvd 127.0.0.1 "$1" ftpd -A -w /files',
        "fixture",
        str(port),
    )
    .decode()
    .strip()
)
try:
    deadline = time.monotonic() + 10
    while True:
        try:
            socket.create_connection(("127.0.0.1", port), 1).close()
            break
        except OSError:
            if time.monotonic() > deadline:
                raise
            time.sleep(0.1)
    with (
        tempfile.TemporaryDirectory(dir="/var/tmp/dpfm") as folder,
        socketserver.ThreadingTCPServer(("127.0.0.1", 0), Control) as bridge,
    ):
        root = Path(folder)
        (root / "source").write_bytes(bytes(range(256)) * 1024)
        env = dict(os.environ, HICS_FTP_PORT=str(bridge.server_address[1]), HOME=folder)
        thread = threading.Thread(target=bridge.serve_forever, daemon=True)
        thread.start()
        try:
            subprocess.run([sys.argv[1]], env=env, check=True, timeout=45)
        finally:
            bridge.shutdown()
            thread.join()
        print(commands)
        fixture_check(not set(commands).intersection({b"PORT", b"EPRT", b"REST", b"APPE"}))
        for op in [b"STOR", b"RETR", b"SIZE"]:
            fixture_check(op, 'in', commands)
            for i, cmd in enumerate(commands):
                if cmd == op:
                    start = max(j for j in range(i) if commands[j] == b"USER")
                    fixture_check(b"TYPE I", 'in', commands[start:i])
        files = docker("exec", cid, "ls", "/files").decode().splitlines()
        (uploaded,) = [f for f in files if f.endswith("-source.bin")]
        fixture_check((
            docker("exec", cid, "cat", "/files/" + uploaded)
            == (root / "source").read_bytes()
        ))
        fixture_check((root / "test.txt").read_bytes(), '==', b"hello\n")
        print("PASS: BusyBox TYPE I, passive transfers and exact contents")
finally:
    docker("rm", "-fv", cid)
