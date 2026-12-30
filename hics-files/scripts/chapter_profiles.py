"""Replay each §4 route with user-space perf, then publish verified attachments."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile

import chapter_bench as bench
import chapter_ci
from chapter_flames import SHORT_OPS, load_report, plan, verify


MODE = "route replay, cpu-clock:u 99 Hz (undo/cancel/memory period 50000 ns, undo x5, cancel/memory x3), DWARF 8192, user callchains, unweighted samples"


def record(names, work):
    catalog = bench.catalog(bench.SPEC.read_text())
    routes = {catalog[name]["route"] for name in names}
    if len(routes) != 1:
        raise ValueError("one workload per profile required")
    route = routes.pop()
    if route not in SHORT_OPS:
        return capture(names, work, catalog, short=False)
    # Short operations can complete within one sampling tick. Aggregate a fixed number
    # of independent, validated replays, never selecting the fastest run.
    rows = []
    for _ in range(5 if route == "undo" else 3):
        with tempfile.TemporaryDirectory(dir=work) as tmp:
            folded = capture(names, Path(tmp), catalog, short=True)
            rows.extend(line for line in folded.read_bytes().splitlines(keepends=True)
                        if line.startswith((b"chapter_ops;", b"tokio-rt-worker;")))
    if not any(row.startswith(b"chapter_ops;") for row in rows) or not any(
            b"hics_fm_" in row or b"chapter_ops::" in row for row in rows):
        raise ValueError("missing sampled chapter_ops workload")
    folded = work / "folded"
    folded.write_bytes(b"".join(rows))
    return folded


def capture(names, work, catalog, *, short):
    data = work / "perf.data"
    command = [sys.executable, "-B", str(Path(__file__).with_name("chapter_bench.py"))]
    for name in names:
        command.extend(["--run", name])
    # At 99 Hz these commands may terminate before the first user sample.
    sampling = ["-c", "50000"] if short else ["-F", "99"]
    output = subprocess.check_output(
        ["perf", "record", "-e", "cpu-clock:u", *sampling, "--call-graph",
         "dwarf,8192", "--user-callchains", "--no-buildid-cache", "-o", data, "--", *command],
        timeout=3600)
    # A successful perf process alone does not establish which workloads ran.
    # Profiling can perturb timing, so validate evidence, not the original times.
    chapter_ci.check_measurements([json.loads(line) for line in output.splitlines()],
                                  {name: catalog[name] for name in names})
    trace = work / "trace"
    with trace.open("xb") as out:
        # stackcollapse-perf.pl otherwise sums cpu-clock periods in ns
        # while flamegraph.pl labels the resulting values as samples.
        subprocess.run(["perf", "script", "--fields=-period", "-i", data], stdout=out, check=True, timeout=600)
    folded = work / "folded"
    with folded.open("xb") as out:
        subprocess.run(["stackcollapse-perf.pl", trace], stdout=out, check=True, timeout=300)
    if not folded.stat().st_size:
        raise ValueError("empty CPU profile")
    return folded


def render(folded, entry, folder):
    with (folder / entry["file"]).open("xb") as out:
        subprocess.run(["flamegraph.pl", "--title", entry["title"], folded],
                       stdout=out, check=True, timeout=120)


def collect(report, destination, root):
    entries = plan(report)["graphs"]
    if chapter_ci.environment(root) != report["profile"]:
        raise ValueError("benchmark checkout or machine changed")
    if chapter_ci.listing_storage(report["profile"]) != report["listing_fs"]:
        raise ValueError("listing storage changed")
    if destination.exists() or destination.is_symlink():
        raise ValueError("use a new profile directory")
    routes = {}
    for entry in entries:
        routes.setdefault(entry["route"], []).append(entry)
    # Sibling staging keeps partial sets out of the workflow artifact glob.
    with tempfile.TemporaryDirectory(dir=destination.parent) as stage:
        folder = Path(stage) / "graphs"
        folder.mkdir()
        sources = {}
        for route, group in routes.items():
            print("PROFILE", route, flush=True)
            with tempfile.TemporaryDirectory(dir=root) as work:
                names = [entry["name"] for entry in group]
                folded = record(names, Path(work))
                with folded.open("rb") as stream:
                    digest = hashlib.file_digest(stream, "sha256").hexdigest()
                sources[route] = dict(names=names, folded_sha256=digest)
                for entry in group:
                    render(folded, entry, folder)
        manifest = verify(report, folder)
        if chapter_ci.environment(root) != report["profile"]:
            raise ValueError("environment changed during replay")
        manifest.update(routes=sources, mode=MODE)
        (folder / "manifest.json").write_text(json.dumps(manifest, indent=2, ensure_ascii=False)+"\n")
        folder.rename(destination)
    print(f"PASS {len(entries)} graphs from {len(routes)} route replays")


def check_bundle(report, folder):
    if folder.is_symlink() or not folder.is_dir():
        raise ValueError("expected regular profile directory")
    saved = load_report(folder / "manifest.json")
    verified = verify(report, folder)
    files = {entry["file"] for entry in verified["graphs"]} | {"manifest.json"}
    if saved.get("mode") != MODE or {p.name for p in folder.iterdir()} != files:
        raise ValueError("unexpected profiling mode or bundle contents")
    if any(saved.get(key) != value for key, value in verified.items()):
        raise ValueError("manifest does not match report and rendered profiles")
    expected = {}
    for entry in verified["graphs"]:
        expected.setdefault(entry["route"], []).append(entry["name"])
    if set(expected) != set(saved["routes"]):
        raise ValueError("incomplete replay coverage")
    for route, names in expected.items():
        source = saved["routes"][route]
        if source["names"] != names or not re.fullmatch("[0-9a-f]{64}", source["folded_sha256"]):
            raise ValueError("invalid replay mapping")
    return verified["report_sha256"]


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("report", type=Path)
    parser.add_argument("destination", type=Path)
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    if args.check:
        report = load_report(args.report)
        digest = check_bundle(report, args.destination)
        if report["profile"]["sha"] != chapter_ci.git("rev-parse", "HEAD") or chapter_ci.git(
                "diff", "--name-only", "HEAD", "--", ".", ":(exclude)docs/implementation",
                "../.github/workflows/chapter-budgets.yml"):
            parser.error("profiles from a different revision")
        print("PASS 59 chapter profiles", digest)
        raise SystemExit(0)
    for tool in ("perf", "stackcollapse-perf.pl", "flamegraph.pl"):
        if not shutil.which(tool):
            parser.error(f"missing profiling dependency: {tool}")
    collect(load_report(args.report), args.destination, chapter_ci.bench.disk_root())
