"""One warm REQ-PERF-177 report for the resident-window and same-folder tab routes."""
import argparse
import hashlib
import json
import math
from pathlib import Path
import statistics
import subprocess
import sys
import tempfile

from perf_gate import ROOT, environment
from view_perf_oracle import check_response, positive, validate_warm


def stats(values):
    if len(values) != 30 or not all(positive(value) for value in values):
        raise ValueError("expected 30 positive timing samples")
    return dict(runs=len(values), median_ms=statistics.median(values),
                p95_ms=sorted(values)[math.ceil(.95 * len(values)) - 1])


def compare(windows, tabs):
    validate_warm(tabs)
    if (tabs["quick"] or tabs["profile"] != "wayland-opengl"
            or any(row["platform"] != "wayland" for row in tabs["samples"])):
        raise ValueError("expected a full Wayland OpenGL series")
    renderer = tabs["samples"][0]["gl_renderer"]
    output = tabs["samples"][0]["output"]
    if not output or any(row["output"] != output for row in tabs["samples"]):
        raise ValueError("output changed within the tab series")
    # Fractional Wayland scaling can differ between a surface and its screen.
    if not positive(output.get("window_dpr")) or any(
            row["window_dpr"] != output["window_dpr"] for row in tabs["samples"]):
        raise ValueError("window DPR differs from the output report")
    # Both fields originate from qVersion() in the same process.
    if any(row["qt_version"] != output.get("qt") for row in tabs["samples"]):
        raise ValueError("Qt runtime differs from the output report")
    results = {}
    for size, window in zip((0, 10000), windows, strict=True):
        if (type(window["entries"]) is not int or window["entries"] != size
                or window["reference"] is not False or "cold_child_cache" in window
                or window["output"] != output or window["profile"] != tabs["profile"] or window["gl_renderer"] != renderer):
            raise ValueError("mismatched window fixture, cache or renderer")
        rows = window["samples"]
        first = stats([row["first_ms"] for row in rows])
        ready = stats([row["ready_ms"] for row in rows])
        if (any(row["first_ms"] > row["ready_ms"] for row in rows)
                or window["medians"] != dict(first_ms=first["median_ms"], ready_ms=ready["median_ms"])
                or window["exceeded"] is not (ready["median_ms"] > 120)):
            raise ValueError("inconsistent window report")
        same = [row for row in tabs["samples"] if row["rows"] == size and not row["navigation"]]
        for row in same:
            check_response(row)
            # validate_warm checks the raw Ctrl+T stamps only for the empty group.
            if size:
                issued, response = row.get("input_ns"), row.get("response_ns")
                if (type(issued) is not int or type(response) is not int
                        or not row["first_swap_ns"] <= issued < response < row["quit_requested_ns"]
                        or (issued - row["exec_ns"]) / 1e6 != row["input_ms"]
                        or (response - row["exec_ns"]) / 1e6 != row["response_ms"]):
                    raise ValueError("invalid large tab input timeline")
        results[f"window_{size}"] = ready
        results[f"tab_{size}"] = stats([row["tab_ms"] for row in same])
    return dict(results=results, limit_ms=120, gl_renderer=renderer, output=output,
                exceeded=sorted(key for key, value in results.items() if value["median_ms"] > 120))


def fingerprint(binary, directory):
    meta = environment(directory)
    if meta["dirty"]:
        raise ValueError("run the integrated revision from a clean worktree")
    with binary.open("rb") as stream:
        meta["binary_sha256"] = hashlib.file_digest(stream, "sha256").hexdigest()
    return meta


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--wayland", required=True, type=Path)
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    if not args.wayland.is_absolute() or not args.wayland.is_socket():
        parser.error("expected a private Wayland socket")
    directory = Path(tempfile.gettempdir()).resolve()
    meta = fingerprint(binary, directory)
    if meta["fs"] in ("tmpfs", "ramfs"):
        parser.error("use a disk-backed TMPDIR")
    scripts = ROOT / "scripts"
    # Keep both raw reports when a median is over budget. Other failures stop the run.
    output = subprocess.run([sys.executable, "-B", scripts / "test-live-window.py", binary,
                             "--wayland", args.wayland, "--strict"], cwd=ROOT, text=True,
                            stdout=subprocess.PIPE, timeout=3600, check=False)
    marker, *lines = output.stdout.splitlines()
    if output.returncode not in (0, 1) or marker != "PASS two ShellBridge launches use distinct profiles":
        raise ValueError("resident window probe failed")
    windows = [json.loads(line) for line in lines]
    if len(windows) != 2 or output.returncode != int(any(w["exceeded"] for w in windows)):
        raise ValueError("missing window series or inconsistent exit status")
    tabs = json.loads(subprocess.check_output(
        [sys.executable, "-B", scripts / "view-perf.py", binary, "--warm-wayland",
         args.wayland, "--opengl"], cwd=ROOT, text=True, timeout=3600))
    if tabs["binary_sha256"] != meta["binary_sha256"] or fingerprint(binary, directory) != meta:
        raise ValueError("revision, binary or runner changed during measurement")
    summary = compare(windows, tabs)
    print(json.dumps(dict(requirement="REQ-PERF-177", reference=False, environment=meta,
                          windows=windows, tabs=tabs, **summary)), flush=True)
    if summary["exceeded"]:
        raise SystemExit(1)


if __name__ == "__main__":
    main()
