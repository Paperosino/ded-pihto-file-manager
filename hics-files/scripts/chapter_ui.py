"""Scene timings in an isolated profile, using the product's actual Qt window."""
import json
import os
from pathlib import Path
import select
import subprocess
import time
from view_profile import decline_telemetry

ROOT = Path(__file__).resolve().parents[1]


def build(probe):
    flags = subprocess.check_output(["pkg-config", "--cflags", "--libs", "Qt6Quick", "Qt6Test"], text=True)
    subprocess.run(["c++", "-std=c++20", "-shared", "-fPIC", "-O2", "-Wall", "-Wextra", "-Werror",
                    ROOT / "qa/view-perf/chapter.cpp", "-o", probe, *flags.split()], check=True)


def measure(scenario, binary, work, *, entries=None, probe=None):
    # The window pair has separate homes below one private route directory.
    probe = probe or work / "probe.so"
    if not probe.exists():
        build(probe)
    home = work / "home"
    home.mkdir()
    count = {"columns": 1, "delegate": 500, "rest": 0}.get(scenario, 100)
    if scenario == "window":
        if entries not in (0, 10000):
            raise ValueError("window requires the empty or 10k directory")
        count = entries
    if scenario == "columns":
        (home / "first/second").mkdir(parents=True)
        (home / "first/second/last").touch()
    else:
        for i in range(count):
            (home / f"file-{i}").touch()
    decline_telemetry(work)
    env = dict(HOME=str(home), PATH="/usr/bin:/bin", XDG_RUNTIME_DIR=str(work),
               TMPDIR=str(work), HICS_ITEMS=str(count), LD_PRELOAD=str(probe),
               QT_QPA_PLATFORM="offscreen", QT_QUICK_BACKEND="software")
    for folder in ("DATA", "CACHE", "CONFIG", "STATE"):
        env[f"XDG_{folder}_HOME"] = str(work / folder)
    def launch(mode, *args):
        p = subprocess.run([binary, *args], env=dict(env, HICS_CHAPTER=mode),
                           capture_output=True, timeout=40)
        if p.returncode or b"hics-fm-qml:" in p.stderr:
            raise ValueError(f"{scenario} exit {p.returncode}: {p.stderr[-512:]!r}")
        return json.loads(p.stdout)
    if scenario == "window":
        with subprocess.Popen([binary], env=dict(env, HICS_CHAPTER="resident"),
                              stdout=subprocess.PIPE) as parent:
            try:
                if not select.select([parent.stdout], [], [], 30)[0] or parent.stdout.readline() != b"resident\n":
                    raise RuntimeError("no existing window")
                start = time.monotonic_ns()
                result = launch("ready", "--new-window")
                elapsed = result["ready"] - start
                if not start < result["ready"] <= time.monotonic_ns() or parent.poll() is not None:
                    raise RuntimeError("second window failed")
                return dict(ns=elapsed)
            finally:
                parent.terminate()
                try:
                    parent.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    parent.kill()
                    parent.wait()
    return launch("idle" if scenario == "rest" else scenario)
