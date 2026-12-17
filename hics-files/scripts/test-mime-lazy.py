#!/usr/bin/env python3
"""REQ-META-101: 10k names must be listed without opening any of those files."""
import argparse
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
parser = argparse.ArgumentParser()
parser.add_argument("--binary", type=Path, default=ROOT / "target/debug/hics-fm-app")
args = parser.parse_args()
binary = args.binary.resolve()
if not binary.is_file():
    raise SystemExit(f"binary not found: {binary}")
if shutil.which("strace") is None:
    raise SystemExit("strace is required for the REQ-META-101 openat proof")

base = Path(os.environ.get("TMPDIR") or "/var/tmp")
base.mkdir(parents=True, exist_ok=True)
out = Path(tempfile.mkdtemp(prefix="hics-mime-lazy-", dir=base))
wrapper = out / "trace-wrapper.sh"
trace = out / "openat.log"
home_file = out / "home.txt"
wrapper.write_text(
    "#!/bin/sh\n"
    f"echo \"$HOME\" > {home_file}\n"
    f"exec strace -f -qq -e trace=openat -o {trace} -- {binary} \"$@\"\n"
)
wrapper.chmod(0o755)
env = dict(os.environ)
env.update(
    HICS_TRACE_HOME=str(home_file),
    HICS_TRACE_LOG=str(trace),
    HICS_FM_TEST_PREFIX_10K="1",
    HICS_FM_SMOKE_TYPEAHEAD="1",
    HICS_FM_UI_LANGUAGE="ru",
)
log = out / "gui-smoke.log"
with log.open("w") as stream:
    result = subprocess.run(
        [sys.executable, "-B", str(ROOT / "scripts/gui-smoke.py"),
         "--binary", str(wrapper), "--output", str(out / "list.png")],
        env=env, stdout=stream, stderr=subprocess.STDOUT, timeout=600,
    )
if result.returncode:
    raise SystemExit(f"10k listing smoke failed; see {log}\n{log.read_text()[-2500:]}")
home = Path(home_file.read_text().strip())
text = trace.read_text(errors="replace")
lines = [line for line in text.splitlines() if "openat(" in line]
# The app necessarily opens libraries/configs and its directory; the fixture files
# themselves (and any other file below the private HOME) must not be among them.
home_hits = [line for line in lines if str(home) in line]
txt_hits = [line for line in lines if re.search(r'"[^"]+\.txt"', line)]
if home_hits or txt_hits:
    raise SystemExit(
        "REQ-META-101 failed: listed files were opened\n"
        + "\n".join((home_hits + txt_hits)[:12])
    )
listing = [line for line in log.read_text(errors="replace").splitlines()
           if "10000 directory rows" in line or "PASS type-ahead prefix" in line]
if len(listing) < 2:
    raise SystemExit(f"listing evidence missing from {log}")
print(f"PASS: 10000 names listed; {len(lines)} openat calls; no fixture file under {home} "
      f"and no .txt file opened; trace {trace}")
