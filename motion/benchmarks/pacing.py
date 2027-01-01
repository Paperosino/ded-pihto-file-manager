"""Frame submission pacing for the continuous control and morph window."""
import argparse
import csv
import json
from pathlib import Path
from response import report as response


def intervals(rows, morph_only=False):
    # Anchor at the last submission preceding dispatch. A previously queued
    # frame delivered after dispatch belongs to the interval population.
    command = int(rows[0]["input"])
    previous = None
    deltas = []
    for row in rows:
        current = int(row["submitted"])
        if previous is not None and current <= previous:
            raise ValueError("out-of-order submission")
        if current > command:
            if previous is None:
                raise ValueError("no pre-command submission")
            deltas.append(current - previous)
            if morph_only and row["settled"] == "1":
                return deltas
        previous = current
    if not deltas or morph_only:
        raise ValueError("incomplete active range")
    return deltas


def stats(deltas, hz):
    if len(deltas) < 1000 or not 1 <= hz <= 1000 or min(deltas) <= 0:
        raise ValueError("invalid interval population")
    ordered = sorted(deltas)
    slow = sum(ns * hz > 1_500_000_000 for ns in ordered)
    n = len(ordered)
    periods = {f"p{p}": ordered[(p*n+99)//100-1] * hz / 1e9 for p in (50, 95, 99)}
    return dict(periods=periods, n=n, slow=slow, percent=100*slow/n, within_budget=100*slow <= n,
                max_ns=ordered[-1], **{f"p{p}_ns": ordered[(p*n+99)//100-1] for p in (50,95,99)})


def report(root, rehearsal, high_refresh=False):
    # Reuse the full input audit, independently of the latency verdict.
    latency = response(root, rehearsal, high_refresh)
    profile = latency["profile"]
    hz = float(profile[2])
    series = {key: [] for key in ("Full", "Off", "Reduced", "Full_morph")}
    for path in [*sorted((root/"pairs").glob("pair-*.csv")),
                 *sorted((root/"reduced").glob("control-*.csv"))]:
        with path.open() as stream:
            rows = list(csv.DictReader(stream))
        mode = path.stem.split("-")[-1]
        series[mode].extend(intervals(rows))
        if mode == "Full":
            series["Full_morph"].extend(intervals(rows, True))
    # The first 30 pairs always stand on their own for the slow-frame gate.
    # Only the shorter morph prefix may need tail samples for p99.
    morph = series["Full_morph"]
    primary_n = len(morph)
    primary_slow = sum(ns * hz > 1_500_000_000 for ns in morph)
    primary = dict(n=primary_n, slow=primary_slow, within_budget=100*primary_slow <= primary_n)
    for path in sorted((root/"pairs").glob("extra-*-Full.csv")):
        with path.open() as stream:
            morph.extend(intervals(list(csv.DictReader(stream)), True))
    results = {key: stats(values, hz) for key, values in series.items()}
    results["Full_morph"].update(primary=primary, extra_n=len(morph)-primary_n)
    return dict(profile=profile, response=latency["summary"], diagnostic=rehearsal, threshold_ns=1.5e9/hz,
                intervals=results, reference_pass=not high_refresh and not rehearsal and primary["within_budget"]
                and all(group["within_budget"] for group in results.values()))


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("directory", type=Path)
    parser.add_argument("--rehearse", action="store_true")
    args = parser.parse_args()
    result = report(args.directory, args.rehearse)
    print(json.dumps(result))
    if not args.rehearse and not result["reference_pass"]:
        raise SystemExit(1)
