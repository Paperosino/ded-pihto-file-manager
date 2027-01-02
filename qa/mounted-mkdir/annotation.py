"""Probe the application's real annotation worker with a private XDG tree.

The production parent/kill/journal protocol is tested by mounted_annotation.
Here the fixture controls the grant byte and inspects the xattr independently.
"""
import json
import os
from pathlib import Path
import socket
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "scripts"))
from fixture_checks import fixture_check


KEY = "user.hics.comment"
VALUE = "Проверка · comment fixture"


def receive(channel, count):
    data = bytearray()
    while len(data) < count:
        frame = channel.recv(count - len(data))
        fixture_check(bool(frame), "==", True, invariant="worker closed mid-frame")
        data.extend(frame)
    return bytes(data)


def probe(app, root, case):
    path = root / case
    path.write_bytes(b"fixture")
    os.setxattr(path, KEY, b"initial")
    stat = path.stat()
    seconds, nanos = divmod(stat.st_ctime_ns, 1_000_000_000)
    expected = [os.major(stat.st_dev), os.minor(stat.st_dev), stat.st_ino]
    payload = json.dumps({
        "cache": list(os.fsencode(root / "state")),
        "path": list(os.fsencode(path)),
        "action": "comment",
        "value": VALUE,
        "expected": expected,
        "snapshot": {"revision": f"{seconds}:{nanos}:{stat.st_size}",
                     "values": {"comment": "stale" if case == "stale" else "initial"}},
    }).encode()
    host, child = socket.socketpair()
    with host, child, subprocess.Popen(
        [app, "--hics-mounted-annotation"], stdin=child, cwd=root,
        stdout=subprocess.PIPE, stderr=subprocess.PIPE, close_fds=True,
        env={**os.environ, "HOME": str(root), "XDG_CACHE_HOME": str(root / "cache"),
             "XDG_CONFIG_HOME": str(root / "config"), "XDG_DATA_HOME": str(root / "data")},
    ) as process:
        child.close()
        host.settimeout(4)
        try:
            host.sendall(len(payload).to_bytes(4, "big") + payload)
            if case != "stale":
                fixture_check(receive(host, 1), "==", b"@", invariant=f"request admission: {case}")
                observation = json.loads(receive(host, receive(host, 1)[0]))
                fixture_check([observation[k] for k in ("device_major", "device_minor", "inode")],
                              "==", expected, invariant=f"pinned file: {case}")
                fixture_check(os.getxattr(path, KEY), "==", b"initial",
                              invariant=f"attribute before grant: {case}")
                if case == "swap":
                    path.rename(root / "pinned")
                    path.write_bytes(b"new")
                    os.setxattr(path, KEY, b"replacement")
                host.sendall(b"!" if case == "deny" else b"_")
            fixture_check(receive(host, 1)[0], "==", 0 if case == "success" else 2,
                          invariant=f"worker terminal response: {case}")
            out, err = process.communicate(timeout=4)
            fixture_check(process.returncode, "==", 0, invariant=f"worker exit: {case}")
            fixture_check(not (out or err), "==", True, invariant=f"silent worker: {case}")
        finally:
            if process.poll() is None:
                process.kill()
                process.wait(timeout=2)
    if case == "swap":
        fixture_check(os.getxattr(root / "pinned", KEY), "==", b"initial",
                      invariant="original was not edited after replacement")
        fixture_check(os.getxattr(path, KEY), "==", b"replacement",
                      invariant="replacement was not edited")
    else:
        fixture_check(os.getxattr(path, KEY), "==", VALUE.encode() if case == "success" else b"initial",
                      invariant=f"published attribute: {case}")
    print(f"PASS application annotation xattr {case}")


if __name__ == "__main__":
    executable = Path(sys.argv[1]).resolve(strict=True)
    scratch = Path(os.environ["TMPDIR"]).resolve(strict=True)
    fs = subprocess.check_output(["findmnt", "-no", "FSTYPE", "-T", scratch], text=True).strip()
    fixture_check(fs, "not in", ("tmpfs", "ramfs", ""), invariant="disk-backed scratch")
    with tempfile.TemporaryDirectory(dir=scratch) as work:
        for mode in ("success", "deny", "stale", "swap"):
            probe(executable, Path(work), mode)
