"""Audit GUI thread CPU intervals independently of frame submission latency."""
import argparse
import json
from pathlib import Path
import re
from audit import audit


def samples(lines, mode):
    scopes = [s for s in lines if s.startswith("cpu_scope=")]
    if len(scopes) != 1 or not re.fullmatch(r"cpu_scope=gui-afterAnimating-v1 tiles=32 qt=6\.\d+\.\d+", scopes[0]):
        raise ValueError("unexpected GUI measurement scope")
    active, idle = [], []
    previous = 0
    ended = False
    for line in lines:
        if line.startswith("cpu_ns="):
            count, ns = map(int, line[7:].split(","))
            if ended or ns < 0 or (ns == 0 and count != previous) or count not in (previous, previous + 1):
                raise ValueError("invalid GUI time or update counter")
            (idle if count == previous else active).append(ns)
            previous = count
        if line.startswith("cpu_end="):
            if ended or line != f"cpu_end={len(active)+len(idle)},{len(active)}":
                raise ValueError("incomplete GUI intervals")
            ended = True
    if not ended or not idle or bool(active) != (mode == "Full"):
        raise ValueError("wrong mode or missing GUI samples")
    return scopes[0], active, idle


def summary(values):
    if len(values) < 1000:
        raise ValueError("insufficient samples")
    ordered = sorted(values)
    return dict(n=len(values), zero=values.count(0), **{f"p{p}_ns": ordered[(len(values)*p + 99)//100 - 1]
                                  for p in (50, 95, 99)})


def report(directory, rehearsal, high_refresh=False):
    series = audit(directory, rehearsal, high_refresh)
    scopes = set()
    updates, baseline = [], []
    for path in directory.glob("*.csv"):
        mode = path.stem.split("-")[-1]
        scope, active, idle = samples(path.with_suffix(".log").read_text().splitlines(), mode)
        scopes.add(scope)
        if path.name.startswith("warm-"):
            continue
        if mode == "Full":
            updates.extend(active)
        else:
            baseline.extend(idle)
    if len(scopes) != 1:
        raise ValueError("mixed Qt or instrumentation")
    full = summary(updates)
    within = full["p95_ns"] <= 1_000_000 and full["p99_ns"] <= 2_000_000
    return dict(series=series, scope=scopes.pop(), full=full, off=summary(baseline),
                within_budget=within, reference_pass=not high_refresh and not rehearsal and within)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("directory", type=Path)
    parser.add_argument("--rehearse", action="store_true")
    args = parser.parse_args()
    result = report(args.directory, args.rehearse)
    print(json.dumps(result))
    if not args.rehearse and not result["reference_pass"]:
        raise SystemExit(1)
