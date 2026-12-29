"""Test-only chapter report with synthetic copy and sort samples at the exact limit."""
import json

import chapter_ci
import copy_perf
from perf_gate import summarize


def chapter_fixture():
    report = json.loads(chapter_ci.REPORT.read_text())
    report["pending"] = []
    rows = {r["name"]: r for r in report["samples"]}
    bench = chapter_ci.bench
    rows[bench.START].update(value=350, exceeded=False, startup=dict(
        swap_ms=350, ready_ms=360, input_ms=370, response_ms=400, tab_ms=30))
    rows[bench.TAB].update(value=120, exceeded=False, tab_ms={"0": 30, "1000": 40, "10000": 120})
    rows["Новое окно"].update(value=120, exceeded=False, ready_ns={"0": 1, "10000": 120000000})
    series = {f"sort/{key}": summarize([120_000_000] * 20) for key in ("Name", "Size", "Modified")}
    rows[bench.SORT].update(value=120, exceeded=False, series=series)
    rows[bench.F5].update(value=250, exceeded=False, case=copy_perf.CASE, samples=[
        dict(wall_ms=ms, snapshots=2, snapshot_ns=[1, 2000]) for ms in (249, 250, 251)])
    batch = dict(name="many-small", mode="verify", files=5000, bytes=20480000, seed=87,
                 vfs=dict(runs=1, samples_ns=[120000000]), cp=dict(runs=1, samples_ns=[100000000]),
                 vfs_batches=[dict(ns=120000000, items=5000, windows=79, fallback=0)])
    rows[bench.BATCH].update(bench.copy_metrics("many-small", batch)[bench.BATCH])
    return report
