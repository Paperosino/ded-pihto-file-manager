#!/usr/bin/env python3
"""Runs only in a fresh private TemporaryDirectory; requires an already built binary."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

binary = str(Path(sys.argv[1] if len(sys.argv) > 1 else
    Path(__file__).parent / 'target/debug/hics-yazi-backend-experiment').resolve())

def run(*args, payload=b'', success=True):
    p = subprocess.run([binary, *map(os.fsdecode, args)], input=payload,
                       capture_output=True, timeout=30)
    events = [json.loads(line) for line in p.stdout.splitlines()]
    assert (p.returncode == 0) == success, (p.returncode, events, p.stderr)
    assert events, p.stderr
    return events

with tempfile.TemporaryDirectory(prefix='hics-yazi-fixture-') as temp:
    root = Path(temp).resolve()
    source = root / 'source'
    source.mkdir(mode=0o700)
    staging = root / 'staging'
    staging.mkdir(mode=0o700)
    raw_name = b'raw-\xff-\n-file'
    raw_path = os.fsencode(source) + b'/' + raw_name
    content = bytes(range(256)) * 4096
    with open(raw_path, 'wb') as f:
        f.write(content)
    listing = run('list', source)
    entry = next(e for e in listing if e['event'] == 'entry')
    assert bytes(entry['name_bytes']) == raw_name, entry
    assert entry['stat']['size'] == len(content)
    assert run('stat', raw_path)[0]['stat']['size'] == len(content)
    target = staging / 'copied'
    copied = run('copy', raw_path, target)
    assert copied[-1]['event'] == 'done', copied
    assert target.read_bytes() == content
    assert copied[-1]['bytes'] == len(content)
    # Occupied files are rejected before invoking the upstream truncating copier.
    assert run('copy', raw_path, target, success=False)[-1]['event'] == 'error'
    assert target.read_bytes() == content
    public = root / 'public'
    public.mkdir(mode=0o755)
    run('copy', raw_path, public / 'forbidden', success=False)
    assert not (public / 'forbidden').exists()
    link = staging / 'symlink-target'
    link.symlink_to(target)
    run('copy', raw_path, link, success=False)
    assert target.read_bytes() == content
    # Deterministic pending-input cancellation at startup; not a claim of mid-I/O cancellation.
    cancelled = run('copy', raw_path, staging / 'cancelled', payload=b'x')
    assert cancelled[-1]['event'] == 'cancelled', cancelled
    assert os.path.getsize(raw_path) == len(content)
print('PASS: real Yazi list/stat, raw names, copy bytes, occupied/symlink/public destination guards, startup cancellation')
