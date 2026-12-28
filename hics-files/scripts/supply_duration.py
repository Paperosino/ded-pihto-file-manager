"""Validate one PR export including both dependency scans before timing it."""
import argparse
from datetime import datetime
import json
from pathlib import Path
import sys

import pr_duration
from chapter_portable import PARTS
from supply_scan import unique

SUPPLY = "files-supply"
GATES = {"policy", "scan (audit)", "scan (deny)"}


def positive(value):
    return type(value) is int and value > 0


def check_step(job, name):
    steps = [s for s in job["steps"] if s["name"] == name]
    if len(steps) != 1 or steps[0]["conclusion"] != "success" or steps[0]["status"] != "completed":
        raise ValueError(f"missing or unsuccessful step: {name}")
    step = steps[0]
    # The API timestamps fast steps to the same second.
    if not (datetime.fromisoformat(job["started_at"]) <= datetime.fromisoformat(step["started_at"])
            <= datetime.fromisoformat(step["completed_at"]) <= datetime.fromisoformat(job["completed_at"])):
        raise ValueError(f"step outside job: {name}")


def check_major(jobs, require_bench):
    by_name = {job["name"]: job for job in jobs}
    if len(jobs) != 3 or set(by_name) != {"changes", "bench", "dependency-admission"}:
        raise ValueError("incomplete dependency admission")
    changes, bench, admission = (by_name[k] for k in ("changes", "bench", "dependency-admission"))
    if (changes["conclusion"] != "success" or admission["conclusion"] != "success"
            or bench["conclusion"] not in {"success", "skipped"}):
        raise ValueError("failed dependency admission")
    if require_bench and bench["conclusion"] != "success":
        raise ValueError("required dependency benchmark skipped")
    check_step(admission, "Reject missing or failed measurements")
    last = datetime.fromisoformat(changes["completed_at"])
    if bench["conclusion"] == "success":
        check_step(bench, "Validate workspace and enforce chapter, T7 and archive budgets")
        if datetime.fromisoformat(bench["started_at"]) < last:
            raise ValueError("benchmark before change detection")
        last = datetime.fromisoformat(bench["completed_at"])
    if datetime.fromisoformat(admission["started_at"]) < last:
        raise ValueError("premature dependency admission")


def check_supply(jobs):
    remaining = GATES.copy()
    for job in jobs:
        name = job["name"]
        if name in {"geiger", "history"} and job["conclusion"] == "skipped":
            continue
        if name not in remaining or job["conclusion"] != "success":
            raise ValueError("unexpected, repeated or unsuccessful dependency gate")
        remaining.remove(name)
        if datetime.fromisoformat(job["completed_at"]) <= datetime.fromisoformat(job["started_at"]):
            raise ValueError("empty dependency gate interval")
        if name.startswith("scan "):
            check_step(job, "Scan the locked graph")
    if remaining:
        raise ValueError(f"missing dependency gates: {sorted(remaining)}")


def measure(directory, sha, repository, number, expected, require_bench=False):
    def read(name):
        return json.loads((directory / name).read_text(encoding="utf-8"), object_pairs_hook=unique)

    runs = read("runs.json")
    paths = {}
    if not positive(number) or not positive(runs["total_count"]):
        raise ValueError("invalid PR number or run count")
    for run in runs["workflow_runs"]:
        rid = run["id"]
        path = run["path"]
        if (not positive(rid) or rid in paths or type(run["run_attempt"]) is not int
                or path != f".github/workflows/{Path(path).stem}.yml"):
            raise ValueError("invalid workflow identity")
        prs = run["pull_requests"]
        if (run["repository"]["full_name"] != repository or len(prs) != 1
                or not positive(prs[0]["number"]) or prs[0]["number"] != number
                or prs[0]["head"]["sha"] != sha):
            raise ValueError("unrelated or ambiguous PR")
        paths[rid] = Path(path).stem

    def load_jobs(rid):
        page = read(f"{rid}.json")
        if not positive(page["total_count"]):
            raise ValueError("invalid job count")
        for job in page["jobs"]:
            if (not positive(job["id"]) or not positive(job["run_id"])
                    or type(job.get("run_attempt", 1)) is not int):
                raise ValueError("invalid job identity")
        if paths[rid] == "major-updates":
            check_major(page["jobs"], require_bench)
        if paths[rid] == SUPPLY:
            check_supply(page["jobs"])
        if paths[rid] == "chapter-portable":
            jobs = page["jobs"]
            expected_names = {f"portable ({part})" for part in PARTS}
            if (len(jobs) != len(expected_names) or {job["name"] for job in jobs} != expected_names
                    or any(job["conclusion"] != "success" for job in jobs)):
                raise ValueError("incomplete portable benchmark matrix")
            # pr_duration classifies by the workflow job key, without matrix labels.
            page["jobs"] = [dict(job, name="portable") for job in jobs]
        return page

    return pr_duration.spans(runs, load_jobs, sha, expected | {SUPPLY})


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    parser.add_argument("sha")
    parser.add_argument("repository", help="owner/repo")
    parser.add_argument("number", type=int)
    parser.add_argument("--expect", nargs="+", required=True, help="additional workflows or '-'")
    parser.add_argument("--warm-cache", action="store_true", help="operator verified cache restores")
    parser.add_argument("--require-major-bench", action="store_true",
                        help="reject skipped benchmarks for a known dependency update")
    args = parser.parse_args(argv)
    try:
        code, total = measure(args.directory, args.sha, args.repository, args.number,
                              set(args.expect) - {"-"}, args.require_major_bench)
    except (OSError, ValueError, TypeError, KeyError, AttributeError, IndexError, OverflowError) as error:
        print(f"Invalid PR sample: {error}", file=sys.stderr)
        return 2
    print(f"{args.repository}#{args.number} {args.sha}: code {code} / 1320 s, total {total} / 1500 s")
    if not args.warm_cache:
        print("Diagnostic only: cache restores unverified.")
        return 2
    return int(code > 1320 or total > 1500)


if __name__ == "__main__":
    sys.exit(main())
