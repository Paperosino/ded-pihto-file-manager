"""Run the five million synthetic dirent probe independently of io_uring."""
import os
from pathlib import Path
import re
import subprocess as sp

workflow = Path("../.github/workflows/files-quality.yml").read_text()
if not re.search(r"^  schedule:\s*\n    - cron:", workflow, re.M) or "scripts/check-listing-nightly.py" not in workflow:
    raise SystemExit("missing scheduled listing check")
hook = Path(".githooks/pre-commit").read_text()
if "check-listing-nightly" in hook or "HICS_FM_RSS_LISTING" in hook:
    raise SystemExit("stress test must not run at commit time")
case = "streaming_dirents_retain_only_bounded_batches"
result = sp.run(["cargo","test","--locked","--offline","-p","hics-fm-backend-local",
                 "--lib",case,"--","--exact","--nocapture"],timeout=240,
                env=dict(os.environ,HICS_FM_RSS_LISTING="1"),text=True,
                stdout=sp.PIPE,stderr=sp.STDOUT)
print(result.stdout)
match = re.search(r"synthetic 5000000 dirents: peak RSS growth (\d+) KiB",result.stdout)
if result.returncode or f"test {case} ... ok" not in result.stdout or not match or int(match[1]) > 8192:
    raise SystemExit("missing or failed full memory measurement")
print("PASS VFS-095")
