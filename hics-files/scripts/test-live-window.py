"""Measure the actual ShellBridge route and verify concurrent profile allocation."""
import argparse
import ctypes
import json
import math
import os
from pathlib import Path
import re
import statistics
import subprocess
import tempfile
import time
from view_profile import decline_telemetry, motion_environment


def run(binary, probe, base, count, socket, entries=1, cold=False):
    with tempfile.TemporaryDirectory(dir=base) as tmp:
        work = Path(tmp)
        home = work / "home"
        home.mkdir()
        target = base / f"target-{entries}"
        if not target.exists():
            target.mkdir()
            for i in range(entries):
                (target / f"file-{i}").touch()
        reports = work / "reports"
        reports.mkdir()
        decline_telemetry(work)
        # Only the resident starts with this session. The child has a fresh
        # UUID profile and must reach the same directory through ShellBridge.
        (work / "CONFIG/hics-fm/views.json").write_text(json.dumps({
            "version": 1, "views": {}, "paneSession": {"primary": target.as_uri()},
        }))
        env = dict(**motion_environment(), PATH="/usr/bin:/bin", HOME=str(home), TMPDIR=tmp, XDG_RUNTIME_DIR=tmp,
                   QT_QPA_PLATFORM="offscreen", QT_QUICK_BACKEND="software",
                   FM_WINDOW_LIBRARY=str(probe), LD_PRELOAD=str(probe),
                   FM_WINDOW_TARGET=str(target), FM_WINDOW_OUTPUT=str(reports),
                   FM_ENTRIES=str(entries), FM_WINDOWS=str(count))
        if cold:
            env["FM_COLD_CACHE"] = str(work / "child-cache")
        if socket:
            del env["QT_QUICK_BACKEND"]
            env.update(QT_QPA_PLATFORM="wayland", WAYLAND_DISPLAY=str(socket), QSG_RHI_BACKEND="opengl")
        for key in ("DATA", "CACHE", "CONFIG", "STATE"):
            env[f"XDG_{key}_HOME"] = str(work / key)
        env["XDG_CACHE_HOME"] = str(base / "cache")
        start = time.monotonic_ns()
        with subprocess.Popen([binary], env=env, cwd=home, stdout=subprocess.DEVNULL) as parent:
            try:
                deadline = time.monotonic() + 18
                while len(files := [p for p in reports.iterdir() if p.name.isdigit()]) < count:
                    if parent.poll() is not None or time.monotonic() > deadline:
                        raise RuntimeError(f"window readiness: {len(files)}/{count}, parent={parent.poll()}")
                    time.sleep(.025)
                rows = [json.loads(p.read_bytes()) for p in files]
                if (parent.poll() is not None or len(rows) != count
                        or len({r["profile"] for r in rows}) != count
                        or len({r["pid"] for r in rows}) != count):
                    raise RuntimeError(f"missing resident or shared profile: {rows}")
                for r in rows:
                    if socket and (r["platform"] != "wayland" or not r["opengl"]
                                   or not r["gl_renderer"].strip()):
                        raise RuntimeError("expected an observed Wayland OpenGL window")
                    if (r["detour"] or not r["argv"] or r["pid"] == parent.pid
                            or not re.fullmatch(r"views-[0-9a-f]{32}\.json", r["profile"])
                            or r["location"] not in (str(target), target.as_uri())
                            or not start < r["trigger"] < r["first"] <= r["ready"] <= time.monotonic_ns()):
                        raise RuntimeError(f"invalid window observation {r}")
                (home / ".done").touch()
                if parent.wait(timeout=10):
                    raise RuntimeError("resident did not exit cleanly")
            finally:
                stop_parent(parent)
        samples = [dict(first_ms=(r["first"]-r["trigger"])/1e6,
                        ready_ms=(r["ready"]-r["trigger"])/1e6) for r in rows]
        for sample, row in zip(samples, rows, strict=True):
            if socket:
                sample["gl_renderer"] = row["gl_renderer"]
                sample["output"] = row["output"]
            if cold:
                sample["transitions"] = check_passes(row)
        return samples


def check_passes(row):
    # One initial listing and one full metadata pass for 10k plain local files.
    edges = row["listing_edges"], row["refresh_edges"]
    if any(type(n) is not int for n in edges) or edges != (2, 2):
        raise ValueError(f"unexpected cold listing/refresh transitions: {edges}")
    return dict(listing_edges=edges[0], refresh_edges=edges[1])


def stop_parent(parent):
    try:
        if parent.poll() is None:
            parent.terminate()
            try:
                parent.wait(timeout=5)
            except subprocess.TimeoutExpired:
                parent.kill()
                parent.wait()
    finally:
        reap()


def reap():
    # QProcess::startDetached double-forks. This dedicated test process
    # adopts descendants so failed probes cannot leave zombies in the session.
    failures = []
    deadline = time.monotonic() + 25
    while True:
        try:
            pid, status = os.waitpid(-1, os.WNOHANG)
        except ChildProcessError:
            if failures:
                raise RuntimeError(f"detached failures: {failures}")
            return
        if pid and status:
            failures.append((pid, status))
        if time.monotonic() >= deadline:
            raise RuntimeError("detached window failed to quit")
        if not pid:
            time.sleep(.025)


def summarize(entries, rows, wayland):
    if len(rows) != (30 if wayland else 1):
        raise ValueError("incomplete window series")
    for row in rows:
        if (set(row) != {"first_ms", "ready_ms"}
                or not all(type(v) in (float, int) and math.isfinite(v) for v in row.values())
                or not 0 < row["first_ms"] <= row["ready_ms"]):
            raise ValueError("invalid window sample")
    medians = {k: statistics.median(r[k] for r in rows) for k in ("first_ms", "ready_ms")}
    return dict(entries=entries, samples=rows, medians=medians, reference=False,
                exceeded=medians["ready_ms"] > 120)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("binary", type=Path)
    parser.add_argument("--wayland", type=Path)
    parser.add_argument("--cold", action="store_true",
                        help="Check 10k listing and refresh transitions with a fresh child XDG cache")
    parser.add_argument("--strict", action="store_true")
    parser.add_argument("--entries", type=int, choices=(0, 1, 10000))
    args = parser.parse_args()
    if args.cold:
        if args.entries not in (None, 10000):
            parser.error("--cold requires 10000 entries")
        args.entries = 10000
    if args.wayland and (not args.wayland.is_absolute() or not args.wayland.is_socket()):
        parser.error("expected a private Wayland socket")
    if args.strict and (not args.wayland or args.entries == 1):
        parser.error("--strict requires Wayland and 0 or 10000 entries (default: both)")
    cases = (0, 10000) if args.strict and args.entries is None else (
        args.entries if args.entries is not None else 1,)
    if ctypes.CDLL(None).prctl(36, 1, 0, 0, 0):  # PR_SET_CHILD_SUBREAPER
        raise RuntimeError("cannot adopt detached windows")
    binary = args.binary.resolve(strict=True)
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        probe = root / "probe.so"
        flags = subprocess.check_output(["pkg-config", "--cflags", "--libs", "Qt6Quick", "Qt6Test"], text=True)
        subprocess.run(["c++", "-shared", "-fPIC", "-std=c++20", "-O2", "-Wall", "-Wextra", "-Werror",
                        Path(__file__).resolve().parents[1] / "qa/view-perf/windows.cpp",
                        "-o", probe, *flags.split()], check=True)
        run(binary, probe, root, 2, None)
        print("PASS two ShellBridge launches use distinct profiles", flush=True)
        reports = []
        for entries in cases:
            if args.wayland and not args.cold:
                until = time.monotonic() + 3
                while time.monotonic() < until:
                    run(binary, probe, root, 1, args.wayland, entries)
            rows = [run(binary, probe, root, 1, args.wayland, entries, cold=args.cold)[0]
                    for _ in range(30 if args.wayland else 1)]
            transitions = [row.pop("transitions") for row in rows] if args.cold else []
            renderers = {row.pop("gl_renderer") for row in rows} if args.wayland else set()
            outputs = [row.pop("output") for row in rows] if args.wayland else []
            reports.append(summarize(entries, rows, bool(args.wayland)))
            if args.wayland:
                if len(renderers) != 1:
                    raise ValueError("renderer changed within the window series")
                if not outputs[0] or any(output != outputs[0] for output in outputs):
                    raise ValueError("output changed within the window series")
                reports[-1].update(profile="wayland-opengl", gl_renderer=renderers.pop(), output=outputs[0])
            if args.cold:
                reports[-1].update(cold_child_cache=True, transitions=transitions)
            print(json.dumps(reports[-1]), flush=True)
        if args.strict and any(report["exceeded"] for report in reports):
            raise SystemExit(1)


if __name__ == "__main__":
    main()
