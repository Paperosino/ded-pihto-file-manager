#!/usr/bin/env python3
"""REQ-ENG-009: tracked files must not contain developer paths or secret tokens."""
from pathlib import Path
import re
import subprocess
import sys
ROOT = Path(__file__).resolve().parents[1]
DETECTORS = {'qa/privacy/run.py','ci/check_artifacts.py','scripts/artifact_privacy.py'}
# Build the literal separately so this detector remains in its own scan.
LOCAL_HOME = "/home/" + "paperos" + "/"
PATTERNS = re.compile(re.escape(LOCAL_HOME) + r'|/Users/[A-Za-z0-9._-]+/|-----BEGIN [A-Z ]*PRIVATE KEY-----|gh[pousr]_[A-Za-z0-9]{30,}|github_pat_[A-Za-z0-9_]{40,}|AKIA[0-9A-Z]{16}')
if not PATTERNS.search(LOCAL_HOME + "project") or PATTERNS.search(LOCAL_HOME[:-1] + "-fixture/"):
    raise SystemExit("developer path boundary check failed")
files = subprocess.check_output(['git','ls-files','-z'], cwd=ROOT).split(b'\0')
bad=[]; count=0
for raw in files:
    if not raw: continue
    name = raw.decode()
    path = ROOT/name
    if not path.is_file() or name in DETECTORS: continue
    count += 1
    text = path.read_bytes().decode('utf-8','ignore')
    if PATTERNS.search(text): bad.append(name)
if bad:
    print('\n'.join(bad[:30]), file=sys.stderr); raise SystemExit('developer path or secret pattern found')
print(f'PASS developer paths and secret patterns absent files={count}')
