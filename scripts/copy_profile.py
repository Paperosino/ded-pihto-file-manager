"""Publish measured F5 diagnostics separately from dedicated CI medians."""
import argparse
import json
from pathlib import Path
import re
from copy_perf import parse, CASE


def profile(log):
    row = parse(log, legacy=True)
    groups = {}
    for name, calls, ns, errors in re.findall(
            r"^SYNC (\w+) calls=(\d+) ns=(\d+) errors=(\d+)$", log, re.M):
        if name in groups or int(errors) or not int(calls) or not int(ns):
            raise ValueError(f"invalid fsync evidence: {name}")
        groups[name] = dict(calls=int(calls), ns=int(ns), errors=0)
    if set(groups) != {"journal", "directory", "other"}:
        raise ValueError("incomplete fsync profile")
    return dict(case=CASE, **row, fsync=groups)


def markdown(rows):
    lines = ["| Run | F5 ms | Signals | Journal ms | Directory ms | Other ms |",
             "|---|---:|---:|---:|---:|---:|"]
    for name, row in rows.items():
        values = [f"{row['fsync'][key]['ns']/1e6:.2f}" for key in ("journal","directory","other")]
        lines.append(f"| {name} | {row['wall_ms']} | {row['snapshots']} | " + " | ".join(values) + " |")
    return "\n".join(lines)+"\n"


if __name__ == "__main__":
    cli = argparse.ArgumentParser()
    cli.add_argument("before", type=Path)
    cli.add_argument("after", type=Path)
    cli.add_argument("output", type=Path)
    args = cli.parse_args()
    rows = {key:profile(getattr(args,key).read_text()) for key in ("before","after")}
    args.output.mkdir(exist_ok=True, parents=True)
    (args.output/"profile.json").write_text(json.dumps(rows, indent=2)+"\n")
    (args.output/"profile.md").write_text(markdown(rows))
