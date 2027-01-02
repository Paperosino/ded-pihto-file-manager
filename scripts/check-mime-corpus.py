#!/usr/bin/env python3
"""Run the pinned shared-mime-info 2.5.1 golden corpus when its archive is available."""
from pathlib import Path
import json
import os
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
archive = Path(os.environ.get(
    "HICS_MIME_CORPUS",
    Path("/var/tmp/dpfm/shared-mime-info-2.5.1.tar.gz"),
))
if not archive.is_file():
    raise SystemExit(f"pinned MIME corpus unavailable: {archive}")
result = subprocess.run(
    [sys.executable, "-B", str(ROOT / "scripts/test-mime-corpus.py"), str(archive)],
    cwd=ROOT, timeout=1200, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
)
if result.returncode:
    sys.stdout.write(result.stdout.decode(errors="replace"))
    sys.stderr.write(result.stderr.decode(errors="replace"))
    raise SystemExit("MIME golden corpus failed")
report = json.loads(result.stdout)
if report.get("total") != 823 or report.get("passed") != 823 or report.get("errors"):
    raise SystemExit(f"MIME golden mismatch: {report}")
print(f"PASS MIME corpus total={report['total']} passed={report['passed']} errors=0")
