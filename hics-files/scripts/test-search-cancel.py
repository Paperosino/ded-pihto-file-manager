"""Measure cooperative cancellation on a private 500k-entry disk corpus."""
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

base = Path("/var/tmp/dpfm")
kind = subprocess.check_output(["findmnt", "-n", "-o", "FSTYPE", "-T", base], text=True).strip()
if kind in ("", "tmpfs", "ramfs") or shutil.disk_usage(base).free < 30 * 2**30:
    raise SystemExit("Require disk storage and 30 GiB free")
with tempfile.TemporaryDirectory(dir=base, prefix="cancel-") as work:
    root = Path(work) / "corpus"
    root.mkdir()
    for part in range(500):
        directory = root / str(part)
        directory.mkdir()
        for number in range(1000):
            (directory / str(number)).touch(exist_ok=False)
    print("Created 500000 files", flush=True)
    test = subprocess.run(["cargo", "test", "--offline", "--locked", "-p", "hics-fm-search",
                    "--lib", "execution::tests::cancel_disk_walk", "--", "--exact", "--nocapture"],
                   env=dict(os.environ, HICS_SEARCH_CANCEL_ROOT=str(root)), stdout=subprocess.PIPE, text=True, check=True)
    print(test.stdout)
    if "test result: ok. 1 passed" not in test.stdout:
        raise SystemExit("Expected one cancellation test")
