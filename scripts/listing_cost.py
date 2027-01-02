"""Measure §4 metadata + natural ordering separately from the §8.2 syscall trace."""
import os
import re
import shutil
import statistics
import subprocess

ROWS = 100_000
COST = "Стоимость на запись (100k, ext4, тёплый)"
CALLS = "Syscall на запись"
TRACE = ("getdents64", "statx", "openat", "openat2", "copy_file_range", "renameat2",
         "io_uring_setup", "io_uring_enter", "io_uring_register", "newfstatat")


def parse_ordered(text):
    sample = re.fullmatch(r"ORDERED 100000 ([1-9][0-9]*)\n", text)
    if not sample:
        raise ValueError(f"unverified directory listing: {text[:120]!r}")
    return int(sample[1])


def parse_calls(text):
    rows = {}
    for line in text.splitlines():
        if line.startswith(("% time", "------")):
            continue
        fields = line.split()
        if (len(fields) not in (5, 6) or not fields[3].isdigit()
                or fields[-1] not in (*TRACE, "total") or fields[-1] in rows):
            raise ValueError(f"unexpected strace line: {line!r}")
        rows[fields[-1]] = int(fields[3])
    total = rows.pop("total", None)
    check_calls(total, rows)
    return rows


def check_calls(total, rows):
    if (type(total) is not int or not isinstance(rows, dict) or not rows.keys() <= set(TRACE)
            or any(type(n) is not int or n < 0 for n in rows.values())
            or total != sum(rows.values()) or not rows.get("getdents64")
            or not (rows.get("statx") or (rows.get("io_uring_setup") and rows.get("io_uring_enter")))):
        raise ValueError("missing or inconsistent syscall summary")
    return total / ROWS


def cost(samples):
    if (not isinstance(samples, list) or len(samples) != 5
            or any(type(ns) is not int or ns <= 0 for ns in samples)):
        raise ValueError("invalid warm listing samples")
    return statistics.median(samples) / ROWS / 1000


def measure(target, work):
    fs = subprocess.check_output(["findmnt", "-n", "-o", "FSTYPE", "-T", work], text=True).strip()
    if fs != "ext4":
        raise ValueError(f"§4 listing requires ext4, found {fs}")
    if not shutil.which("strace") or os.statvfs(work).f_favail < ROWS * 2:
        raise ValueError("need strace and spare inodes")
    directory = work / "wide"
    directory.mkdir()
    for i in range(ROWS):
        (directory / f"file{i}").touch(exist_ok=False)
    command = [target / "release/examples/chapter_listing", directory]

    def run(prefix=()):
        output = subprocess.check_output([*prefix, *command], timeout=120, text=True,
                                         env=dict(os.environ, LC_ALL="C"))
        return parse_ordered(output)

    run()  # Warm all names, metadata and the executable before collecting samples.
    samples = [run() for _ in range(5)]
    trace = work / "calls.txt"
    run(["strace", "-qq", "-f", "-c", "-o", trace, "-e", "trace=" + ",".join(TRACE)])
    counts = parse_calls(trace.read_text())
    calls = sum(counts.values())
    median_us = cost(samples)
    return {
        COST: dict(value=median_us, limit=6, unit="мкс", samples_ns=samples,
                   exceeded=median_us > 6),
        CALLS: dict(value=calls / ROWS, limit=2, unit="syscalls", calls=calls, per_syscall=counts,
                    exceeded=calls > 2 * ROWS),
    }
