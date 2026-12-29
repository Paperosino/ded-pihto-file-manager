#!/usr/bin/env python3
"""Collect the warm T7 CPU suite or verify its JSON against a trusted runner baseline."""
import argparse
import datetime as dt
import json
import math
import os
from pathlib import Path
import platform
import statistics
import subprocess
import sys
import tomllib

ROOT = Path(__file__).resolve().parents[1]
SORT_KEYS = {"sort/Name", "sort/Size", "sort/Modified"}
PROGRAMS = {
    "mime_names": {"mime/10000"},
    "uri_clone": {"uri/clone_1m"},
    "view_budget": {*SORT_KEYS, "preview/1000"},
    "batch_preview_bench": {"batch/pattern", "batch/regex", "batch/uppercase", "batch/transliteration"},
}
NAMES = set.union(*PROGRAMS.values())
RUNS = 20


def exceptions(config, today):
    limits = {}
    if set(config) - {"entry"} or not isinstance(config.get("entry", []), list):
        raise ValueError("expected [[entry]]")
    for row in config.get("entry", []):
        if set(row) != {"bench", "owner", "reason", "expires", "max_regression_pct"}:
            raise ValueError("each exception needs bench, owner, reason, expires, max_regression_pct")
        if not isinstance(row["owner"], str) or not row["owner"].strip():
            raise ValueError("missing rollback owner")
        name, reason, limit = row["bench"], row["reason"], row["max_regression_pct"]
        if not isinstance(reason, str) or not reason.strip() or name not in NAMES or name in limits:
            raise ValueError(f"{name}: duplicate, unknown or missing reason")
        if type(limit) is not int or limit <= 15:
            raise ValueError(f"{name}: invalid percentage")
        if dt.date.fromisoformat(str(row["expires"])) < today:
            raise ValueError(f"{name}: expired exception")
        limits[name] = limit
    return limits


def output(*args):
    value = subprocess.check_output(args, cwd=ROOT, text=True, timeout=30).strip()
    if not value:
        raise ValueError(f"no output from {args[0]}")
    return value


def environment(directory="."):
    device, fs = output("findmnt", "-no", "SOURCE,FSTYPE", "-T", directory).rsplit(None, 1)
    device = device.split("[")[0]
    models = output("lsblk", "-srno", "MODEL", device)
    cpu = next((line.split(":", 1)[1].strip() for line in Path("/proc/cpuinfo").read_text().splitlines()
                if line.startswith("model name") and ":" in line), platform.machine())
    return dict(sha=output("git", "rev-parse", "HEAD"), kernel=platform.release(), fs=fs,
                disk=models, rust=output("rustc", "-V"), qt=output("qmake6", "-query", "QT_VERSION"),
                cpu=cpu, dirty=bool(subprocess.check_output(
                    ["git", "status", "--porcelain"], cwd=ROOT)))


def summarize(values):
    if len(values) != RUNS or any(type(n) is not int or n <= 0 for n in values):
        raise ValueError("expected 20 positive integer nanosecond samples")
    return dict(runs=RUNS, median_ns=statistics.median(values),
                p95_ns=sorted(values)[math.ceil(.95 * RUNS)-1], samples_ns=values)


def collect(directory, *, pr=False):
    meta = (dict(sha=output("git", "rev-parse", "HEAD"), rust=output("rustc", "-V"),
                 profile="hosted-pr") if pr else environment())
    return dict(environment=meta, results=collect_series(directory, PROGRAMS, failure_meta=None if pr else meta))


def collect_sort(directory):
    return collect_series(directory, {"view_budget": SORT_KEYS}, "--chapter-sort")


def collect_series(directory, programs, *args, failure_meta=None):
    series = {name: [] for name in sorted(set.union(*programs.values()))}
    for run in range(RUNS + 1):
        for program, names in programs.items():
            try:
                lines = output(str(directory / program), *args).splitlines()
            except subprocess.CalledProcessError as error:
                # A failed hard budget must still leave its measured samples in CI.
                if failure_meta is None:
                    raise
                print(json.dumps(dict(environment=failure_meta, failed=program, run=run,
                                      completed=series, partial_stdout=error.stdout)), flush=True)
                raise
            rows = [json.loads(line) for line in lines]
            if len(rows) != len(names) or {row["bench"] for row in rows} != names:
                raise ValueError(f"{program}: missing or duplicate benchmark")
            if run:
                for row in rows:
                    series[row["bench"]].append(row["ns"])
    return {k: summarize(v) for k, v in series.items()}


def compare(current, baseline, limits):
    for report in (current, baseline):
        if set(report["results"]) != NAMES:
            raise ValueError("incomplete benchmark report")
        for field in ("sha", "kernel", "fs", "disk", "rust", "qt", "cpu"):
            if not report["environment"][field]:
                raise ValueError(f"missing environment.{field}")
        for row in report["results"].values():
            if row != summarize(row["samples_ns"]):
                raise ValueError("inconsistent benchmark statistics")
    for key in ("cpu", "disk", "fs"):
        if current["environment"][key] != baseline["environment"][key]:
            raise ValueError(f"incomparable runner: {key}")
    failures = []
    for name, row in current["results"].items():
        old = baseline["results"][name]["median_ns"]
        if row["median_ns"] * 100 > old * (100 + limits.get(name, 15)):
            failures.append(name)
    if failures:
        raise ValueError(f"median regression: {', '.join(failures)}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--allowlist", type=Path, default=ROOT / "perf-allowlist.toml")
    parser.add_argument("--baseline", type=Path)
    modes = parser.add_mutually_exclusive_group(required=True)
    modes.add_argument("--validate", action="store_true")
    modes.add_argument("--record", action="store_true")
    modes.add_argument("--check", action="store_true")
    args = parser.parse_args()
    limits = exceptions(tomllib.loads(args.allowlist.read_text()), dt.datetime.now(dt.timezone.utc).date())
    if args.validate:
        return
    if args.check and not args.baseline:
        parser.error("--check requires --baseline")
    target = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target")).resolve()
    subprocess.run(["cargo", "build", "--release", "--locked", "--offline", "-p", "hics-fm-core","-p","hics-fm-backend-local",
                    "--examples"], cwd=ROOT, check=True, stdout=sys.stderr)
    report = collect(target / "release/examples")
    print(json.dumps(report, sort_keys=True), flush=True)
    if args.check:
        baseline = json.loads(args.baseline.read_text())
        if os.environ.get("CI") and (baseline["environment"].get("dirty", True)
                                     or report["environment"]["dirty"]):
            raise ValueError("CI requires clean benchmark revisions")
        compare(report, baseline, limits)


if __name__ == "__main__":
    try:
        main()
    except (ValueError, KeyError, TypeError, OSError, subprocess.SubprocessError) as error:
        sys.exit(f"performance gate: {error}")
