"""Offline cross-checks for downloaded TEST-010 and TEST-120 evidence."""
import argparse
from io import BytesIO
import re
from pathlib import Path
import sys
import xml.etree.ElementTree as ET

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "scripts"))
import nightly
import pr_core_time
from major_gate import load_report


def require_attempt(run, attempt):
    if any(type(n) is not int or n <= 0 for n in (run, attempt)):
        raise ValueError("expected positive workflow run and attempt")


def pr(payload, run, attempt):
    require_attempt(run, attempt)
    for job in payload["jobs"]:
        for key, expected in (("run_id", run), ("run_attempt", attempt)):
            if type(job.get(key)) is not int or job[key] != expected:
                raise ValueError(f"missing or mismatched {key}")
    return pr_core_time.measure(payload, run, attempt)


def compatibility(reports, run, attempt, revision):
    require_attempt(run, attempt)
    if not isinstance(revision, str) or not re.fullmatch("[0-9a-f]{40}", revision):
        raise ValueError("expected a full nightly revision")
    streams = []
    runners = set()
    for data in reports:
        suite = ET.fromstring(data)
        runner = suite.get("hostname", "").strip()
        if not runner or runner in runners or suite.get("errors", "0") != "0":
            raise ValueError("invalid runner or suite errors")
        if (suite.get("run"), suite.get("attempt"), suite.get("revision")) != (
                str(run), str(attempt), revision):
            raise ValueError("wrong nightly run, attempt or revision")
        runners.add(runner)
        streams.append(BytesIO(data))
    nightly.verify(streams)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--run", type=int, required=True)
    parser.add_argument("--attempt", type=int, required=True)
    modes = parser.add_subparsers(dest="mode", required=True)
    modes.add_parser("pr").add_argument("jobs", type=Path)
    compat = modes.add_parser("nightly")
    compat.add_argument("revision")
    compat.add_argument("reports", type=Path, nargs=4)
    args = parser.parse_args()
    if args.mode == "pr":
        code, total = pr(load_report(args.jobs), args.run, args.attempt)
        print(f"Core code {code:g}s, including budgets {total:g}s. Cache and other workflows unknown.")
        if code > 1320 or total > 1500:
            raise SystemExit("PR core exceeds budget")
    else:
        compatibility((p.read_bytes() for p in args.reports), args.run, args.attempt, args.revision)
        print("Verified 24 receipts from four runners. Artifact provenance requires separate review.")
