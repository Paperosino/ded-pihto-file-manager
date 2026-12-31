"""Measure §4 actions against a real synchronized Qt scene in an isolated profile."""
import argparse
import json
import os
from pathlib import Path
import statistics
import subprocess
import tempfile

from view_profile import decline_telemetry, motion_environment, prepare_name_order
from view_budgets import ACTIONS, SPEC, inventory

ROOT = Path(__file__).resolve().parents[1]
FIELDS = {
    10000: {"data", "icons", "list", "rename", "menu", "properties"},
    100000: {"typeahead", "extend", "filter", "close", "before_remove", "after_remove"},
}


def summarize(samples, runs):
    inventory(SPEC.read_text())
    if len(samples) != runs * 2 or runs < 1:
        raise ValueError("incomplete action series")
    columns = {}
    for i, sample in enumerate(samples):
        size = 10000 if i < runs else 100000
        if sample.keys() != FIELDS[size] | {"rows"} or sample["rows"] != size:
            raise ValueError("wrong fixture or incomplete scene")
        for field, value in sample.items():
            if type(value) is not int or value <= 0:
                raise ValueError(f"{field}: expected a positive integer")
            if field != "rows":
                columns.setdefault(field, []).append(value)
        if size == 100000 and not sample["before_remove"] <= sample["after_remove"] <= sample["filter"]:
            raise ValueError("filter notification outside input-to-frame interval")
    medians = {field: statistics.median(values) for field, values in columns.items()}
    result = {}
    for name, (limit, unit, keys) in ACTIONS.items():
        # Both toggle directions and both type-ahead keystrokes must fit.
        value = max(medians[k] for k in keys) / (1000 if unit.startswith("мкс") else 1000000)
        result[name] = dict(value=value, limit=limit, unit=unit, exceeded=value > limit)
    return result


def measure(binary, runs):
    samples = []
    with tempfile.TemporaryDirectory(prefix="view-actions-") as directory:
        work = Path(directory)
        probe = work / "actions.so"
        flags = subprocess.check_output(["pkg-config", "--cflags", "--libs", "Qt6Quick", "Qt6Test"], text=True)
        subprocess.run(["c++", "-std=c++20", "-shared", "-fPIC", "-O2", "-Wall", "-Wextra", "-Werror",
                        ROOT / "qa/view-perf/actions.cpp", "-o", probe, *flags.split()], check=True)
        for size in FIELDS:
            home = work / str(size)
            home.mkdir()
            specials = ["zebra", "zoo"] if size == 100000 else ["zebra"]
            for i in range(size - len(specials)):
                (home / f"entry-{i:06}").touch()
            for name in specials:
                (home / name).touch()
            for _ in range(runs):
                with tempfile.TemporaryDirectory(dir=work) as profile:
                    decline_telemetry(profile)
                    prepare_name_order(Path(profile) / "CONFIG")
                    env = dict(**motion_environment(), HOME=str(home), PATH="/usr/bin:/bin", XDG_RUNTIME_DIR=profile,
                               TMPDIR=profile, ACTION_ROWS=str(size), LD_PRELOAD=str(probe),
                               QT_QPA_PLATFORM="offscreen", QT_QUICK_BACKEND="software")
                    for name in ("DATA", "CACHE", "CONFIG", "STATE"):
                        env[f"XDG_{name}_HOME"] = str(Path(profile) / name)
                    result = subprocess.run([binary], env=env, capture_output=True, timeout=120)
                    if result.returncode or b"hics-fm-qml:" in result.stderr:
                        raise RuntimeError(f"rows={size} exit={result.returncode} {result.stderr[-2048:]!r}")
                    samples.append(json.loads(result.stdout))
    return samples


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("binary", type=Path)
    parser.add_argument("--quick", action="store_true")
    args = parser.parse_args()
    runs = 1 if args.quick else 30
    samples = measure(args.binary.resolve(strict=True), runs)
    results = summarize(samples, runs)
    from view_perf_oracle import validate_actions
    validate_actions(dict(profile="offscreen-software", samples_ns=samples, results=results), quick=args.quick)
    print(json.dumps(dict(profile="offscreen-software", samples_ns=samples, results=results), ensure_ascii=False))
    if os.environ.get("GITHUB_STEP_SUMMARY"):
        with open(os.environ["GITHUB_STEP_SUMMARY"], "a", encoding="utf-8") as out:
            print("### Qt actions · offscreen diagnostics\n\n| Action | Median | Limit | Unit | Over |", file=out)
            print("|---|---:|---:|---|---|", file=out)
            for name, r in results.items():
                print(f"| {name} | {r['value']:.3f} | {r['limit']} | {r['unit']} | {r['exceeded']} |", file=out)


if __name__ == "__main__":
    main()
