"""Measure the actual ShellBridge route and verify concurrent profile allocation."""
import argparse
import ctypes
import json
import os
from pathlib import Path
import re
import statistics
import subprocess
import tempfile
import time
from view_profile import decline_telemetry


def run(binary, probe, base, count, socket, entries=1):
    with tempfile.TemporaryDirectory(dir=base) as tmp:
        work = Path(tmp)
        home = base / f"home-{entries}"
        if not home.exists():
            home.mkdir()
            for i in range(entries):
                (home / f"file-{i}").touch()
        (home / ".done").unlink(missing_ok=True)
        reports = work / "reports"
        reports.mkdir()
        decline_telemetry(work)
        env = dict(PATH="/usr/bin:/bin", HOME=str(home), TMPDIR=tmp, XDG_RUNTIME_DIR=tmp,
                   QT_QPA_PLATFORM="offscreen", QT_QUICK_BACKEND="software",
                   FM_WINDOW_LIBRARY=str(probe), LD_PRELOAD=str(probe),
                   FM_WINDOW_OUTPUT=str(reports), FM_ENTRIES=str(entries), FM_WINDOWS=str(count))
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
                    if (not r["argv"] or r["pid"] == parent.pid
                            or not re.fullmatch(r"views-[0-9a-f]{32}\.json", r["profile"])
                            or r["location"] not in (str(home), home.as_uri())
                            or not start < r["trigger"] < r["first"] <= r["ready"] <= time.monotonic_ns()):
                        raise RuntimeError(f"invalid window observation {r}")
                (home / ".done").touch()
                if parent.wait(timeout=10):
                    raise RuntimeError("resident did not exit cleanly")
            finally:
                if parent.poll() is None:
                    parent.terminate()
                    parent.wait(timeout=5)
                reap()
        return [dict(first_ms=(r["first"]-r["trigger"])/1e6,
                     ready_ms=(r["ready"]-r["trigger"])/1e6) for r in rows]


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


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("binary", type=Path)
    parser.add_argument("--wayland", type=Path)
    parser.add_argument("--strict", action="store_true")
    parser.add_argument("--entries", type=int, choices=(0, 1, 10000), default=1)
    args = parser.parse_args()
    if args.wayland and (not args.wayland.is_absolute() or not args.wayland.is_socket()):
        parser.error("expected a private Wayland socket")
    if ctypes.CDLL(None).prctl(36, 1, 0, 0, 0):  # PR_SET_CHILD_SUBREAPER
        raise RuntimeError("cannot adopt detached windows")
    binary = args.binary.resolve(strict=True)
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        probe = root / "probe.so"
        flags = subprocess.check_output(["pkg-config", "--cflags", "--libs", "Qt6Quick"], text=True)
        subprocess.run(["c++", "-shared", "-fPIC", "-std=c++20", "-O2", "-Wall", "-Wextra", "-Werror",
                        Path(__file__).resolve().parents[1] / "qa/view-perf/windows.cpp",
                        "-o", probe, *flags.split()], check=True)
        run(binary, probe, root, 2, None)
        print("PASS two ShellBridge launches use distinct profiles", flush=True)
        if args.wayland:
            until = time.monotonic()+3
            while time.monotonic() < until:
                run(binary, probe, root, 1, args.wayland, args.entries)
        rows = [run(binary, probe, root, 1, args.wayland, args.entries)[0] for _ in range(30 if args.wayland else 1)]
        medians = {k: statistics.median(r[k] for r in rows) for k in ("first_ms","ready_ms")}
        exceeded = medians["ready_ms"] > 120
        print(json.dumps(dict(entries=args.entries, samples=rows, medians=medians, reference=False, exceeded=exceeded)))
        if args.strict and exceeded:
            raise SystemExit(1)


if __name__ == "__main__":
    main()
