"""Run one QA level. Build time is separate from the T0 execution budget."""
import argparse
import collections
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[1]
CARGO = ["cargo", "test", "--locked", "--offline"]
TOTAL = collections.Counter()


def run(args, **kwargs):
    print("+", *args, flush=True)
    return subprocess.run(args, check=True, text=True, **kwargs)


def outer_test_summaries(output: str):
    """Count outer libtest summaries, not watchdog subprocesses inside a test.

    Successful test output is visible with --show-output. Child harness blocks can
    therefore appear inside the parent block; only its final summary counts.
    """
    depth = 0
    summaries = 0
    for line in output.splitlines():
        if re.search(r"\brunning \d+ tests?\s*$", line):
            depth += 1
        match = re.match(
            r"test result: \w+\. (\d+) passed; (\d+) failed; (\d+) ignored", line
        )
        if match:
            if depth == 0:
                raise ValueError("test summary without a harness start")
            depth -= 1
            if depth == 0:
                summaries += 1
                yield line, tuple(map(int, match.groups()))
    if depth or not summaries:
        raise ValueError("missing or unfinished test harness results")


def parse_test_results(output: str) -> tuple[int, int, int]:
    passed = failed = ignored = 0
    for _, (ok, failures, skips) in outer_test_summaries(output):
        passed += ok
        failed += failures
        ignored += skips
    return passed, failed, ignored


def summarize(log):
    passed, failed, ignored = parse_test_results(log)
    # --show-output groups captured diagnostics by test. A test may emit multiple reasons.
    skipped = set()
    current = None
    harness = 0
    for line in log.splitlines():
        if line.startswith("running "):
            harness += 1
            current = None
        if line.startswith("---- ") and line.endswith(" stdout ----"):
            current = line
        if line.startswith("SKIPPED ") and not line.startswith("SKIPPED a_skip_is_counted:"):
            if not current:
                raise ValueError("unattributed skip: " + line)
            print(current, line)
            skipped.add((harness, current))
        if line.startswith("test ") and "... ignored" in line:
            print(line)
    return passed - len(skipped), ignored + len(skipped), failed


def libtest(args, **kwargs):
    proc = subprocess.run(args, text=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE, **kwargs)
    if proc.returncode:
        print(proc.stdout[-3000:], proc.stderr[-3000:])
    passed, skipped, failed = summarize(proc.stdout)
    if not passed + failed + skipped:
        raise ValueError("empty test selection")
    TOTAL.update(passed=passed, skipped=skipped, failed=failed)
    if proc.returncode and not failed:
        proc.check_returncode()


def select_cpus(allowed, siblings):
    """Use one thread per core before any SMT siblings, respecting the job cpuset."""
    keys = {}
    primary, extra = [], []
    for cpu in sorted(allowed):
        try:
            key = siblings(cpu).strip() or None
        except OSError:
            key = None
        keys[cpu] = key
        if key and key not in (keys[n] for n in primary):
            primary.append(cpu)
        else:
            extra.append(cpu)
    selected = (primary + extra)[:8]
    physical = len({keys[c] for c in selected if keys[c]})
    return selected, physical


def core(scratch):
    if os.geteuid() == 0:
        raise RuntimeError("T0 requires an unprivileged account")
    build = run(CARGO + ["-p", "hics-fm-core", "--lib", "--no-run", "--message-format=json"],
                stdout=subprocess.PIPE)
    binary, = [m["executable"] for m in map(json.loads, build.stdout.splitlines()) if
               m.get("executable") and m.get("profile", {}).get("test") and m["target"]["name"] == "hics_fm_core"]
    cpus, physical = select_cpus(os.sched_getaffinity(0), lambda cpu:
        Path(f"/sys/devices/system/cpu/cpu{cpu}/topology/thread_siblings_list").read_text())
    # No host HOME, session bus, sockets, X11 or Wayland directories. Only scratch is writable.
    args = ["taskset", "-c", ",".join(map(str, cpus)), "bwrap", "--unshare-net", "--unshare-pid",
            "--die-with-parent", "--clearenv", "--ro-bind", "/usr", "/usr", "--symlink", "usr/lib", "/lib",
            "--symlink", "usr/lib", "/lib64", "--ro-bind", "/dev/null", "/dev/null",
            "--ro-bind", "/dev/urandom", "/dev/urandom", "--ro-bind", binary, "/core",
            "--bind", str(scratch), "/scratch", "--setenv", "TMPDIR", "/scratch",
            "--setenv", "HOME", "/scratch", "--chdir", "/scratch", "--remount-ro", "/",
            "/core", "--show-output", "--test-threads", str(len(cpus)),
            "--skip", "a_real_full_disk_yields_no_space"]
    start = time.monotonic()
    libtest(args)
    seconds = time.monotonic() - start
    print(f"T0 execution {seconds:.3f}s, {len(cpus)} logical CPUs, {physical} verified cores, full disk fixture belongs to T4")
    if seconds > 20:
        raise RuntimeError("T0 exceeded 20 s")


def scenario(args, **kwargs):
    try:
        run(args, **kwargs)
    except subprocess.CalledProcessError as error:
        if error.returncode == 77:
            print("SKIPPED", *args)
            TOTAL["skipped"] += 1
        else:
            TOTAL["failed"] += 1
    else:
        TOTAL["passed"] += 1


def smoke(n, scratch, app, verify=lambda: None, inherited=()):
    flags = ("SORT", "HEADER", "REFRESH", "ROW_FOCUS", "MODALFOCUS", "FILE_TYPES") if n == 5 else (
        "INPUT", "TYPEAHEAD", "PENDING_OPEN", "GALLERY", "TRASH", "RESTORE", "ACTIVE_PANE")
    env = {k: v for k, v in os.environ.items() if not k.startswith("HICS_FM_SMOKE_")}
    for flag in flags:
        verify()
        scenario([sys.executable, "-B", "scripts/gui-smoke.py", "--binary", str(app),
                  "--output", str(scratch / (flag + ".png"))], pass_fds=inherited,
                 env={**env, "HICS_FM_SMOKE_" + flag: "1"})


def level(n, scratch):
    if n == 0:
        core(scratch)
    elif n == 1:
        libtest(CARGO + ["--workspace", "--exclude", "hics-fm-core", "--lib", "--", "--show-output"])
    elif n == 2:
        libtest(CARGO + ["-p", "hics-fm-backend-local", "--test", "listing", "--test", "metadata",
                         "--test", "recursive_watch", "--", "--show-output"])
        scenario(["bash", "scripts/test-gvfs.sh"])
    elif n == 3:
        libtest(CARGO + ["--workspace", "--tests", "--", "--show-output"])
    elif n == 4:
        for script in ("test-mounted-network.sh", "test-mtp-batch.sh"):
            scenario(["bash", "scripts/" + script])
        scenario(["bash", "scripts/test-thumbnail-full.sh"])
    elif n in (5, 6):
        run(["cargo", "build", "--locked", "--offline", "-p", "hics-fm-app"])
        app = Path(os.environ.get("CARGO_TARGET_DIR", "target")) / "debug/hics-fm-app"
        smoke(n, scratch, app)
    elif n == 7:
        baseline = os.environ.get("HICS_PERF_BASELINE")
        args = ["--check", "--baseline", baseline] if baseline else ["--record"]
        if not baseline:
            print("Local T7 measurement only, no regression baseline supplied", file=sys.stderr)
        scenario([sys.executable, "-B", "scripts/perf_gate.py", *args])
    elif n == 8:
        scenario(["cargo", "run", "--offline", "--locked", "--release", "-p", "hics-fm-core",
                  "--example", "query_stress"])
    else:
        libtest(CARGO + ["-p", "hics-fm-backend-local", "--test", "trash_safety", "--test", "trash_no_clobber",
                         "--test", "symlink_copy", "--", "--show-output"])
        scenario(["bash", "scripts/test-portal.sh"], env={**os.environ, "HICS_PORTAL_SANDBOX": "1"})


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("level", type=int, choices=range(10))
    parser.add_argument("also", nargs="?", type=int, choices=(5, 6))
    args = parser.parse_args()
    n = args.level
    if args.also and {n, args.also} != {5, 6}:
        parser.error("only T5 and T6 may share a build")
    os.chdir(ROOT)
    base = Path(os.environ.setdefault("TMPDIR", "/var/tmp/dpfm/tmp")).resolve()
    base.mkdir(parents=True, exist_ok=True)
    if subprocess.check_output(["findmnt", "-n", "-o", "FSTYPE", "-T", base], text=True).strip() in ("tmpfs", "ramfs"):
        raise RuntimeError("disk-backed TMPDIR required")
    try:
        with tempfile.TemporaryDirectory(dir=base, prefix=f"T{n}-") as directory:
            if args.also:
                from qt_smoke_batch import dispatch
                target = Path(os.environ.get("CARGO_TARGET_DIR", "target"))
                def consume(number, folder, app, verify, inherited):
                    before = TOTAL.copy()
                    smoke(number, folder, app, verify, inherited)
                    delta = TOTAL - before
                    print(f"T{number} passed={delta['passed']} skipped={delta['skipped']} failed={delta['failed']}")
                    if not delta["passed"] and not delta["failed"]:
                        raise RuntimeError(f"T{number} had no passing scenario")
                dispatch((n, args.also), ROOT, target, Path(directory), run, consume)
            else:
                level(n, Path(directory))
    except (OSError, subprocess.CalledProcessError, ValueError, RuntimeError) as error:
        print(error, file=sys.stderr)
        TOTAL["failed"] += 1
    label = f"T{n}+T{args.also}" if args.also else f"T{n}"
    print(f"{label} passed={TOTAL['passed']} skipped={TOTAL['skipped']} failed={TOTAL['failed']}")
    return 1 if TOTAL["failed"] else 0 if TOTAL["passed"] else 77


if __name__ == "__main__":
    sys.exit(main())
