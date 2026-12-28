"""Kill a size worker at rename and give its real outstanding lease to the reclaimer."""
from pathlib import Path
import os
import signal
import socket
import subprocess
import sys
import tempfile


def main(app):
    with tempfile.TemporaryDirectory() as work:
        root = Path(work) / "Trash"
        root.mkdir(mode=0o700)
        for folder in ("files", "info"):
            (root / folder).mkdir(mode=0o700)
        cache = root / "directorysizes"
        cache.write_bytes(b"old")
        trace = Path(work) / "trace"
        sender, child = socket.socketpair(socket.AF_UNIX, socket.SOCK_DGRAM)
        reader, writer = socket.socketpair(socket.AF_UNIX, socket.SOCK_DGRAM)
        parent = str(os.getpid())
        with sender, child, reader, writer:
            sender.send(os.fsencode(work))
            for fd in (writer, reader):
                socket.send_fds(sender, [b"S"], [fd.fileno()])
            # -D preserves the caller PID used to authenticate the control channel.
            run = subprocess.run(
                ["strace", "-D", "-o", str(trace), "-e", "trace=renameat,renameat2,openat2,linkat,recvmsg,sendmsg",
                 "-e", "inject=renameat,renameat2:signal=SIGKILL:error=EINTR",
                 app, "--hics-mounted-trash-size", parent, "1", "0"],
                stdin=child, stdout=subprocess.PIPE, timeout=8, env={"PATH": "/usr/bin"}, cwd="/", check=False)
            if run.returncode != -signal.SIGKILL or not list(root.glob(".directorysizes.*.tmp")):
                raise SystemExit(f"missing named stage {run.returncode}: {trace.read_text()[-1600:]}")
            (stage,) = root.glob(".directorysizes.*.tmp")
            if run.returncode != -signal.SIGKILL or cache.read_bytes() != b"old":
                raise SystemExit(f"interruption failed {run.returncode}: {trace.read_text()}")
            subprocess_result = subprocess.run(
                [app, "--hics-mounted-reclaim", parent, "0", "0"],
                stdin=reader, stdout=subprocess.PIPE, timeout=5, cwd="/", env={}, check=False)
            if (subprocess_result.returncode != 47 or os.path.lexists(stage)
                    or cache.read_bytes() != b"old"):
                raise SystemExit("stage leaked or prior cache changed")
        print("PASS directorysizes: interrupted rename, actual worker lease reclaimed")


if __name__ == "__main__":
    main(str(Path(sys.argv[1]).resolve(strict=True)))
