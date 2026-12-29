#!/usr/bin/env python3
"""F-01 GUI timing. Only compare matching, verified 5000-file runs."""
import argparse
import json
from pathlib import Path
import re
from statistics import median
import subprocess
import tempfile

from view_budgets import COPY, F5, SPEC, inventory
from perf_gate import ROOT, environment
from window_samples import unique_object

CASE = "F5/5000x4096/debug/offscreen/software/v1"


def delivery_gap(row):
    times = row["snapshot_ns"]
    if type(times) is not list or len(times) != row["snapshots"] or len(times) < 2:
        raise ValueError("invalid Qt snapshot delivery trace")
    limit = (row["wall_ms"] + 1) * 1_000_000
    previous = None
    largest = 0
    for stamp in times:
        if type(stamp) is not int or not 0 <= stamp < limit:
            raise ValueError("invalid Qt snapshot delivery trace")
        if previous is not None:
            gap = stamp - previous
            if gap < 0:
                raise ValueError("invalid Qt snapshot delivery trace")
            if gap > largest:
                largest = gap
        previous = stamp
    return largest


def parse(log, *, legacy=False):
    def one(pattern):
        found = re.findall("^" + pattern + "$", log, re.M)
        if len(found) != 1:
            raise ValueError(f"missing or ambiguous evidence: {pattern}")
        return found[0]

    one("PASS 5000 × 4096 bytes verified")
    one("MEASURE copy windows=79 items=5000")
    ms, frames = one(r"MEASURE copy 5000 files wall_ms=([1-9][0-9]*) snapshots=([1-9][0-9]*)")
    row = {"wall_ms": int(ms), "snapshots": int(frames)}
    if legacy and "MEASURE snapshot_ns" not in log:
        return row
    trace = one(r"MEASURE snapshot_ns((?: [0-9]+)+)")
    row["snapshot_ns"] = list(map(int, trace.split()))
    delivery_gap(row)
    return row


def checked(report):
    if report["case"] != CASE or len(report["samples"]) != 3:
        raise ValueError("expected three F5 samples")
    env = report["environment"]
    if env["dirty"] is not False or not re.fullmatch("[0-9a-f]{40}", env["sha"]):
        raise ValueError("need a clean Git revision")
    return checked_samples(report["samples"])


def checked_samples(samples):
    if len(samples) != 3:
        raise ValueError("expected three F5 samples")
    for row in samples:
        for key in ("wall_ms", "snapshots"):
            if type(row[key]) is not int or row[key] <= 0:
                raise ValueError(f"invalid {key}")
        delivery_gap(row)
    return median(row["wall_ms"] for row in samples)


def check_runner(old, new):
    for key in ("cpu", "disk", "fs", "kernel", "qt", "rust"):
        if not old["environment"][key] or old["environment"][key] != new["environment"][key]:
            raise ValueError(f"incomparable runner: {key}")


def compare(old, new):
    before, after = checked(old), checked(new)
    check_runner(old, new)
    return after * 10 > before * 11


def table(reports):
    inventory(SPEC.read_text())
    limit = COPY[F5][0]
    lines = [F5, "", f"| Git | F5 samples (ms) | Median (ms) | ≤{limit} ms |",
             "|---|---|---:|---|"]
    for report in reports:
        ms = checked(report)
        values = ", ".join(str(s["wall_ms"]) for s in report["samples"])
        lines.append(f"| {report['environment']['sha'][:12]} | {values} | {ms} | {'PASS' if ms <= limit else 'FAIL'} |")
    lines.extend(["", "Longest interval between Qt snapshots, all phases (ms)"])
    for report in reports:
        gaps = ", ".join(f"{delivery_gap(row)/1e6:.3f}" for row in report["samples"])
        lines.append(f"- {report['environment']['sha'][:12]} {gaps}")
    return "\n".join(lines) + "\n"


def measure_samples(binary, output):
    """Use exactly the same probe and file contents on dedicated and hosted jobs."""
    for i in range(3):
        with tempfile.TemporaryDirectory(prefix="f01-") as root:
            with (output / f"{i}.log").open("w+") as log:
                subprocess.run(["bash", "qa/folder-state/layout.sh", binary.resolve(),
                                Path(root) / "probe", "bench"], cwd=ROOT, check=True,
                               stdout=log, stderr=subprocess.STDOUT, timeout=360)
                log.seek(0)
                yield parse(log.read())


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("binary", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--baseline", type=Path)
    parser.add_argument("--reference", type=Path, help="clean reference checkout (hics-files)")
    args = parser.parse_args()
    if args.reference and args.baseline:
        parser.error("reference collection cannot compare itself")
    if args.baseline:
        baseline = json.loads(args.baseline.read_text(), object_pairs_hook=unique_object)
        checked(baseline)
    runner = environment(tempfile.gettempdir())
    if runner["fs"] in {"tmpfs","ramfs"}:
        parser.error("disk-backed TMPDIR required")
    report = {"case": CASE, "environment": runner, "samples": []}
    if args.baseline:
        check_runner(baseline, report)
    args.output.mkdir(parents=True, exist_ok=False)
    if args.reference:
        env = report["environment"]
        env["sha"] = subprocess.check_output(["git","rev-parse","HEAD"], cwd=args.reference, text=True).strip()
        env["dirty"] = bool(subprocess.check_output(["git","status","--porcelain"], cwd=args.reference))
    report["samples"] = list(measure_samples(args.binary, args.output))
    checked(report)
    (args.output / "f01.json").write_text(json.dumps(report, indent=2) + "\n")
    reports = [report]
    if args.baseline:
        reports.insert(0, baseline)
    (args.output / "f01.md").write_text(table(reports))
    if args.baseline and compare(*reports):
        raise SystemExit("F5 median regression >10%")


if __name__ == "__main__":
    main()
