"""Profile one validated copy workload separately from the §4 timing run."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT / "scripts"))
import chapter_ci
import chapter_flames
import copy_perf
from view_budgets import batch_result

PROGRAMS = {"many-small": "release/hics-fm-testkit", "f5": "debug/hics-fm-app"}


def candidate(expected, scratch):
    if chapter_ci.environment(scratch) != expected:
        raise ValueError("profile requires the clean report revision and environment")


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def capture(route, binary, work, sha):
    # Never execute commands taken from the report. Record just the benchmark
    # and its descendants. Do not retain perf.data or raw process metadata.
    command = ([binary, "verify", "many-small"] if route == "many-small" else
               [sys.executable, "-B", ROOT / "scripts/copy_perf.py", binary, work / "f5"])
    result = work / "run.json"
    with result.open("xb") as log:
        subprocess.run(["perf", "record", "-e", "cpu-clock:u", "-F", "199",
                        "--call-graph", "dwarf,8192", "-o", work / "perf.data", "--", *command],
                       cwd=ROOT, env=dict(os.environ, HICS_F01_SEED="87", TMPDIR=str(work)),
                       stdout=log, check=True, timeout=1500)
    if route == "many-small":
        batch_result(chapter_flames.load_report(result))
    else:
        result = work / "f5/f01.json"
        report = chapter_flames.load_report(result)
        copy_perf.checked(report)
        if report["environment"]["sha"] != sha:
            raise ValueError("F5 revision mismatch")
    return digest(result)


def render(work, entry):
    with (work / "stacks").open("xb") as stacks:
        subprocess.run(["perf", "script", "-i", work / "perf.data"], stdout=stacks,
                       check=True, timeout=300)
    with (work / "stacks").open("rb") as stacks, (work / "folded").open("xb") as folded:
        subprocess.run(["stackcollapse-perf.pl"], stdin=stacks, stdout=folded,
                       check=True, timeout=300)
    # Omit cp, rsync, data generation, setup and unrelated GUI activity.
    selected = work / "copy.folded"
    with (work / "folded").open("rb") as lines, selected.open("xb") as out:
        for line in lines:
            if b"hics_fm_backend_local::copy::" in line:
                out.write(line)
    if not selected.stat().st_size:
        raise ValueError("no resolved local copy frames")
    svg = work / "profile.svg"
    with svg.open("xb") as output:
        subprocess.run(["flamegraph.pl", "--title", entry["title"], selected],
                       stdout=output, check=True, timeout=120)
    return svg, chapter_flames.inspect(svg, entry["title"])


def profile(report, route, target, output, scratch):
    plan = chapter_flames.plan(report)
    entry, = (row for row in plan["graphs"] if row["route"] == route)
    candidate(report["profile"], scratch)
    binary = target.resolve(strict=True) / PROGRAMS[route]
    if not binary.is_file() or binary.is_symlink():
        raise ValueError("expected a regular benchmark executable")
    before = digest(binary)
    if (output / entry["file"]).exists():
        raise FileExistsError(entry["file"])
    with tempfile.TemporaryDirectory(dir=scratch, prefix="copy-profile-") as directory:
        work = Path(directory)
        result = capture(route, binary, work, plan["sha"])
        svg, checksum = render(work, entry)
        candidate(report["profile"], scratch)
        if digest(binary) != before:
            raise ValueError("binary changed during profiling")
        # A partial copy must never appear under the report's final name.
        os.link(svg, output / entry["file"])
    return dict(entry, sha=plan["sha"], report_sha256=plan["report_sha256"],
                binary_sha256=before, run_sha256=result, sha256=checksum)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("report", type=Path)
    parser.add_argument("route", choices=PROGRAMS)
    parser.add_argument("target", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    if not os.geteuid():
        parser.error("unprivileged runner required")
    scratch = chapter_ci.bench.disk_root()
    if args.output.is_symlink() or not args.output.resolve(strict=True).is_relative_to(scratch):
        parser.error("use an output directory under disk TMPDIR")
    for tool in ("perf", "stackcollapse-perf.pl", "flamegraph.pl"):
        if not shutil.which(tool):
            parser.error(f"missing profiling tool: {tool}")
    print(json.dumps(profile(chapter_flames.load_report(args.report), args.route,
                             args.target, args.output, scratch), ensure_ascii=False))
