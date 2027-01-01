"""E08: exercise the shipped ZLE hook on a real PTY without rebuilding Qt."""
import os
from pathlib import Path
import pty
import select
import tempfile
import time

source = Path("crates/hics-fm-qt/cpp/terminal_link.cpp").read_text()
hook = source.split('R"ZSH(')[1].split(')ZSH"')[0]
with tempfile.TemporaryDirectory() as directory:
    root = Path(directory)
    tricky = root / "тест : # ' $(touch UNEXPECTED)\nnew"
    tricky.mkdir()
    (root / ".zshrc").write_text(hook)
    for name in ("in", "out"):
        os.mkfifo(root / name, 0o600)
    rx, tx = [os.open(root / name, os.O_RDWR | os.O_NONBLOCK) for name in ("out", "in")]
    child, master = pty.fork()
    if not child:
        os.chdir(root)
        os.execve("/usr/bin/zsh", ["zsh", "-i"], dict(ZDOTDIR=directory, TERM="xterm",
                  HOME=directory, PATH="/usr/bin", LANG="C.UTF-8"))
    seen = {master: bytearray(), rx: bytearray()}

    def expect(fd, value):
        deadline = time.monotonic() + 4
        while value not in seen[fd]:
            left = deadline - time.monotonic()
            if left <= 0:
                raise RuntimeError((value, seen))
            for ready in select.select([rx, master], [], [], left)[0]:
                seen[ready].extend(os.read(ready, 8192))
        del seen[fd][:seen[fd].index(value) + len(value)]

    try:
        expect(rx, b"0:" + bytes(root) + b"\0")
        os.write(master, b"print FIRST")
        expect(master, b"FIRST")
        os.write(tx, b"1:" + bytes(tricky) + b"\0")
        os.write(master, b"; pwd > before\n")
        expect(rx, b"1:" + bytes(tricky) + b"\0")
        if (root / "before").read_bytes() != bytes(root) + b"\n" or (root / "UNEXPECTED").exists():
            raise RuntimeError("interrupted line or interpolated a path")
        os.write(tx, b"2:" + bytes(root / "absent") + b"\0")
        expect(rx, b"2:\0")
        if Path(f"/proc/{child}/cwd").readlink() != tricky:
            raise RuntimeError("failed cd changed cwd")
        print("PASS ZLE unfinished line, literal path, missing folder")
    finally:
        for fd in (master, rx, tx):
            os.close(fd)
        os.waitpid(child, 0)
