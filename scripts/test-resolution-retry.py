"""Exercise the actual Linux openat2 retry boundary during RENAME_EXCHANGE.

Pass the backend-local libtest binary. Faults are injected into the reader
after its initial control lookup. The exchange worker never calls openat2.
"""
from pathlib import Path
import re
import subprocess
import sys
import tempfile
from contextlib import nullcontext

CASE = "namespace::tests::exchanged_directory_cannot_redirect_parent_lookup"


def run(binary, faults, archive=None):
    if archive is not None:
        archive.mkdir(mode=0o700)
    with (tempfile.TemporaryDirectory() if archive is None else nullcontext(archive)) as tmp:
        trace = Path(tmp) / "calls"
        done = subprocess.run([
            "strace", "-ff", "-qq", "-e", "trace=openat2,renameat2",
            "-e", f"inject=openat2:error=EAGAIN:when=2..{1+faults}",
            "-o", str(trace), str(binary), "--exact", CASE, "--show-output", "--color", "never",
        ], timeout=60, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
        if archive is not None:
            (archive / "libtest.log").write_text(done.stdout)
        done.check_returncode()
        if (done.stdout.splitlines().count(f"test {CASE} ... ok") != 1
                or done.stdout.count("test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured;") != 1
                or re.search(r"(?im)^\s*(?:SKIP(?:PED)?|BLOCKED)\b", done.stdout)):
            raise RuntimeError("rename race test was not executed")
        logs = [file.read_text().splitlines() for file in Path(tmp).glob("calls.*")]
    total = verify(logs, faults)
    print(f"PASS {faults} injected EAGAIN, {total} confined opens")


def verify(logs, faults):
    readers = [i for i, lines in enumerate(logs) if any("(INJECTED)" in line for line in lines)]
    movers = [i for i, lines in enumerate(logs) if any("renameat2(" in line for line in lines)]
    if len(readers) != 1 or len(movers) != 1 or readers == movers:
        raise RuntimeError("expected separate reader and exchange threads")
    moves = [line for line in logs[movers[0]] if line.startswith("renameat2(")]
    calls = [line for line in logs[readers[0]] if line.startswith("openat2(")]
    if len(moves) != 2048 or len(set(moves)) != 1:
        raise RuntimeError("expected 2048 identical exchanges")
    move = re.fullmatch(r'renameat2\((\d+), "slot", (\d+), "slot", RENAME_EXCHANGE\)\s+= 0', moves[0])
    if not move or move[1] == move[2] or not calls or not calls[0].startswith(f"openat2({move[1]}, "):
        raise RuntimeError("lookup and exchange must share the inside directory")
    if len({line.split(")", 1)[0] for line in calls}) != 1:
        raise RuntimeError("reader changed the lookup arguments")
    if not all(re.search(r'= \d+$', call) for call in (calls[0], calls[-1])):
        raise RuntimeError("missing successful initial or final lookup")
    # A rejected group of four calls consumes one iteration. After three
    # faults, the fourth attempt still belongs to the original iteration.
    completed = attempts = 0
    for index, line in enumerate(calls):
        if not all(token in line for token in ('"slot/../marker"', "RESOLVE_BENEATH",
                                               "RESOLVE_NO_MAGICLINKS")):
            raise RuntimeError(line)
        if 1 <= index <= faults:
            if "EAGAIN" not in line or "(INJECTED)" not in line:
                raise RuntimeError(line)
        elif "(INJECTED)" in line or not re.search(r"= (?:[0-9]+$|-1 (?:EAGAIN|EXDEV) )", line):
            raise RuntimeError(f"uncontrolled lookup result: {line}")
        attempts += 1
        if "EAGAIN" not in line or attempts == 4:
            completed += 1
            attempts = 0
    if completed != 2050 or attempts or len(calls) < 2053:
        raise RuntimeError(f"unexpected lookup groups: {completed}, trailing: {attempts}")
    return len(calls)


if __name__ == "__main__":
    for count in (3, 4):
        run(Path(sys.argv[1]).resolve(strict=True), count)
