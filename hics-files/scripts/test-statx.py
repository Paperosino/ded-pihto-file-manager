#!/usr/bin/env python3
"""Verify real Linux statx requests, separately from warm-cache timing."""

import functools
import json
import operator
import os
import re
import subprocess
import tempfile
from pathlib import Path


def cargo(*args):
    output = subprocess.check_output(
        ["cargo", *args, "--locked", "--offline", "--message-format=json"], text=True
    )
    return {
        item["target"]["name"]: item["executable"]
        for item in map(json.loads, output.splitlines())
        if item.get("executable")
    }


def bits(value):
    return functools.reduce(operator.or_, (int(word, 0) for word in value.split("|")))


def trace(tmp, args, name, mask, flags):
    log = tmp / "requests"
    subprocess.run(
        [
            "strace",
            "-f",
            "-Y",
            "-yy",
            "-qq",
            "-X",
            "raw",
            "-e",
            "trace=statx",
            "-o",
            log,
            *args,
        ],
        check=True, env=dict(os.environ,HICS_FM_DISABLE_IO_URING="1"),
        stdout=subprocess.DEVNULL,
    )
    rows = [
        line
        for line in log.read_text().splitlines()
        if f'"{name}",' in line and (name or "/statx-marker>" in line)
    ]
    if len(rows) != 1:
        raise RuntimeError(f"expected one request for {name!r}: {rows}")
    # The listing fixture uses a current-thread runtime, so only a blocking
    # worker can issue this request outside the caller on a Tokio thread.
    if "<tokio-runtime-" not in rows[0]:
        raise RuntimeError(f"unexpected metadata worker: {rows[0]}")
    # strace prints the sync mode separately, even in raw mode.
    m = re.search(r'", ([0-9a-fx|]+), ([0-9a-fx|]+),', rows[0])
    if not m or tuple(bits(value) for value in m.groups()) != (flags, mask):
        raise RuntimeError(f"unexpected request: {rows[0]}")
    print(f"PASS {args[0].split('/')[-1]} {name!r} flags={flags:#x} mask={mask:#x}")


def main():
    if not os.environ.get("TMPDIR"):
        raise RuntimeError("set TMPDIR to a disk-backed fixture directory")
    cli = cargo("build", "-p", "hics-fm-cli")["hics-fm-cli"]
    listing = cargo(
        "test", "-p", "hics-fm-backend-local", "--test", "listing", "--no-run"
    )["listing"]
    with tempfile.TemporaryDirectory() as directory:
        tmp = Path(directory)
        target = tmp / "statx-marker"
        target.write_bytes(b"x")
        # Linux UAPI. -X raw avoids strace abbreviating BASIC_STATS|BTIME as ALL.
        basic, birth, mount = 0x7FF, 0x800, 0x4000
        nofollow, noauto, empty = 0x100, 0x800, 0x1000
        cached, force = 0x4000, 0x2000
        trace(
            tmp,
            [listing, "--exact", "listing_preserves_bytes_symlinks_and_generation"],
            "broken",
            basic,
            nofollow | noauto | cached,
        )
        for flag, sync in [([], cached), (["--refresh"], force)]:
            trace(
                tmp,
                [cli, "stat", target, "--follow", *flag],
                target.name,
                basic | birth | mount,
                noauto | sync,
            )
            trace(
                tmp,
                [cli, "stat", target, *flag],
                "",
                basic | birth | mount,
                noauto | sync | nofollow | empty,
            )


if __name__ == "__main__":
    main()
