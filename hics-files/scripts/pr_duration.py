"""REQ-TEST-010: compare exported GitHub PR jobs across workflows."""
import argparse
from datetime import datetime
import json
from pathlib import Path
import re
import sys

import pr_core_time

CORE = "files-pr-core"
# Workflows without a paths filter for opened/synchronize.
REQUIRED = {CORE, "chapter-portable", "chapter-pr", "domain-properties",
            "files-contracts", "files-milestones", "files-supply", "major-updates", "qml-source-contracts"}
TOTAL_ONLY = {(CORE, "budgets"), (CORE, "elapsed"), ("major-updates", "bench"),
              ("chapter-portable", "portable"), ("chapter-pr", "chapter")}


def spans(runs, load_jobs, sha, expected):
    if not re.fullmatch("[0-9a-f]{40}", sha):
        raise ValueError("need a full PR head SHA")
    if len(runs["workflow_runs"]) != runs["total_count"]:
        raise ValueError("incomplete runs page")
    seen, ids = set(), set()
    starts, ends, code = [], [], []
    for run in runs["workflow_runs"]:
        name = Path(run["path"]).stem
        rid = run["id"]
        if (name in seen or run["head_sha"] != sha or run["event"] != "pull_request"
                or type(rid) is not int or rid <= 0 or run["run_attempt"] != 1
                or run["status"] != "completed" or run["conclusion"] != "success"):
            raise ValueError(f"duplicate, stale or unsuccessful run: {name}")
        seen.add(name)
        page = load_jobs(rid)
        if not page["jobs"] or len(page["jobs"]) != page["total_count"]:
            raise ValueError(f"incomplete jobs page: {name}")
        if name == CORE:
            pr_core_time.measure(page, rid, 1)
        for job in page["jobs"]:
            if (job["id"] in ids or job["run_id"] != rid or job["head_sha"] != sha
                    or job.get("run_attempt", 1) != 1 or job["status"] != "completed"):
                raise ValueError(f"duplicate, stale or unfinished job: {name}")
            ids.add(job["id"])
            if job["conclusion"] == "skipped":
                continue
            if job["conclusion"] != "success":
                raise ValueError(f"unsuccessful job: {name}")
            start = datetime.fromisoformat(job["started_at"])
            end = datetime.fromisoformat(job["completed_at"])
            if not start.tzinfo or not end.tzinfo or end <= start:
                raise ValueError(f"invalid timestamps: {name}")
            starts.append(start)
            ends.append(end)
            if (name, job["name"]) not in TOTAL_ONLY:
                code.append(end)
    missing = (REQUIRED | set(expected)) - seen
    if missing:
        raise ValueError(f"missing workflows: {sorted(missing)}")
    first = min(starts)
    return (max(code) - first).total_seconds(), (max(ends) - first).total_seconds()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    parser.add_argument("sha")
    parser.add_argument("--expect", nargs="+", required=True,
                        help="additional triggered workflow stems, or '-' for none")
    parser.add_argument("--warm-cache", action="store_true",
                        help="operator independently verified cache restores")
    args = parser.parse_args()

    def read(filename):
        return json.loads((args.directory / filename).read_text(encoding="utf-8"))

    try:
        code, total = spans(read("runs.json"), lambda rid: read(f"{rid}.json"),
                            args.sha, set(args.expect) - {"-"})
    except (OSError, ValueError, KeyError, TypeError, AttributeError, OverflowError) as error:
        print(f"Invalid PR sample: {error}", file=sys.stderr)
        return 2
    print(f"{args.sha}: code {code} / 1320 s, total {total} / 1500 s")
    if not args.warm_cache:
        print("Diagnostic only: cache restores unverified.")
        return 2
    return int(code > 1320 or total > 1500)


if __name__ == "__main__":
    sys.exit(main())
