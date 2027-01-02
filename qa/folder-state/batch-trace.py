"""Correlate the F5 batch report, verified bytes and actual kernel transfers.

A traced run is deliberately not a latency sample. The app is non-dumpable,
so check numeric descriptor arguments and per-thread order, not path strings.
"""
import argparse
from collections import Counter
import os
from pathlib import Path
import re
import subprocess
import tempfile

COUNT = 5000
SIZE = 4096
WINDOW = 64
ROOT = Path(__file__).resolve().parents[2]


def transfers(lines):
    """Match one clone or a full range transfer before each staged publication."""
    stats = Counter()
    pending = 0
    method = None
    destination = None
    for line in lines:
        if line.startswith("ioctl(") and "FICLONE" in line:
            if pending:
                raise AssertionError("clone before publication")
            if re.search(r"\)\s+= 0$", line):
                fd = re.match(r"ioctl\((\d+), (?:BTRFS_IOC_CLONE or )?FICLONE,", line)
                if not fd:
                    raise AssertionError(f"unrecognized clone destination: {line}")
                destination = fd[1]
                pending, method = SIZE, "clone"
            elif not re.search(r"\)\s+= -1 (EOPNOTSUPP|ENOTTY|EINVAL|EXDEV) ", line):
                raise AssertionError(f"unrecognized clone outcome: {line}")
        elif line.startswith("copy_file_range("):
            match = re.search(r", (\d+), 0\)\s+= (\d+)$", line)
            if not match:
                raise AssertionError(f"range copy failed: {line}")
            requested, actual = map(int, match.groups())
            if not 0 < actual <= requested <= SIZE - pending:
                raise AssertionError("invalid or duplicate range copy")
            fd = re.match(r"copy_file_range\(\d+, [^,]+, (\d+),", line)
            if not fd or (pending and destination != fd[1]):
                raise AssertionError(f"range destination changed: {line}")
            destination = fd[1]
            pending += actual
            method = "range"
        elif line.startswith("linkat(") and re.search(r"\)\s+= 0$", line):
            # Ignore unrelated runtime links outside an active transfer.
            if not pending and line.startswith("linkat(AT_FDCWD, "):
                continue
            # A non-dumpable process may expose only the pointer for "".
            direct = re.fullmatch(
                r'linkat\((\d+), (?:""|0x[0-9a-f]+), \d+, .*?, AT_EMPTY_PATH\)\s+= 0', line.rstrip())
            if direct:
                if direct[1] != destination:
                    raise AssertionError("publication did not use the transferred descriptor")
            elif not re.fullmatch(r"linkat\(\d+, .*?, \d+, .*?, AT_SYMLINK_FOLLOW\)\s+= 0", line.rstrip()):
                raise AssertionError(f"unexpected publication: {line}")
            if pending != SIZE:
                raise AssertionError(f"publication with {pending} transferred bytes")
            stats[method] += 1
            pending, method = 0, None
    if pending:
        raise AssertionError("transfer without publication")
    return stats


def check_parser():
    publish = 'linkat(3, "a", 4, "b", AT_SYMLINK_FOLLOW) = 0'
    clone = "ioctl(4, FICLONE, 3) = 0"
    copy = "copy_file_range(3, NULL, 4, NULL, 4096, 0) = "
    short = copy + "2048"
    rest = copy.replace("4096", "2048") + "2048"
    complete = copy + "4096"
    if transfers([clone, publish, short, rest, publish]) != Counter(clone=1, range=1):
        raise AssertionError("incorrect split transfer accounting")
    direct = 'linkat(4, "", 7, "b", AT_EMPTY_PATH) = 0'
    opaque = direct.replace('""', "0x1234")
    if transfers([clone.replace("FICLONE", "BTRFS_IOC_CLONE or FICLONE"), direct, short, rest, opaque]) != Counter(clone=1, range=1):
        raise AssertionError("descriptor publication accounting")
    unrelated = "linkat(AT_FDCWD, 0x123, AT_FDCWD, 0x456, AT_SYMLINK_FOLLOW) = 0"
    if transfers([unrelated]):
        raise AssertionError("counted unrelated runtime link")
    for bad in ([clone, unrelated], [clone, direct.replace("(4,", "(5,")], [clone, direct.replace('""', '"a"')],
                [short, rest.replace("4, NULL", "7, NULL"), direct], [clone, direct, publish],
                [publish], [clone], [clone, clone, publish], [short, publish],
                [complete, complete, publish], [copy + "-1 EIO (error)"],
                [copy + "0"], [clone, publish, publish]):
        try:
            transfers(bad)
        except AssertionError:
            continue
        raise AssertionError(f"accepted malformed trace: {bad}")


def trace(binary, parent):
    device = subprocess.check_output(
        ["findmnt", "-n", "-o", "FSTYPE", "-T", parent], text=True).strip()
    if device not in {"btrfs", "ext4"}:
        raise SystemExit(f"expected disk-backed btrfs or ext4, got {device}")
    with tempfile.TemporaryDirectory(prefix="f5-syscalls-", dir=parent) as scratch:
        path = Path(scratch)
        subprocess.run(["bash", "qa/folder-state/layout.sh", binary, path / "recovery",
                        "recover-normal"], check=True, timeout=160)
        # -ff prevents interleaved unfinished/resumed records. Only the fixture
        # and its descendants are traced. Keep the existing layout deadline.
        result = subprocess.run(
            ["strace", "-ff", "-qq", "-e", "trace=copy_file_range,ioctl,linkat",
             "-o", path / "calls", "bash", "qa/folder-state/layout.sh",
             binary, path / "fixture", "profile-normal"], cwd=ROOT, text=True,
            env=dict(os.environ, TMPDIR=scratch), capture_output=True, timeout=420)
        if result.returncode:
            raise RuntimeError(f"F5 probe exited {result.returncode}: {result.stderr[-2000:]}")
        windows = (COUNT + WINDOW - 1) // WINDOW
        if result.stderr.splitlines().count(f"MEASURE copy windows={windows} items={COUNT}") != 1:
            raise AssertionError("missing batch report or per-file fallback")
        if result.stdout.splitlines().count(f"PASS {COUNT} × {SIZE} bytes verified") != 1:
            raise AssertionError("fixture did not verify both directories and journal")
        stats = Counter()
        for log in path.glob("calls.[0-9]*"):
            with log.open(errors="replace") as stream:
                stats.update(transfers(stream))
        if stats.total() != COUNT:
            raise AssertionError(f"wrong number of verified kernel transfers: {stats}")
        print(f"PASS F5 {device} windows={windows} files={COUNT} "
              f"FICLONE={stats['clone']} copy_file_range={stats['range']}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--parent", type=Path, default=Path(os.environ.get("TMPDIR", "/var/tmp")))
    args = parser.parse_args()
    check_parser()
    trace(args.binary.resolve(strict=True), args.parent.resolve(strict=True))
