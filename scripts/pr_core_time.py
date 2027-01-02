"""TEST-010. Wall-clock span of parallel PR core jobs in one GitHub attempt.

This reports only the portable core workflow. Cache warmth and independent
workflows are not inferred from these job timestamps.
"""
from datetime import datetime
import json
import os
from pathlib import Path
import sys


JOBS = {"revisions", "workspace", "budgets"}


def measure(payload, run_id, attempt):
    jobs = payload["jobs"]
    if len(jobs) != payload["total_count"]:
        raise ValueError("incomplete GitHub jobs page")
    timings = {}
    for job in jobs:
        name = job["name"]
        if name == "elapsed":
            continue
        if name not in JOBS or name in timings or job["run_id"] != run_id or job.get("run_attempt", attempt) != attempt:
            raise ValueError("unknown, duplicate or stale PR job")
        if job["status"] != "completed" or job["conclusion"] != "success":
            raise ValueError("incomplete PR job: " + name)
        start, end = [datetime.fromisoformat(job[key]) for key in ("started_at", "completed_at")]
        if not start.tzinfo or not end.tzinfo or end <= start:
            raise ValueError("invalid timestamps: " + name)
        timings[name] = start, end
    if timings.keys() != JOBS:
        raise ValueError("need a full attempt with all three PR core jobs")
    first = min(start for start, _ in timings.values())
    code = max(timings[name][1] for name in JOBS - {"budgets"})
    last = max(end for _, end in timings.values())
    return (code - first).total_seconds(), (last - first).total_seconds()


def summary(payload, run_id, attempt):
    code, total = measure(payload, run_id, attempt)
    return (f"### PR core · run {run_id}, attempt {attempt}\n\n"
            f"- Code finished after {code:g} s (limit 1320 s).\n"
            f"- All jobs including CPU benchmarks finished after {total:g} s (limit 1500 s).\n"
            "Only this workflow is timed. Cache warmth is unknown.\n",
            code > 1320 or total > 1500)


if __name__ == "__main__":
    report, exceeded = summary(json.loads(Path(sys.argv[1]).read_text()),
                               int(os.environ["GITHUB_RUN_ID"]), int(os.environ["GITHUB_RUN_ATTEMPT"]))
    print(report)
    with Path(os.environ["GITHUB_STEP_SUMMARY"]).open("a") as out:
        out.write(report)
    if exceeded:
        print("::warning::PR core exceeds the warm-cache time budget. Check cache and scheduling.")
