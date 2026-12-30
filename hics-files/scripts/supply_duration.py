"""Validate an opened/synchronize PR export touching hics-files/** before timing it."""
import argparse
from datetime import datetime
import json
from pathlib import Path
import sys

import pr_duration
from chapter_portable import PARTS
from supply_bench_qa import TARGETS
from supply_scan import unique

SUPPLY = "files-supply"
GATES = {"policy", "scan (audit)", "scan (deny)"}
SINGLE = {"domain-properties": "test-prop", "files-contracts": "public-api",
          "files-milestones": "ownership-and-risks", "qml-source-contracts": "source-contracts",
          "chapter-pr": "chapter", "files-integration": "integration",
          "files-review": "checks", "files-task-gate": "task-gate"}
EVIDENCE = "files-acceptance-evidence"
MATRICES = {
    EVIDENCE: {"evidence", "visual-contracts", "visual-regression",
               "dialog-visual (ru, 1100, 760)", "dialog-visual (ru, 640, 480)",
               "dialog-visual (en, 1100, 760)", "dialog-visual (qps-ploc, 1100, 760)"},
    "files-fuzz": {f"fuzz-parser ({target}, fuzz/{group}/Cargo.toml)"
                   for group, targets in TARGETS.items() for target in targets},
    "chapter-portable": {f"portable ({part})" for part in PARTS},
}
# Include the path-filtered gates triggered by hics-files/**.
FILES_REQUIRED = set(SINGLE) | {EVIDENCE}
CORE_MEASUREMENTS = {"revisions": "Test each submitted core revision",
                     "workspace": "Check and test every submitted workspace revision",
                     "budgets": "Measure ten warm CPU series"}


def check_core(jobs, warm_cache):
    by_name = {job["name"]: job for job in jobs}
    required = pr_duration.pr_core_time.JOBS
    if by_name.keys() != required | {"elapsed"} or any(job["conclusion"] != "success" for job in jobs):
        raise ValueError("incomplete first PR core attempt")
    elapsed = by_name["elapsed"]
    if any(datetime.fromisoformat(by_name[name]["completed_at"]) > datetime.fromisoformat(elapsed["started_at"])
           for name in required):
        raise ValueError("core timing before completion of its dependencies")
    check_sequence(elapsed, "Fetch timestamps for this attempt", "Compare core job spans to the warm-cache limits")
    if warm_cache:
        for name, measurement in CORE_MEASUREMENTS.items():
            check_sequence(by_name[name], "Restore locked Cargo downloads",
                           "Confirm restored core crate downloads", measurement)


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
    return step


def check_sequence(job, *names):
    previous = None
    for name in names:
        step = check_step(job, name)
        if not positive(step["number"]):
            raise ValueError(f"invalid step number: {name}")
        if previous is not None:
            if (step["number"] <= previous["number"] or
                    datetime.fromisoformat(step["started_at"]) < datetime.fromisoformat(previous["completed_at"])):
                raise ValueError(f"out-of-order step: {name}")
        previous = step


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
        if (not positive(bench.get("runner_id")) or bench.get("runner_group_name") != "hics-pr-isolated"
                or not isinstance(bench.get("labels"), list) or "hics-chapter-pr-ephemeral" not in bench["labels"]):
            raise ValueError("missing isolated benchmark runner")
        check_sequence(bench, "Validate workspace and enforce chapter, T7, archive and VFS budgets",
                       "Check reports before upload", "Publish untrusted candidate diagnostics")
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


def measure(directory, sha, repository, number, expected, require_bench=False, require_chapter=False,
            warm_cache=False):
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
        stem = paths[rid]
        jobs = page["jobs"]
        names = {job["name"] for job in jobs}
        if len(names) != len(jobs):
            raise ValueError(f"duplicate job in {stem}")
        if stem in SINGLE:
            optional = stem == "chapter-pr" and not require_chapter
            if names != {SINGLE[stem]} or (not optional and jobs[0]["conclusion"] != "success"):
                raise ValueError(f"missing or skipped gate in {stem}")
        if stem == pr_duration.CORE:
            check_core(jobs, warm_cache)
        if stem in MATRICES and (names != MATRICES[stem] or any(job["conclusion"] != "success" for job in jobs)):
            raise ValueError(f"incomplete matrix in {stem}")
        if stem == "pseudolocale":
            verdicts = {job["name"]: job["conclusion"] for job in jobs}
            if verdicts.pop("status", "skipped") != "skipped" or verdicts != {"pseudo-l10n": "success"}:
                raise ValueError("incomplete PR pseudolocale check")
        if stem == "major-updates":
            check_major(page["jobs"], require_bench)
        if stem == SUPPLY:
            check_supply(page["jobs"])
        if stem == "chapter-portable":
            # pr_duration classifies by the workflow job key, without matrix labels.
            page["jobs"] = [dict(job, name="portable") for job in jobs]
        return page

    return pr_duration.spans(runs, load_jobs, sha, expected | FILES_REQUIRED)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    parser.add_argument("sha")
    parser.add_argument("repository", help="owner/repo")
    parser.add_argument("number", type=int)
    parser.add_argument("--expect", nargs="+", required=True, help="additional workflows or '-'")
    parser.add_argument("--warm-cache", action="store_true", help="operator verified cache restores")
    parser.add_argument("--require-chapter", action="store_true", help="chapter PR runner enabled")
    parser.add_argument("--require-major-bench", action="store_true",
                        help="reject skipped benchmarks for a known dependency update")
    args = parser.parse_args(argv)
    try:
        code, total = measure(args.directory, args.sha, args.repository, args.number,
                              set(args.expect) - {"-"}, args.require_major_bench, args.require_chapter,
                              warm_cache=args.warm_cache)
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
