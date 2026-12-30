"""Recompute the dedicated many-small verdict from the uploaded F-01 samples."""
import json
from pathlib import Path
import sys
import os
import re
import subprocess
from view_budgets import SPEC, BATCH, COPY, inventory


def validate(report, mode):
    inventory(SPEC.read_text())
    if (mode not in ("bench", "cold") or report["mode"] != mode
            or report["unstable"] is not (mode == "cold")
            or report["name"] != "many-small" or report["seed"] != 3841
            or report["files"] != 5000 or report["bytes"] != 20480000):
        raise ValueError("unexpected dedicated fixture")
    totals = {}
    for tool in ("vfs", "cp", "rsync"):
        row = report[tool]
        times = row["samples_ns"]
        if (row["runs"] != 30 or len(times) != 30 or times != sorted(times)
                or any(type(t) is not int or t <= 0 for t in times)):
            raise ValueError(f"{tool}: expected 30 sorted timings")
        totals[tool] = times[14] + times[15]
        if row["median_ns"] != totals[tool] // 2 or row["p95_ns"] != times[28]:
            raise ValueError(f"{tool}: inconsistent median or p95")
    batches = report["vfs_batches"]
    if (len(batches) != 30 or any(
            row["windows"] != 79 or row["items"] != 5000 or row["fallback"] != 0
            or any(type(row[k]) is not int for k in ("ns", "windows", "items", "fallback"))
            for row in batches)
            or sorted(row["ns"] for row in batches) != report["vfs"]["samples_ns"]):
        raise ValueError("missing batch evidence or per-file fallback")
    # Keep both central samples. A half-nanosecond miss must survive rounding.
    vfs, cp = totals["vfs"], totals["cp"]
    return vfs/2e6, cp/2e6, vfs > 2_000_000*COPY[BATCH][0], 2*vfs > 3*cp


def storage(directory, expected):
    fs, source = subprocess.check_output(
        ["findmnt", "-n", "-o", "FSTYPE,SOURCE", "-T", directory], text=True
    ).strip().split()
    device = source.partition("[")[0]
    if fs != expected or not re.fullmatch(r"/dev/nvme[0-9]+n[0-9]+(?:p[0-9]+)?", device):
        raise ValueError(f"{expected}: native NVMe required")
    return device


def collect(directory, mode):
    roots = {"ext4": os.environ["HICS_CHAPTER_EXT4"], "btrfs": os.environ["TMPDIR"]}
    devices = {fs: storage(root, fs) for fs, root in roots.items()}
    binary = Path(os.environ["CARGO_TARGET_DIR"]) / "release/hics-fm-testkit"
    failed = []
    for fs, root in roots.items():
        try:
            raw = subprocess.check_output([binary, mode, "many-small"],
                                          env=dict(os.environ, TMPDIR=root))
            if storage(root, fs) != devices[fs]:
                raise ValueError("storage changed during measurement")
            with (directory / (fs + ".json")).open("x") as stream:
                json.dump(dict(device=devices[fs], report=json.loads(raw)), stream)
        except (ValueError, OSError, subprocess.CalledProcessError) as error:
            print(f"{fs}: {error}", file=sys.stderr)
            failed.append(fs)
    if failed:
        raise SystemExit("missing copy series: " + ", ".join(failed))


def pair(directory, mode, sha):
    if not re.fullmatch("[0-9a-f]{40}", sha):
        raise ValueError("invalid candidate SHA")
    results = {}
    for fs in ("ext4", "btrfs"):
        data = json.loads((directory / (fs + ".json")).read_text())
        report = data["report"]
        meta = report["environment"]
        if (not re.fullmatch(r"/dev/nvme[0-9]+n[0-9]+(?:p[0-9]+)?", data["device"])
                or meta["fs"] != fs or meta["dirty"] is not False or meta["sha"] != sha):
            raise ValueError(f"{fs}: mismatched storage or revision")
        results[fs] = validate(report, mode)
    return results


if __name__ == "__main__":
    if sys.argv[1] == "--collect":
        collect(Path(sys.argv[2]), sys.argv[3])
        sys.exit(0)
    if sys.argv[1] == "--pair":
        mode = sys.argv[3]
        results = pair(Path(sys.argv[2]), mode, sys.argv[4])
    else:
        mode = sys.argv[2]
        results = {"single": validate(json.loads(Path(sys.argv[1]).read_text()), mode)}
    failed = False
    for fs, (vfs, cp, absolute, relative) in results.items():
        print(f"### {BATCH} · {mode} · {fs}")
        print(f"Median VFS {vfs:.7f} ms, cp {cp:.7f} ms. Above 120 ms {absolute}. Above 1.5× cp {relative}.")
        failed |= absolute or relative
    if mode == "bench" and failed:
        raise SystemExit("F-01 warm copy budget exceeded")
