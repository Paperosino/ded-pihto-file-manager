"""One real diagnostic per §4 budget, with separate storage for ext4 listing."""
import argparse
import json
import math
from pathlib import Path
import subprocess
import traceback

import chapter_bench as bench
from chapter_routes import RULES, audit
from perf_gate import environment
from view_budgets import CPU

ROOT = bench.ROOT
WORKFLOW = ROOT.parent / ".github/workflows/chapter-budgets.yml"
REPORT = ROOT / "docs/implementation/audits/chapter-four.json"


def git(*args):
    return subprocess.check_output(["git", *args], cwd=ROOT, text=True).strip()


def check(rows):
    catalog = bench.catalog(bench.SPEC.read_text())
    if len(catalog) != 59:
        raise ValueError("expected 59 chapter budgets")
    check_measurements(rows, catalog)


def check_measurements(rows, catalog):
    if not catalog or len(rows) != len(catalog) or {r["name"] for r in rows} != catalog.keys():
        raise ValueError("need exactly one result per requested §4 budget")
    limits = dict(bench.BUDGETS, **CPU, **bench.COPY)
    limits.update({k: v[:2] for k, v in bench.ACTIONS.items()})
    limits.update({
        bench.MILLION: (8, "с"), bench.RSS: (900, "МиБ"), bench.GRID: (16.7, "мс"),
        bench.SCAN: (8, "с"), bench.SEARCH: (80, "мс"), bench.SIZE: (200, "МиБ"),
        bench.LARGE: (1.5, "× cp"), bench.TINY: (2, "× cp"), bench.NVME: (85, "% от cp"),
        bench.SCROLL: (16.7, "мс"), bench.listing_cost.COST: (6, "мкс"),
        bench.listing_cost.CALLS: (2, "syscalls"),
    })
    audit("\n".join("MEASURE " + json.dumps(r) for r in rows if r["name"] in RULES),
          required=RULES.keys() & catalog.keys())
    for row in rows:
        name = row["name"]
        if any(row[key] != value for key, value in catalog[name].items()):
            raise ValueError(f"wrong binding: {name}")
        if name in RULES:
            continue
        value = row["value"]
        if name == bench.BATTERY:
            if value != "paused" or row["exceeded"] is not False:
                raise ValueError("indexing did not pause")
            continue
        limit, unit = limits[name]
        if (type(value) not in (int, float) or not math.isfinite(value) or value <= 0
                or (row["limit"], row["unit"]) != (limit, unit)):
            raise ValueError(f"invalid reading: {name}")
        exceeded = value < limit if name == bench.NVME else value > limit
        if name == bench.SCROLL:
            exceeded |= row["missed"] > 2
        if row["exceeded"] is not exceeded:
            raise ValueError(f"invalid threshold verdict: {name}")


def collect(output):
    root = bench.disk_root()
    profile = environment(root)
    if profile["dirty"]:
        raise ValueError("clean checkout required for F5 measurements")
    rows = bench.catalog(bench.SPEC.read_text())
    samples = []
    failures = []
    for route in dict.fromkeys(r["route"] for r in rows.values()):
        print("RUN", route, flush=True)
        names = [name for name, row in rows.items() if row["route"] == route]
        try:
            samples.extend(bench.execute(rows, names, root))
        except (ValueError, KeyError, OSError, subprocess.SubprocessError, RuntimeError):
            traceback.print_exc()
            failures.append(route)
        report = dict(profile=profile, listing_fs="ext4", samples=samples, failures=failures)
        output.write_text(json.dumps(report, indent=2, ensure_ascii=False, allow_nan=False) + "\n")
    if failures or environment(root) != profile:
        raise ValueError(f"failed routes or changed environment: {failures}")
    check(samples)


def verify():
    report = json.loads(REPORT.read_text())
    profile = report["profile"]
    if report["failures"] or profile["dirty"] is not False or profile["fs"] != "btrfs" or report["listing_fs"] != "ext4":
        raise ValueError("incomplete or incompatible chapter run")
    check(report["samples"])
    # The acceptance commit may add documentation, never change measured code.
    revision = profile["sha"]
    if len(revision) != 40 or any(c not in "0123456789abcdef" for c in revision):
        raise ValueError("invalid measured revision")
    if git("diff", "--name-only", revision, "--", ".", ":(exclude)docs/implementation",
           "../.github/workflows/chapter-budgets.yml"):
        raise ValueError("measured inputs changed")
    workflow = WORKFLOW.read_text()
    for part in ("  push:", "branches: [main]", "bash scripts/run-chapter-ci.sh",
                 "actions/upload-artifact@", "hics-performance"):
        if part not in workflow:
            raise ValueError(f"missing CI step: {part}")
    print("PASS 59 measured chapter budgets")
    print("Measured", revision, "exceeded", sum(r["exceeded"] for r in report["samples"]))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--collect", type=Path)
    mode.add_argument("--verify", action="store_true")
    args = parser.parse_args()
    if args.verify:
        verify()
    else:
        collect(args.collect)
