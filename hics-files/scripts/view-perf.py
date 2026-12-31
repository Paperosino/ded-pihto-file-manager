"""Measure the actual Qt window. Offscreen samples are informational only."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import statistics
import subprocess
import sys
import tempfile
import time
from view_profile import decline_telemetry, motion_environment

ROOT = Path(__file__).resolve().parents[1]


# Keep process creation, pipe setup and Python startup outside the measured
# interval. Install LD_PRELOAD only in the target. Linux execveat pins its inode.
LAUNCH = """
import os, signal, sys, time
for sig in (signal.SIGPIPE, signal.SIGXFSZ):
    signal.signal(sig, signal.SIG_DFL)
fd = int(sys.argv[1])
os.set_inheritable(fd, False)
argv = [sys.argv[2]]
env = dict(os.environ)
env["LD_PRELOAD"] = sys.argv[3]
env["BENCH_START"] = str(time.monotonic_ns())
os.execve(fd, argv, env)
"""


def identity(stat):
    return stat.st_dev, stat.st_ino, stat.st_size, stat.st_mtime_ns, stat.st_ctime_ns


def run(binary, probe, home, count, seconds, target=None, grid=None, dense=False, socket=None,
        opengl=False, expected=None):
    with tempfile.TemporaryDirectory() as tmp:
        decline_telemetry(tmp)
        env = dict(**motion_environment(), HOME=str(home), PATH="/usr/bin:/bin", XDG_RUNTIME_DIR=tmp, TMPDIR=tmp,
                   QT_QPA_PLATFORM="offscreen", QT_QUICK_BACKEND="software",
                   BENCH_ROWS=str(count), BENCH_SECONDS=str(seconds))
        for name in ("DATA", "CACHE", "CONFIG", "STATE"):
            env[f"XDG_{name}_HOME"] = f"{tmp}/{name}"
        env["XDG_CACHE_HOME"] = str(home.parent / "cache")
        if socket:
            env.update(QT_QPA_PLATFORM="wayland", WAYLAND_DISPLAY=str(socket))
        if opengl:
            del env["QT_QUICK_BACKEND"]
            env["QSG_RHI_BACKEND"] = "opengl"
        if grid:
            if dense:
                env["BENCH_DENSE_GRID"] = "1"
            env["BENCH_GRID"] = str(grid)
        if target:
            env["BENCH_TARGET"] = target.as_uri()
        with open(binary, "rb") as app:
            fd = app.fileno()
            if expected is not None and identity(os.fstat(fd)) != expected:
                raise ValueError("benchmark executable changed during the series")
            result = subprocess.run(
                [sys.executable, "-I", "-S", "-B", "-c", LAUNCH, str(fd), binary, probe],
                pass_fds=(fd,), env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                timeout=seconds+120, check=False)
            exited = time.monotonic_ns()
        if result.returncode:
            raise RuntimeError(f"Qt probe rows={count} navigation={bool(target)} grid={grid} "
                               f"exit={result.returncode} stderr={result.stderr[-2048:]!r}")
        if grid:
            errors = [line for line in result.stderr.splitlines() if b"hics-fm-qml:" in line]
            if errors:
                raise ValueError(f"grid QML diagnostics: {errors[:3]!r}")
        row = json.loads(result.stdout)
        row["exit_observed_ns"] = exited
        if (row["rows"] != count or row["rss_kib"] <= 0 or row["final_kib"] <= 0
                or not 0 < row["swap_ms"] <= row["ready_ms"]):
            raise ValueError(row)
        if grid or (count == 100000 and not target):
            if (not row["recycled"] or row["frames"] < 30 or row["p99_ms"] <= 0
                    or row["scroll_ms"] < seconds*1000 or row["high"] - row["low"] < min(count - 1, 1000)):
                raise ValueError(row)
        elif row["tab_ms"] <= 0:
            raise ValueError(row)
        if target and not 0 < row["first_content_ms"] <= row["tab_ms"]:
            raise ValueError("invalid navigation frame ordering")
        return row


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("binary", type=Path)
    parser.add_argument("--message-format", choices=["json"], default="json")
    parser.add_argument("--quick", action="store_true")
    parser.add_argument("--recycling", action="store_true", help="Only run the ten-minute 100k recycling sample")
    parser.add_argument("--warm-wayland", type=Path,
                        help="Measure warm startup and tabs on an isolated absolute Wayland socket")
    parser.add_argument("--opengl", action="store_true", help="Request OpenGL and verify the actual renderer")
    parser.add_argument("--expected-dpr", type=float, choices=(1.0, 1.25, 1.5),
                        help="Verify actual window scale on the prepared Wayland output")
    parser.add_argument("--expected-sha256", help="Require the prepared Wayland build digest")
    parser.add_argument("--strict-warm", action="store_true", help="Fail when warm medians exceed budgets")
    args = parser.parse_args()
    if args.expected_dpr is not None and not args.warm_wayland:
        parser.error("--expected-dpr requires --warm-wayland")
    if args.expected_sha256 is not None and not args.warm_wayland:
        parser.error("--expected-sha256 requires --warm-wayland")
    if args.strict_warm and args.quick:
        parser.error("--strict-warm requires a full series")
    if (args.opengl or args.strict_warm) and not args.warm_wayland:
        parser.error("--opengl and --strict-warm require --warm-wayland")
    if args.warm_wayland and (args.recycling or not args.warm_wayland.is_absolute()
                              or not args.warm_wayland.is_socket()):
        parser.error("warm profile needs an absolute Wayland socket and no --recycling")
    binary = args.binary.resolve(strict=True)
    with tempfile.TemporaryDirectory() as tmp:
        decline_telemetry(tmp)
        work = Path(tmp)
        probe = work / "probe.so"
        flags = subprocess.check_output(["pkg-config", "--cflags", "--libs", "Qt6Quick", "Qt6Test"], text=True)
        subprocess.run(["c++", "-fPIC", "-shared", "-std=c++20", "-O2",
                        ROOT / "qa/view-perf/probe.cpp", "-o", probe, *flags.split()], check=True)
        home = work / "home"
        home.mkdir()
        empty = work / "empty"
        empty.mkdir()
        if args.warm_wayland:
            samples = []
            warmups = []
            with binary.open("rb") as app:
                expected = identity(os.fstat(app.fileno()))
                digest = hashlib.file_digest(app, "sha256").hexdigest()
                if args.expected_sha256 is not None and args.expected_sha256 != digest:
                    raise ValueError("unexpected Wayland build digest")
            from view_perf_oracle import validate_warm

            def sample(count, navigation):
                row = run(binary, probe, empty if navigation else home, count, 0,
                          target=home if navigation else None, socket=args.warm_wayland,
                          opengl=args.opengl, expected=expected)
                if args.expected_dpr is not None and row["window_dpr"] != args.expected_dpr:
                    raise ValueError(f"unexpected window scale: {row['window_dpr']}")
                return row

            for count, navigation in ((0, False), (10000, False), (10000, True)):
                if not navigation:
                    for i in range(count):
                        (home / f"entry-{i:06}").touch()
                first = last = sample(count, navigation)
                while last["exit_observed_ns"] - first["exec_ns"] < 3_000_000_000:
                    last = sample(count, navigation)
                warmups.append(dict(rows=count, navigation=navigation,
                                    start_ns=first["exec_ns"], end_ns=last["exit_observed_ns"]))
                for _ in range(3 if args.quick else 30):
                    samples.append(sample(count, navigation))

            def warm_median(count, field, navigation=False):
                return statistics.median(row[field] for row in samples
                                         if row["rows"] == count and row["navigation"] == navigation)

            values = dict(startup_ms=warm_median(0, "swap_ms"),
                          interactive_ms=warm_median(0, "response_ms"),
                          empty_tab_ms=warm_median(0, "tab_ms"),
                          large_tab_ms=warm_median(10000, "tab_ms"),
                          navigation_first_ms=warm_median(10000, "first_content_ms", True),
                          navigation_full_ms=warm_median(10000, "tab_ms", True))
            limits = dict(startup_ms=400, interactive_ms=400, empty_tab_ms=120, large_tab_ms=120)
            if identity(binary.stat()) != expected:
                raise ValueError("benchmark executable changed during the series")
            report = dict(binary_sha256=digest, warmups=warmups,
                          profile="wayland-opengl" if args.opengl else "wayland-software",
                          reference=False, quick=args.quick, samples=samples, values=values,
                          exceeded=sorted(k for k, v in limits.items() if values[k] > v))
            validate_warm(report)
            print(json.dumps(report))
            if args.strict_warm and report["exceeded"]:
                raise SystemExit(1)
            return
        if args.recycling:
            if args.quick:
                parser.error("--recycling requires the full duration")
            for i in range(100000):
                (home / f"entry-{i:06}").touch()
            row = run(binary, probe, home, 100000, 600)
            if len(row["minute_rss_kib"]) != 10 or min(row["minute_rss_kib"] + [row["warm_kib"]]) <= 0:
                raise ValueError(row)
            print(json.dumps(row), flush=True)
            return
        samples = []
        thousand = []
        previous = 0
        for count in (0, 1000, 10000, 100000):
            for i in range(previous, count):
                (home / f"entry-{i:06}").touch()
            previous = count
            if not args.quick:
                start = time.monotonic()
                while time.monotonic() - start < 3:
                    run(binary, probe, home, count, 3)
            for _ in range(1 if args.quick or count == 100000 else 30):
                series = thousand if count == 1000 else samples
                series.append(run(binary, probe, home, count, 5 if args.quick else 600))
                if count in (1000, 10000):
                    series.append(run(binary, probe, empty, count, 0, target=home))
        large_nav = [run(binary, probe, empty, 100000, 0, target=home)
                     for _ in range(1 if args.quick else 30)]
        def median(count, field):
            return statistics.median(r[field] for r in samples if r["rows"] == count and not r["navigation"])
        scroll = samples[-1]
        values = {"navigation_ms": statistics.median(r["first_content_ms"] for r in samples if r["navigation"]),
                  "startup_ms": median(0,"swap_ms"), "interactive_ms": median(0,"response_ms"),
                  "empty_tab_ms": median(0,"tab_ms"), "large_tab_ms": median(10000,"tab_ms"),
                  "rss_delta_kib": scroll["rss_kib"]-median(0,"rss_kib"),
                  "scroll_p99_ms": scroll["p99_ms"]}
        limits = dict(navigation_ms=100, startup_ms=400, interactive_ms=400, empty_tab_ms=120,
                      large_tab_ms=120, rss_delta_kib=61440, scroll_p99_ms=16.7)
        from view_budgets import chapter_four
        metrics = chapter_four(samples, thousand, large_nav, quick=args.quick)
        print(json.dumps(dict(large_nav=large_nav, thousand=thousand, chapter_four=metrics, profile="offscreen-software", quick=args.quick, samples=samples,
                              values=values, limits=limits, exceeded=[k for k in limits if values[k]>limits[k]])))


if __name__ == "__main__":
    main()
