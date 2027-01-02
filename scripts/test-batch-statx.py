#!/usr/bin/env python3
"""Trace the same-mount private copy window using an existing libtest binary."""

import argparse
import os
from pathlib import Path
import re
import subprocess
import tempfile


CASE = "private_window_preserves_empty_dense_and_trailing_hole_lengths"


def raw_bits(field):
    bits = 0
    for token in field.split("|"):
        bits |= int(token, 0)
    return bits


def verify(lines, root):
    # Match the source itself, excluding out/a etc. and unrelated libc stats.
    prefix = re.escape(str(root)) + r"/[^/<>]+"
    stat = re.compile(
        rf'statx\((\d+)<({prefix})/([abc])>, "", ([^,]+), ([^,]+), .*\)\s+= 0$'
    )
    publish = re.compile(rf'linkat\(.*?, \d+<({prefix})/out>, "([abc])", .*\)\s+= 0$')
    events = []
    roots = set()
    pins = {}
    for line in lines:
        match = stat.search(line)
        if match:
            fd, directory, name, flags, mask = match.groups()
            if not raw_bits(mask) & 0x4000:  # STATX_MNT_ID_UNIQUE
                continue
            roots.add(directory)
            bits = raw_bits(flags)
            if not bits & 0x1000:  # AT_EMPTY_PATH
                raise RuntimeError(line)
            pins.setdefault(name, fd)
            role = "pin" if pins[name] == fd else "reopened"
            # AT_STATX_FORCE_SYNC and AT_STATX_DONT_SYNC (Linux UAPI).
            sync = {0x2000: "force", 0x4000: "cached"}.get(bits & 0x6000, "unexpected")
            events.append((name, role, sync))
        match = publish.search(line)
        if match:
            directory, name = match.groups()
            roots.add(directory)
            events.append((name, "publish", None))
    expected = [
        (name, role, sync)
        for name in "abc"
        for role, sync in (
            ("pin", "cached"),
            ("reopened", "force"),
            ("pin", "force"),
            ("publish", None),
        )
    ]
    if len(roots) != 1 or events != expected:
        raise RuntimeError(f"unexpected private window trace: {roots=} {events=} {expected=}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("copy_window", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve()
        log = root / "trace"
        subprocess.run(
            [
                "strace", "-qq", "-f", "-y", "-X", "raw", "-s", "4096", "-e", "trace=statx,linkat",
                "-o", log, args.copy_window.resolve(strict=True), "--exact", CASE,
            ],
            env=dict(os.environ, TMPDIR=str(root)),
            check=True,
            timeout=60,
        )
        verify(log.read_text().splitlines(), root)
    print("PASS: cached pin, forced reopened baseline, forced pin before publication x 3")


if __name__ == "__main__":
    main()
