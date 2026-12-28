"""Inject faults only into the simulated, unprivileged ownership walk."""
import errno
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile


def run(binary, folder, injection, expected, count):
    log = folder / "trace"
    cmd = ["strace", "-qq", "-e", "trace=openat2,getxattrat,getxattr,fchownat", "-o", str(log)]
    if injection:
        cmd.append("--inject=" + injection)
    output = subprocess.check_output([*cmd, binary, "--probe"], timeout=8, text=True)
    trace = log.read_text()
    result = (f"changed=0 failed=1 error={expected} calls=0" if expected else
              "changed=1 failed=0 error=0 calls=1")
    if output.strip() != result or trace.count("INJECTED") != count:
        raise ValueError(f"{injection}: {output.strip()}, expected {result} and {count} injections")
    if "getxattr(" in trace or "fchownat(" in trace:
        raise ValueError("unexpected path access or real mutation")
    if not injection:
        table = re.search(r'openat2\(\d+, "thread-self/fd", .*RESOLVE_NO_XDEV.*'
                          r'RESOLVE_NO_MAGICLINKS.*RESOLVE_BENEATH.* = (\d+)', trace)
        queries = re.findall(r'getxattrat\((\d+), "(\d+)", 0, "security.capability".*ENODATA', trace)
        if not table or len(queries) != 2 or queries[0] != queries[1] or queries[0][0] != table[1]:
            raise ValueError("both capability checks must use the live numeric descriptor")
        directory, pin = queries[0]
        if len(re.findall(rf'openat2\({directory}, "{pin}", .*O_NOFOLLOW.*O_PATH.*RESOLVE_NO_XDEV'
                          r'.*RESOLVE_NO_MAGICLINKS.*RESOLVE_NO_SYMLINKS.*RESOLVE_BENEATH.* = \d+', trace)) != 2:
            raise ValueError("unconfined numeric link")


if __name__ == "__main__":
    executable = Path(sys.argv[1]).resolve(strict=True)
    if os.getuid() == 0 or executable.name != "ownership-walk-test":
        raise SystemExit("use the unprivileged simulated test binary")
    with tempfile.TemporaryDirectory(dir=os.environ["TMPDIR"]) as temp:
        for fault, error, count in [
            ("", 0, 0),
            ("getxattrat:retval=0:when=1", errno.EPERM, 1),
            ("getxattrat:retval=20:when=2", errno.EPERM, 1),
            ("getxattrat:error=EIO:when=2", errno.EIO, 1),
            ("getxattrat:error=ENOSYS:when=1", errno.ENOSYS, 1),
            ("openat2:error=EAGAIN:when=1..3", 0, 3),
            ("openat2:error=EAGAIN:when=1..4", errno.EPERM, 4),
            ("openat2:error=EXDEV:when=2", errno.EPERM, 1),
        ]:
            run(executable, Path(temp), fault, error, count)
    print("PASS descriptor table, capability checks, seven injected walk cases")
