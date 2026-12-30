#!/usr/bin/python3
"""Delay the first SSH_FXP_READDIR on a disposable SSHFS loopback."""
import os
from pathlib import Path
import subprocess
import sys
import time

root = Path(os.environ["TAB_FIXTURE"])
with subprocess.Popen(["setpriv", "--bounding-set=-all", "--inh-caps=-all", "--ambient-caps=-all", "bwrap", "--unshare-all", "--die-with-parent", "--ro-bind", "/usr", "/usr",
                       "--symlink", "usr/lib", "/lib64", "--symlink", "usr/lib", "/lib",
                       "--dev", "/dev", "--proc", "/proc", "--ro-bind", "/etc", "/etc",
                       "--ro-bind", str(root / "export"), "/export", "--chdir", "/export",
                       "/usr/lib/ssh/sftp-server", "-R"], stdin=subprocess.PIPE) as peer:
    while header := sys.stdin.buffer.read(4):
        size = int.from_bytes(header, "big")
        if len(header) != 4 or size < 1 or size > 1 << 20:
            raise ValueError("invalid SFTP header")
        packet = sys.stdin.buffer.read(size)
        if len(packet) != size:
            raise EOFError("short SFTP message")
        if packet[0] == 12 and not (root / "blocked").exists():
            (root / "blocked").touch(exist_ok=False)
            deadline = time.monotonic() + 15
            while not (root / "release").exists():
                if time.monotonic() > deadline:
                    raise TimeoutError("no release")
                time.sleep(0.01)
            (root / "released").touch(exist_ok=False)
        peer.stdin.write(header + packet)
        peer.stdin.flush()
