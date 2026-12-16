#!/usr/bin/env python3
"""Check real submissions and failover on the same private directory without changing system policy."""
from fixture_checks import fixture_check
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

cli = Path(sys.argv[1]).resolve(strict=True)
with tempfile.TemporaryDirectory() as work:
    base = Path(work)
    root = base / "directory"
    root.mkdir()
    for i in range(1025):
        (root / f"item-{i}").write_bytes(b"x" * i)
    (root / os.fsdecode(b"item-\xff")).touch()
    (root / "link").symlink_to("missing")
    alias = base / "alias"
    alias.symlink_to(root)

    def trace(mode):
        log = base / mode
        env = dict(os.environ, HOME=work, HICS_FM_DISABLE_IO_URING=str(int(mode == "off")))
        inject = [] if mode in ("native", "off") else ["-e", "inject=io_uring_setup:error=" + mode]
        output = subprocess.check_output(
            ["strace", "-qq", "-f", "-o", log, "-e", "trace=openat,getdents64,statx,io_uring_setup,io_uring_enter",
             *inject, cli, "list", alias, "--details", "--json"], env=env, timeout=30)
        rows = json.loads(output)
        fixture_check(len(rows) == 1027 and all(row["metadata_available"] for row in rows))
        fixture_check(all(row["size"] == int(row["name"][5:]) for row in rows if row["name"][5:].isdigit()))
        data = log.read_text()
        fixture_check(re.search(r'openat\(\d+, "\.", [^)]*O_NOFOLLOW[^)]*O_CLOEXEC[^)]*O_DIRECTORY', data))
        fixture_check("getdents64(", 'in', data)
        individual = len(re.findall(r'statx\(\d+, "item-', data))
        if mode == "native":
            sizes = list(map(int, re.findall(r'io_uring_enter\(\d+, (\d+),', data)))
            assert sizes and max(sizes) == 63 and sum(sizes) >= len(rows), sizes
            fixture_check(not individual and "IORING_SETUP_SQPOLL" not in data)
            print("PASS ring metadata", len(rows), "entries,", len(sizes), "enters")
        else:
            assert individual == 1026 and "io_uring_enter(" not in data, (mode, individual)
            if mode == "off":
                fixture_check("io_uring_setup(", 'not in', data)
            else:
                fixture_check(data.count("io_uring_setup(") == 1 and "INJECTED" in data)
        return rows

    reference = trace("off")
    for option in ("native", "ENOSYS", "EPERM", "EACCES"):
        assert trace(option) == reference, (option, "mismatched entries or ordering")
        print("PASS", option, "matches disabled-ring listing")

    # Validate injected DT_UNKNOWN and real post-submit cancellation in isolation.
    artifacts = subprocess.check_output(
        ["cargo", "test", "--offline", "--locked", "-p", "hics-fm-backend-local",
         "--lib", "--no-run", "--message-format=json"], text=True)
    binary, = [r["executable"] for r in map(json.loads, artifacts.splitlines()) if r.get("executable")]
    for case in ("unknown_batch_uses_metadata_even_when_stat_all_is_off",
                 "cancel_after_submission_drains_original_and_cancel_completions"):
        log = base / case
        report = subprocess.check_output(
            ["strace", "-qq", "-f", "-o", log, "-e", "trace=io_uring_setup,io_uring_enter,close,statx",
             binary, case, "--nocapture"], timeout=20, text=True,
            env=dict(os.environ, HICS_FM_DISABLE_IO_URING="0"))
        assert "1 passed" in report, report
        events = log.read_text()
        fd, = re.findall(r'io_uring_setup\(64, .*?\)\s+= (\d+)', events)
        submissions = list(map(int, re.findall(r'io_uring_enter\(' + fd + r', (\d+),', events)))
        assert submissions[0] == 63, events
        if case.startswith("cancel"):
            assert 1 in submissions and submissions[-1] == 63, submissions
        after = events.rsplit("io_uring_enter(", 1)[1]
        assert re.search(r'close\(' + fd + r'\)\s+= 0', after), after
        print("PASS", case, submissions, "ring closed")
