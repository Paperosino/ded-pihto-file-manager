#!/usr/bin/env python3
"""Measure peak child RSS and read volume on repeated, byte-identical members."""
from fixture_checks import fixture_check
import hashlib
import json
import os
from pathlib import Path
import random
import re
import resource
import subprocess
import sys
import tempfile
import zipfile

cli = Path(sys.argv[1]).resolve(strict=True)
with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    source = root / "sequence.zip"
    data = random.Random(901).randbytes(256 * 1024)
    checksum = hashlib.sha256(data * 32).digest()
    with zipfile.ZipFile(source, "w", zipfile.ZIP_DEFLATED, compresslevel=1) as archive:
        for i in range(12):
            with archive.open(str(i), "w") as member:
                for _ in range(32):
                    member.write(data)
    trace = root / "reads"
    dest = root / "result"
    env = dict(os.environ, HOME=tmp, XDG_STATE_HOME=tmp)
    proc = subprocess.run(["strace", "-qq", "-f", "-yy", "-s", "1", "-e", "trace=read",
                           "-o", trace, cli, "--op", "extract", source, dest, "--json"],
                          capture_output=True, env=env, timeout=60, check=True)
    rss = resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss
    assert rss < 64 * 1024, ("peak RSS KiB for 12 x 8 MiB sequential extraction", rss)
    fixture_check(json.loads(proc.stdout.splitlines()[-1])["event"], '==', "complete")
    reads = sum(int(m[1]) for line in trace.read_text().splitlines() if str(source) in line
                if (m := re.search(r" = (\d+)$", line)))
    with zipfile.ZipFile(source) as archive:
        compressed = sum(entry.compress_size for entry in archive.infolist())
    assert compressed <= reads < compressed + 1024 * 1024, (compressed, reads)
    for i in range(12):
        with (dest / str(i)).open("rb") as f:
            assert hashlib.file_digest(f, "sha256").digest() == checksum, i
    print(f"PASS sequential 96 MiB, peak RSS {rss} KiB, compressed {compressed}, read {reads}")
