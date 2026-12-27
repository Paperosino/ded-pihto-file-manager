"""Portable PR diagnostics. These reports cannot stand in for all 59 measurements."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import traceback

import chapter_bench as bench
from chapter_ci import git, check_measurements

PARTS = {
    "ui": {"view", "actions", "grid", "window", "columns", "delegate", "icons",
           "rest", "idle", "jpg", "mp4", "dng", "pdf", "svg", "throughput", "thumb-memory"},
    "services": {"caches", "index", "attributes", "cancel", "undo", "memory", "disk", "battery"},
    "files": {"many-small", "many-tiny", "sort"},
    "progress": {"f5"},
    "million": {"million-view"},
}
DEDICATED = {"reflink", "single-nvme", "million-search", "listing", "many-large"}


def plan(catalog, part):
    routes = [r for group in (*PARTS.values(), DEDICATED) for r in group]
    if (len(routes) != len(set(routes)) or set(routes) != {v["route"] for v in catalog.values()}
            or len(catalog) != 59):
        raise ValueError("unassigned or overlapping chapter workloads")
    return {key: value for key, value in catalog.items() if value["route"] in PARTS[part]}


def measure_progress(work):
    # A hosted overlay has no physical block device visible to lsblk. Keep raw
    # samples and apply the same verifier without inventing a reference disk.
    from copy_perf import CASE, checked_samples, measure_samples
    binary = Path(os.environ["CARGO_TARGET_DIR"]) / "debug/hics-fm-app"
    samples = list(measure_samples(binary, work))
    elapsed = checked_samples(samples)
    return {bench.F5: dict(**bench.metric(elapsed, bench.COPY[bench.F5][0], "мс"),
                           samples=samples, case=CASE)}


def collect(part, output, root, sha):
    if git("rev-parse", "HEAD") != sha or git("status", "--porcelain"):
        raise ValueError("expected clean PR merge revision")
    catalog = bench.catalog(bench.SPEC.read_text())
    scope = plan(catalog, part)
    samples, failed = [], []
    report = dict(sha=sha, profile="hosted-pr", part=part, reference=False,
                  dedicated=[key for key, row in catalog.items() if row["route"] in DEDICATED],
                  expected=list(scope), samples=samples, failures=failed)
    routes = list(dict.fromkeys(v["route"] for v in scope.values()))
    for index, route in enumerate(routes):
        print("RUN", route, flush=True)
        requested = {k: v for k, v in scope.items() if v["route"] == route}
        try:
            if route == "f5":
                rows = list(bench.execute(catalog, requested, root,
                                          runner=lambda _, work: measure_progress(work)))
            else:
                rows = list(bench.execute(catalog, requested, root))
            check_measurements(rows, requested)
            samples.extend(rows)
        except (ValueError, KeyError, OSError, subprocess.SubprocessError, RuntimeError):
            traceback.print_exc()
            failed.append(route)
        report["pending"] = routes[index + 1:]
        output.write_text(json.dumps(report, ensure_ascii=False, indent=2, allow_nan=False) + "\n")
    check_measurements(samples, scope)
    print("PR", part, "measured", len(samples), "exceeded", sum(s["exceeded"] for s in samples))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("part", choices=PARTS)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    collect(args.part, args.output, bench.disk_root(reserve=3 * 2**30), os.environ["GITHUB_SHA"])
