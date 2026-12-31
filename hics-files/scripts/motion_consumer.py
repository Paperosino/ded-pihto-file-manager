"""Run HM-PRF-008 against one Release binary and a private Wayland display."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

from perf177 import compare
from copy_perf import checked_samples
from f5_journal_series import wayland_sample, verify_normal_history
from view_budgets import COPY, F5
from view_perf_oracle import validate, validate_actions, validate_warm

ROOT = Path(__file__).resolve().parents[1]


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def run(args, mode, route):
    out = args.output / f"{route}-{mode}"
    out.mkdir()
    env = dict(os.environ, HICS_BENCH_MOTION=mode, TMPDIR=str(out))
    env.pop("HICS_F5_STAGES", None)
    if route.startswith("f5-"):
        _, size, scale = route.split("-")
        qt = subprocess.check_output(["qmake6", "-query", "QT_VERSION"], text=True).strip()
        env.update(HICS_F5_WAYLAND_SOCKET=str(args.wayland), HICS_F5_SCALE=scale)
        rows = []
        for i in range(1 if args.quick else 4):
            path = out / f"{i}.log"
            with tempfile.TemporaryDirectory(dir=out) as home, path.open("x") as log:
                fixture = Path(home) / "fixture"
                subprocess.run(["bash", "qa/folder-state/layout.sh", args.binary, fixture, "profile-normal"],
                               cwd=ROOT, env=env, stdout=log, stderr=subprocess.STDOUT, timeout=420, check=True)
                row = wayland_sample(path.read_text(), scale, qt, size)
                journal = fixture / "bench/state/hics-fm/undo.jsonl"
                verify_normal_history([json.loads(line) for line in journal.read_bytes().splitlines()])
                row["journal_sha256"] = digest(journal)
                rows.append(row)
        (out / "samples.json").write_text(json.dumps(rows))
        if args.quick:
            return {}
        value = checked_samples(rows[1:])
        return {F5: dict(value=value, limit=COPY[F5][0], exceeded=value > COPY[F5][0])}

    command = {
        "view": ["view-perf.py", args.binary, "--warm-wayland", args.wayland, "--opengl",
                 "--expected-sha256", args.sha256],
        "actions": ["view_actions.py", args.binary],
        "chapter": ["view-perf.py", args.binary],
        "window": ["test-live-window.py", args.binary],
    }[route]
    if args.quick:
        if route != "window":
            command.append("--quick")
    elif route == "window":
        command.extend(["--strict", "--wayland", args.wayland])
    report = out / "stdout"
    with report.open("x") as log, (out / "stderr").open("x") as err:
        proc = subprocess.run([sys.executable, "-B", ROOT / "scripts" / command[0], *command[1:]],
                              cwd=ROOT, env=env, stdout=log, stderr=err, timeout=3600)
    if route == "window":
        marker, *lines = report.read_text().splitlines()
        if marker != "PASS two ShellBridge launches use distinct profiles":
            raise ValueError("missing window check")
        windows = [json.loads(line) for line in lines]
        if args.quick:
            proc.check_returncode()
            return {}
        if ([r["entries"] for r in windows] != [0, 10000]
                or proc.returncode != int(any(r["exceeded"] for r in windows))):
            raise ValueError("incomplete window reports")
        return {str(r["entries"]): dict(value=r["medians"]["ready_ms"], limit=120,
                                       exceeded=r["exceeded"]) for r in windows}
    proc.check_returncode()
    data = json.loads(report.read_text())
    if route == "actions":
        validate_actions(data, quick=args.quick)
        return data["results"]
    if route == "chapter":
        validate(data, quick=args.quick)
        metrics = data["chapter_four"].copy()
        for key in ("interactive_ms", "rss_delta_kib"):
            metrics[key] = dict(value=data["values"][key], limit=data["limits"][key],
                                exceeded=key in data["exceeded"])
        return metrics
    validate_warm(data)
    if data["binary_sha256"] != args.sha256 or data["profile"] != "wayland-opengl":
        raise ValueError("wrong binary or renderer")
    limits = dict(startup_ms=400, interactive_ms=400, empty_tab_ms=120, large_tab_ms=120,
                  navigation_first_ms=100, navigation_full_ms=250)
    return {key: dict(value=value, limit=limits[key], exceeded=value > limits[key])
            for key, value in data["values"].items()}


def review(report, output):
    # The same app, renderer, output and population must back both routes.
    if not report["quick"]:
        for mode in ("Full", "Off"):
            if all(f"{route}-{mode}" in report["results"] for route in ("window", "view")):
                try:
                    windows = (output / f"window-{mode}/stdout").read_text().splitlines()[1:]
                    tabs = (output / f"view-{mode}/stdout").read_text()
                    result = compare([json.loads(r) for r in windows], json.loads(tabs))
                    (output / f"combined-{mode}.json").write_text(json.dumps(result, indent=2))
                except (OSError, ValueError, KeyError) as err:
                    report["errors"][f"combined-{mode}"] = str(err)
    report["overruns"] = []
    for case, metrics in report["results"].items():
        for metric, result in metrics.items():
            if result["exceeded"]:
                owner = {"window": "Qt / ShellBridge", "view": "Qt / FileView",
                         "chapter": "Qt / FileView", "actions": "Qt / FileView",
                         "f5": "ops / copy"}
                report["overruns"].append(dict(case=case, metric=metric,
                                                owner=owner[case.split("-")[0]], **result))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--wayland", type=Path, required=True)
    parser.add_argument("--sha256", required=True)
    parser.add_argument("--size", choices=["1920x1080", "2560x1440"], required=True)
    parser.add_argument("--quick", action="store_true")
    parser.add_argument("--only", nargs="+", choices=["actions", "window", "view", "f5", "chapter"])
    args = parser.parse_args()
    args.binary = args.binary.resolve(strict=True)
    args.output = args.output.resolve()
    if not args.wayland.is_absolute() or not args.wayland.is_socket():
        parser.error("private socket required")
    args.output.mkdir()
    report = dict(reference=False, quick=args.quick, sha256=args.sha256, results={}, errors={})
    routes = args.only or ["view", "window", "actions", "f5", "chapter"]
    if len(set(routes)) != len(routes):
        parser.error("duplicate route")
    if "f5" in routes:
        routes.remove("f5")
        routes.extend(f"f5-{args.size}-{dpr}" for dpr in ("1.25", "1.5"))
    for i, route in enumerate(routes):
        for mode in ("Full", "Off")[::1 if i % 2 == 0 else -1]:
            key = f"{route}-{mode}"
            print(key, flush=True)
            if digest(args.binary) != args.sha256:
                raise ValueError("binary changed")
            try:
                report["results"][key] = run(args, mode, route)
            except (OSError, ValueError, KeyError, subprocess.SubprocessError) as err:
                report["errors"][key] = str(err)
                print(err, flush=True)
    if digest(args.binary) != args.sha256:
        raise ValueError("binary changed")
    review(report, args.output)
    (args.output / "summary.json").write_text(json.dumps(report, ensure_ascii=False, indent=2))
    if report["errors"]:
        return 2
    return int(bool(report["overruns"]))


if __name__ == "__main__":
    sys.exit(main())
