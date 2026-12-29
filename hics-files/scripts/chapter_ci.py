"""One real diagnostic per §4 budget, with separate storage for ext4 listing."""
import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import subprocess
import traceback

import chapter_bench as bench
import copy_perf
import listing_cost
from chapter_routes import RULES, audit
from perf_gate import SORT_KEYS, environment
from view_budgets import CPU, batch_result, sort_result

ROOT = bench.ROOT
WORKFLOW = ROOT.parent / ".github/workflows/chapter-budgets.yml"
REPORT = ROOT / "docs/implementation/audits/chapter-four.json"


def git(*args):
    return subprocess.check_output(["git", *args], cwd=ROOT, text=True).strip()


def check(rows, *, archived=False):
    catalog = bench.catalog(bench.SPEC.read_text())
    if len(catalog) != 59:
        raise ValueError("expected 59 chapter budgets")
    check_measurements(rows, catalog, archived=archived)


def check_evidence(name, row):
    value = row["value"]
    if name == bench.START:
        from view_perf_oracle import check_response, positive
        startup = row.get("startup")
        if not isinstance(startup, dict):
            raise ValueError("missing startup trace")
        check_response(startup)
        if not positive(startup.get("swap_ms")) or not value == startup["swap_ms"] <= startup["ready_ms"]:
            raise ValueError("inconsistent first frame")
    elif name == bench.TAB:
        from view_perf_oracle import positive
        tabs = row.get("tab_ms")
        if (not isinstance(tabs, dict) or tabs.keys() != {"0", "1000", "10000"}
                or not all(map(positive, tabs.values())) or value != max(tabs.values())):
            raise ValueError("inconsistent tab measurements")
    elif name == bench.SORT:
        series = row.get("series")
        if not isinstance(series, dict) or series.keys() != SORT_KEYS:
            raise ValueError("expected three sorting series")
        if sort_result(series)["worst_ms"] != value:
            raise ValueError("inconsistent sorting median")
    elif name == bench.F5:
        if row.get("case") != copy_perf.CASE or copy_perf.checked_samples(row.get("samples", [])) != value:
            raise ValueError("inconsistent F5 measurements")
    elif name == bench.BATCH:
        batch = row.get("batch")
        if not isinstance(batch, dict) or batch_result(batch)["vfs_ns"] / 1e6 != value:
            raise ValueError("inconsistent batch measurements")
    elif name in (bench.NVME, bench.LARGE, bench.TINY):
        vfs, cp = row.get("vfs_ns"), row.get("cp_ns")
        if (type(vfs) is not int or type(cp) is not int or min(vfs, cp) <= 0
                or value != (100 * cp / vfs if name == bench.NVME else vfs / cp)):
            raise ValueError("inconsistent copy ratio")
    elif name == listing_cost.COST and listing_cost.cost(row.get("samples_ns")) != value:
        raise ValueError("inconsistent listing cost")
    elif name == listing_cost.CALLS and listing_cost.check_calls(row.get("calls"), row.get("per_syscall")) != value:
        raise ValueError("inconsistent listing syscall count")


def check_measurements(rows, catalog, *, archived=False):
    if not catalog or len(rows) != len(catalog) or {r["name"] for r in rows} != catalog.keys():
        raise ValueError("need exactly one result per requested §4 budget")
    limits = dict(bench.BUDGETS, **CPU, **bench.COPY)
    limits.update({k: v[:2] for k, v in bench.ACTIONS.items()})
    limits.update({
        bench.MILLION: (8, "с"), bench.RSS: (900, "МиБ"), bench.GRID: (16.7, "мс"),
        bench.SCAN: (8, "с"), bench.SEARCH: (80, "мс"), bench.SIZE: (200, "МиБ"),
        bench.LARGE: (1.5, "× cp"), bench.TINY: (2, "× cp"), bench.NVME: (85, "% от cp"),
        bench.SCROLL: (16.7, "мс"), listing_cost.COST: (6, "мкс"),
        listing_cost.CALLS: (2, "syscalls"),
    })
    audit("\n".join("MEASURE " + json.dumps(r) for r in rows if r["name"] in RULES),
          required=RULES.keys() & catalog.keys(), archived=archived)
    readings = {r["name"]: r for r in rows}
    for name, row in readings.items():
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
        if not archived:
            check_evidence(name, row)
        if name == bench.SCROLL:
            if type(row.get("missed")) is not int or row["missed"] < 0:
                raise ValueError("invalid missed frame count")
            exceeded |= row["missed"] > 2
        if row["exceeded"] is not exceeded:
            raise ValueError(f"invalid threshold verdict: {name}")
    if (not archived and bench.TAB in readings and bench.START in readings
            and readings[bench.TAB]["tab_ms"]["0"] != readings[bench.START]["startup"]["tab_ms"]):
        raise ValueError("empty tab differs from startup response")


def listing_storage(profile):
    listing = Path(os.environ["HICS_CHAPTER_EXT4"]).resolve(strict=True)
    listing_fs = subprocess.check_output(
        ["findmnt", "-no", "FSTYPE", "-T", listing], text=True).strip()
    if not listing.is_dir() or listing_fs != "ext4" or profile["fs"] != "btrfs":
        raise ValueError("chapter collection requires Btrfs and ext4 listing storage")
    return listing_fs


def save_report(report, output):
    output.write_text(json.dumps(report, indent=2, ensure_ascii=False, allow_nan=False) + "\n")


def collect_routes(catalog, scope, report, root, output, *, runners=None):
    routes = list(dict.fromkeys(row["route"] for row in scope.values()))
    final_checks = report.get("pending", [])
    for index, route in enumerate(routes):
        print("RUN", route, flush=True)
        requested = {name: row for name, row in scope.items() if row["route"] == route}
        try:
            options = {"runner": runners[route]} if runners and route in runners else {}
            batch = list(bench.execute(catalog, requested, root, **options))
            check_measurements(batch, requested)
            json.dumps(batch, allow_nan=False)
            report["samples"].extend(batch)
        except (ValueError, KeyError, TypeError, IndexError, ArithmeticError, OSError,
                subprocess.SubprocessError, RuntimeError):
            traceback.print_exc()
            report["failures"].append(route)
        report["pending"] = routes[index + 1:] + final_checks
        save_report(report, output)


def collect(output):
    root = bench.disk_root()
    profile = environment(root)
    listing_fs = listing_storage(profile)
    if profile["dirty"]:
        raise ValueError("clean checkout required for F5 measurements")
    rows = bench.catalog(bench.SPEC.read_text())
    samples = []
    failures = []
    report = dict(profile=profile, listing_fs=listing_fs, samples=samples, failures=failures,
                  pending=["environment"])
    collect_routes(rows, rows, report, root, output)
    if environment(root) != profile or listing_storage(profile) != listing_fs:
        failures.append("environment")
    if not failures:
        check(samples)
    report["pending"] = []
    save_report(report, output)
    if failures:
        raise ValueError(f"failed routes or changed environment: {failures}")


def verify():
    raw = REPORT.read_bytes()
    report = json.loads(raw)
    profile = report["profile"]
    if report["failures"] or profile["dirty"] is not False or profile["fs"] != "btrfs" or report["listing_fs"] != "ext4":
        raise ValueError("incomplete or incompatible chapter run")
    # Only the original checked-in report predates raw series. Never infer
    # compatibility from a revision or a schema flag supplied by a PR.
    archived = hashlib.sha256(raw).hexdigest() == "a0ee2a45c372b2dc77903f89ec4d9449c7b53d564edcd2bbf901aa72a46fa345"
    if not archived and report.get("pending") != []:
        raise ValueError("unfinished chapter run")
    check(report["samples"], archived=archived)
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
