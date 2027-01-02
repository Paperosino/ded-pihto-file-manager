"""Cross-check downloaded nightly XML against Actions run-attempt and jobs exports."""

import json
from pathlib import Path
import sys

from nightly import unique, verify


def positive(value):
    return type(value) is int and value > 0


def successful(record):
    return record.get("status") == "completed" and record.get("conclusion") == "success"


def check(repository, revision, run, page, reports):
    if (run["repository"]["full_name"] != repository or run["head_sha"] != revision
            or run["path"] != ".github/workflows/files-nightly.yml" or run["event"] != "schedule"
            or not positive(run["id"]) or not positive(run["run_attempt"]) or not successful(run)):
        raise ValueError("expected successful scheduled nightly for this repository and commit")
    jobs = page["jobs"]
    if page["total_count"] != 5 or len(jobs) != 5:
        raise ValueError("expected four matrix jobs and verify")
    ids, runners, scheduled = set(), set(), {}
    for job in jobs:
        if (not positive(job["id"]) or job["id"] in ids or not successful(job)
                or not positive(job["run_id"]) or job["run_id"] != run["id"]
                or not positive(job["run_attempt"]) or job["run_attempt"] != run["run_attempt"]
                or job["head_sha"] != revision):
            raise ValueError("duplicate, failed or mismatched nightly job")
        ids.add(job["id"])
        if job["name"] == "verify":
            required = ["Require all 24 systems from this workflow attempt"]
        else:
            labels = set(job["labels"])
            agents = [i for i in range(1, 5) if f"agent-{i}" in labels]
            if (not {"linux", "self-hosted", "files-nightly"} <= labels or len(agents) != 1
                    or job["name"] != f"compatibility ({agents[0]})"
                    or not positive(job["runner_id"]) or job["runner_id"] in runners):
                raise ValueError("invalid agent labels or repeated runner ID")
            runners.add(job["runner_id"])
            scheduled[agents[0]] = (str(run["id"]), str(run["run_attempt"]), revision, job["runner_name"])
            required = ["Check distribution and run six systems", "Publish per-system results"]
        for name in required:
            if [successful(step) for step in job["steps"] if step["name"] == name] != [True]:
                raise ValueError(f"missing or unsuccessful step {name}")
    if len(scheduled) != 4 or len(runners) != 4:
        raise ValueError("expected four different agents and one verify job")
    verify(reports, scheduled=scheduled)


if __name__ == "__main__":
    repository, revision, run_path, jobs_path, *reports = sys.argv[1:]
    run, jobs = (json.loads(Path(path).read_text(), object_pairs_hook=unique)
                 for path in (run_path, jobs_path))
    check(repository, revision, run, jobs, reports)
    print("PASS scheduled nightly", run["id"], run["run_attempt"], revision)
