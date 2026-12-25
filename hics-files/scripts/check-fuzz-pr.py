#!/usr/bin/env python3
"""REQ-TEST-101: PR workflow fuzzes every parser target for at most 60s."""
from pathlib import Path
import re
ROOT = Path(__file__).resolve().parents[1]
workflow = (ROOT/'../.github/workflows/files-fuzz.yml').read_text()
targets = ['mime_magic','uri','thumbnail_png','trashinfo','search_query','desktop','exec','views','session','archive_zip','archive_tar','archive_7z']
problems=[]
if 'pull_request:' not in workflow: problems.append('missing pull_request trigger')
if "hics-files/fuzz/parsers/**" not in workflow or "hics-files/fuzz/archive/**" not in workflow: problems.append('missing parser paths')
missing=[t for t in targets if t not in workflow]
if missing: problems.append('missing targets: '+','.join(missing))
if 'timeout 60s' not in workflow or '-max_total_time=60' not in workflow: problems.append('missing 60s limit')
if 'nightly-2026-12-23' not in workflow: problems.append('nightly not pinned')
if problems:
    print('\n'.join(problems), file=__import__('sys').stderr); raise SystemExit('fuzz PR workflow incomplete')
print('PASS fuzz PR targets=12 limit=60s')
