"""Recompute the dedicated many-small verdict from the uploaded F-01 samples."""
import json
from pathlib import Path
import sys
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


if __name__ == "__main__":
    vfs, cp, absolute, relative = validate(json.loads(Path(sys.argv[1]).read_text()), sys.argv[2])
    print(f"### {BATCH} · {sys.argv[2]}")
    print(f"Median VFS {vfs:.7f} ms, cp {cp:.7f} ms. Above 120 ms {absolute}. Above 1.5× cp {relative}.")
    if sys.argv[2] == "bench" and (absolute or relative):
        raise SystemExit("F-01 warm copy budget exceeded")
