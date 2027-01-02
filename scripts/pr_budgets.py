"""Measure the portable CPU series. Hosted results cannot become reference baselines."""
import os
from pathlib import Path
import sys
from perf_gate import collect
from view_budgets import sort_result


def summary(directory):
    report = collect(directory,pr=True)
    lines = ["### CPU benchmarks · "+report["environment"]["sha"], "",
             "| Benchmark | Samples | Median ns | p95 ns |","|---|---:|---:|---:|"]
    for name,row in report["results"].items():
        lines.append(f'| {name} | {row["runs"]} | {row["median_ns"]} | {row["p95_ns"]} |')
    sort = sort_result(report["results"])
    lines.extend(["", f"**{sort['name']}** · maximum median {sort['worst_ms']:.6f} ms "
                  f"(limit {sort['limit']} ms, exceeded {sort['exceeded']}, hosted diagnostic)"])
    return "\n".join(lines)+"\n"


if __name__=="__main__":
    text=summary(Path(sys.argv[1]).resolve(strict=True))
    print(text)
    if os.environ.get("GITHUB_STEP_SUMMARY"):
        with open(os.environ["GITHUB_STEP_SUMMARY"],"a",encoding="utf-8") as out:
            out.write(text)
