"""Refuse promotion of a dependency candidate on a failed suite or budget."""
import json
from pathlib import Path
import re
import subprocess
import sys

import chapter_ci
import perf_gate
import vfs_budgets

LOCK = ["flock", "-w", "900", "/var/tmp/dpfm/qa.lock"]


def chapter_rows(report, sha):
    profile = report["profile"]
    if (not re.fullmatch("[0-9a-f]{40}", sha) or profile["sha"] != sha
            or report["failures"] != [] or report.get("pending") != [] or profile["dirty"] is not False
            or profile["fs"] != "btrfs" or report["listing_fs"] != "ext4"):
        raise ValueError("incomplete or incompatible candidate report")
    rows = report["samples"]
    chapter_ci.check(rows)
    return rows


def verify(report, sha):
    rows = chapter_rows(report, sha)
    failed = [row["name"] for row in rows if row["exceeded"] is not False]
    # Chapter 01 also limits the first interaction and the ratio to cp.
    for row in rows:
        if row["name"] == chapter_ci.bench.START and row["startup"]["response_ms"] > 400:
            failed.append("REQ-PERF-176 interactive")
        if row["name"] == chapter_ci.bench.BATCH and chapter_ci.batch_result(row["batch"])["relative_miss"]:
            failed.append("REQ-PERF-171 1.5× cp")
    if failed:
        raise ValueError(f"{len(failed)} budget violations: " + ", ".join(failed))


def unique(pairs):
    result = dict(pairs)
    if len(result) != len(pairs):
        raise ValueError("duplicate report key")
    return result


def load_report(path):
    if path.is_symlink() or not path.is_file():
        raise ValueError(f"expected regular report: {path.name}")
    return json.loads(path.read_text(), object_pairs_hook=unique)


def verify_t7(report, sha):
    profile = report["environment"]
    if profile["sha"] != sha or profile["dirty"] is not False:
        raise ValueError("wrong T7 revision")
    if set(report["results"]) != perf_gate.NAMES:
        raise ValueError("incomplete T7 report")
    for row in report["results"].values():
        if row != perf_gate.summarize(row["samples_ns"]):
            raise ValueError("invalid T7 samples")


def candidate(sha):
    if (not re.fullmatch("[0-9a-f]{40}", sha)
            or chapter_ci.git("rev-parse", "HEAD") != sha
            or chapter_ci.git("status", "--porcelain")):
        raise ValueError("expected clean checked-out candidate SHA")


def run(output, sha):
    candidate(sha)
    if output.suffix != ".json" or output.exists() or output.is_symlink():
        raise ValueError("expected fresh output")
    for command in (
        ["bash", "scripts/workspace-acceptance.sh"],
        [*LOCK, "cargo", "test", "--workspace", "--locked", "--offline"],
        [*LOCK, "cargo", "test", "--workspace", "--all-features", "--locked", "--offline"],
        [*LOCK, "python3", "-B", "scripts/supply_bench_qa.py"],
    ):
        subprocess.run(command, cwd=chapter_ci.ROOT, check=True)
        candidate(sha)

    # A slow chapter workload should not erase independent T7/archive/VFS evidence.
    rejected = []
    for label, script in (("chapter", "scripts/run-chapter-ci.sh"),
                          ("supplementary", "scripts/major-budgets.sh"),
                          ("vfs", "scripts/major-vfs.sh")):
        try:
            subprocess.run([*LOCK, "bash", script, str(output)], cwd=chapter_ci.ROOT, check=True)
            if label == "chapter":
                verify(load_report(output), sha)
            elif label == "vfs":
                vfs_budgets.verify_candidate(load_report(output.with_name(output.stem + "-vfs.json")), sha)
            else:
                verify_t7(load_report(output.with_name(output.stem + "-t7.json")), sha)
                archive = load_report(output.with_name(output.stem + "-archive.json"))
                if archive["passed"] is not True:
                    raise ValueError("rejected archive report")
        except (OSError, ValueError, KeyError, TypeError, subprocess.CalledProcessError) as error:
            print(f"{label} failed: {error}", file=sys.stderr)
            rejected.append(label)
        candidate(sha)
    if rejected:
        raise ValueError("rejected candidate suites: " + ", ".join(rejected))
    print("PASS candidate", sha, "59 chapter budgets, T7 CPU, 13 archive and 13 VFS budgets within limits")


if __name__ == "__main__":
    run(Path(sys.argv[1]).absolute(), sys.argv[2])
