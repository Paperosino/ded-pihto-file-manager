"""Positive network control through the product's explicit WebDAV route."""
import os
from pathlib import Path
import re
import shlex
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "scripts"))
from network_oracle import TRACE, hits

binary = Path(sys.argv[1]).resolve(strict=True)
os.umask(0o077)
with tempfile.TemporaryDirectory(prefix="explicit-dav-") as work:
    root = Path(work)
    trace = root/"calls"
    wrapper = root/"app"
    wrapper.write_text("#!/bin/sh\nexec " + shlex.join([*TRACE, "-o", str(trace), "--", str(binary)])
                       + ' "$@"\n')
    wrapper.chmod(0o700)
    run = subprocess.run([sys.executable, "-B", "scripts/batch-rename-smoke.py", "--flow", "dav",
                          "--locale", "en", "--binary", wrapper, "--output", root/"result"],
                         timeout=100, check=True, stdout=subprocess.PIPE, text=True)
    accepted = re.findall(r"^DAV accepted connections: (\d+)$", run.stdout, re.M)
    receipts = re.findall(r"^PASS storage receipts: (\d+)$", run.stdout, re.M)
    sockets = hits(trace).count("socket")
    if len(accepted) != 1 or int(accepted[0]) != sockets or sockets == 0:
        raise SystemExit(f"unmatched DAV sockets: opened {sockets}, accepted {accepted}")
    if len(receipts) != 1 or int(receipts[0]) < 6:
        raise SystemExit("missing DAV journal receipts")
    print(f"MEASURE DAV sockets={sockets} accepted={accepted[0]} receipts={receipts[0]}")
    print("PASS REQ-SEC-140 explicit DAV transfer with journal")
    print("PASS REQ-SEC-140 IP socket count matches fixture")
    print("SUMMARY sec-140: 2 PASS, 0 FAIL/GAP; 1 ids covered")
