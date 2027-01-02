#!/usr/bin/env python3
"""REQ-META-077/079: real root-owned SUID copy reaches the GUI report."""
import argparse
import os
from pathlib import Path
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
parser = argparse.ArgumentParser()
parser.add_argument("--language", choices=("en", "ru"), default="en")
parser.add_argument("--binary", type=Path, default=ROOT / "target/debug/hics-fm-app")
args = parser.parse_args()
binary = args.binary.resolve()
if not binary.is_file():
    raise SystemExit(f"binary not found: {binary}")
source = Path("/usr/bin/passwd")
before = source.stat()
if before.st_uid != 0 or not before.st_mode & 0o4000:
    raise SystemExit(f"root-owned setuid fixture unavailable: {source} mode={before.st_mode:#o} uid={before.st_uid}")
base = Path(os.environ.get("TMPDIR") or "/var/tmp")
base.mkdir(parents=True, exist_ok=True)
out = Path(tempfile.mkdtemp(prefix="hics-copy-owner-", dir=base))
env = dict(os.environ)
env.update(
    HICS_FM_SMOKE_COPY_JOB="1",
    HICS_FM_SMOKE_COPY_REPORT="1",
    HICS_FM_SMOKE_COPY_OWNER="1",
    HICS_FM_UI_LANGUAGE=args.language,
)
log = out / "gui-smoke.log"
with log.open("w") as stream:
    result = subprocess.run(
        [sys.executable, "-B", str(ROOT / "scripts/gui-smoke.py"),
         "--binary", str(binary), "--output", str(out / "owner.png")],
        env=env, stdout=stream, stderr=subprocess.STDOUT, timeout=600,
    )
if result.returncode:
    raise SystemExit(f"owner-warning GUI smoke failed; see {log}\n{log.read_text()[-2500:]}")
text = log.read_text(errors="replace")
if "PASS: root-owned SUID copy owner warning visible in expanded report detail" not in text:
    raise SystemExit("owner warning detail visibility marker missing from GUI smoke")
if "PASS: root-owned SUID copy report warning and target state" not in text:
    raise SystemExit("owner warning target-state marker missing from GUI smoke")
after = source.stat()
if (after.st_uid, after.st_mode & 0o7000) != (0, 0o4000):
    raise SystemExit(f"root-owned source changed: uid={after.st_uid} mode={after.st_mode:#o}")
print("PASS: real root-owned SUID copy warning, saved/reopened report and target state")
