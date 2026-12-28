"""Verify one PR job or reconcile all six JSON reports for one merge SHA."""
import argparse
from pathlib import Path
import re

import chapter_ci
import chapter_portable as hosted
import copy_perf
from major_gate import chapter_rows, check_scroll, load_report


def portable_rows(sha, report, part):
    bench = chapter_ci.bench
    catalog = bench.catalog(bench.SPEC.read_text())
    dedicated = [name for name, row in catalog.items() if row["route"] in hosted.DEDICATED]
    scope = hosted.plan(catalog, part)
    if (not re.fullmatch("[0-9a-f]{40}", sha) or report["part"] != part or report["sha"] != sha
            or report["profile"] != "hosted-pr" or report["reference"] is not False
            or report["pending"] != [] or report["failures"] != []
            or report["expected"] != list(scope) or report["dedicated"] != dedicated):
        raise ValueError("incomplete or incompatible portable report")
    samples = report["samples"]
    chapter_ci.check_measurements(samples, scope)
    check_scroll(samples)
    for row in samples:
        if row["name"] == bench.F5 and (row["case"] != copy_perf.CASE
                or copy_perf.checked_samples(row["samples"]) != row["value"]):
            raise ValueError("inconsistent F5 measurements")
    return samples


def totals(label, series):
    print(label, "measured", len(series), "exceeded", sum(r["exceeded"] for r in series))


def coverage(sha, full, parts):
    rows = chapter_rows(full, sha)
    pending = set(hosted.PARTS)
    portable = []
    for report in parts:
        part = report["part"]
        if part not in pending:
            raise ValueError("unexpected or repeated portable part")
        pending.remove(part)
        portable.extend(portable_rows(sha, report, part))
    if pending or len(portable) != 51 or len(rows) != 59:
        raise ValueError("missing portable reports")
    totals("dedicated", rows)
    totals("hosted", portable)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--job", choices=["dedicated", *hosted.PARTS])
    parser.add_argument("merge_sha")
    parser.add_argument("report", type=Path)
    parser.add_argument("portable", type=Path, nargs="*")
    args = parser.parse_args()
    if args.job and args.portable:
        parser.error("single job expects exactly one report")
    data = load_report(args.report)
    if args.job == "dedicated":
        totals(args.job, chapter_rows(data, args.merge_sha))
    elif args.job:
        totals(args.job, portable_rows(args.merge_sha, data, args.job))
    else:
        coverage(args.merge_sha, data, map(load_report, args.portable))
