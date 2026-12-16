#!/usr/bin/env python3
"""Measure ZIP open and root listing separately. Evict only the disposable fixture."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import zipfile

cli = Path(sys.argv[1]).resolve(strict=True)
with tempfile.TemporaryDirectory() as tmp:
    path = Path(tmp) / "fixture.zip"
    with zipfile.ZipFile(path, "w") as archive:
        for i in range(10_000):
            archive.writestr(f"file{i:05}.txt", b"x")
    with path.open("rb") as f:
        os.fsync(f.fileno())
        for n in range(5):
            os.posix_fadvise(f.fileno(), 0, 0, os.POSIX_FADV_DONTNEED)
            pages = int(subprocess.check_output(["fincore", "-n", "-o", "PAGES", path]))
            assert pages == 0, ("cannot certify cold file", pages)
            sample = json.loads(subprocess.check_output(
                [cli, "--bench", "archive", path, "--json"], timeout=15))
            print(json.dumps(dict(sample, trial=n+1, resident_pages=pages)))
            assert sample["entries"] == 10_000, sample
            assert sample["open_us"] <= 120_000 and sample["list_us"] <= 16_000, sample
