"""Exercise the actual Linux openat2 retry boundary during RENAME_EXCHANGE.

Pass the backend-local libtest binary. Faults are injected into the reader
after its initial control lookup. The exchange worker never calls openat2.
"""
from pathlib import Path
import re
import subprocess
import sys
import tempfile

CASE = "namespace::tests::exchanged_directory_cannot_redirect_parent_lookup"


def run(binary, faults):
    with tempfile.TemporaryDirectory() as tmp:
        trace = Path(tmp) / "calls"
        done = subprocess.run([
            "strace", "-ff", "-qq", "-e", "trace=openat2,renameat2",
            "-e", f"inject=openat2:error=EAGAIN:when=2..{1+faults}",
            "-o", str(trace), str(binary), "--exact", CASE,
        ], check=True, timeout=60, stdout=subprocess.PIPE, text=True)
        if "1 passed" not in done.stdout:
            raise RuntimeError("rename race test was not executed")
        logs = [file.read_text().splitlines() for file in Path(tmp).glob("calls.*")]
    if not any("RENAME_EXCHANGE" in line and line.endswith("= 0")
               for lines in logs for line in lines):
        raise RuntimeError("missing successful directory exchange")
    readers = [[line for line in lines if line.startswith("openat2(")]
               for lines in logs if any("(INJECTED)" in line for line in lines)]
    if len(readers) != 1:
        raise RuntimeError("expected one injected reader")
    calls = readers[0]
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
    print(f"PASS {faults} injected EAGAIN, {len(calls)} confined opens")


if __name__ == "__main__":
    for count in (3, 4):
        run(Path(sys.argv[1]).resolve(strict=True), count)
