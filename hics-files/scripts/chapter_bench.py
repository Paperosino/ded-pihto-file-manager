"""Run real §4 diagnostics by exact name. Missing routes are fatal in coverage mode."""
import argparse
import json
import os
from pathlib import Path
import re
import runpy
import shutil
import subprocess
import sys
import tempfile

import listing_cost
import chapter_routes
from view_budgets import (ACTIONS, BATCH, BUDGETS, COPY, F5, SCROLL, SORT, SPEC,
                          batch_result, inventory, sort_result)

ROOT = SPEC.parents[2]
MILLION = "1 000 000 записей, полный листинг"
RSS = "RSS на 1 000 000 записей"
SCAN = "Глобальный поиск без индекса, 1 млн файлов"
SEARCH = "Глобальный поиск с индексом, 1 млн"
SIZE = "Размер индекса на 1 млн файлов"
LARGE = "1 000 × 5 МиБ"
TINY = "100 000 × 1 КиБ"
NVME = "1 × 10 ГиБ на NVMe"
BATTERY = "Индексация на батарее"
START = "Старт до первого кадра"
TAB = "Новая вкладка"
GRID = "Скролл 1 000 строк с миниатюрами 256 px"
EXTRA = {
    **{k: (route, limit) for k, (route, limit, _) in chapter_routes.RULES.items()},
    listing_cost.COST: ("listing", "≤ 6 мкс"),
    listing_cost.CALLS: ("listing", "≤ 2"),
    GRID: ("grid", "p99 ≤ 16.7 мс"),
    MILLION: ("million-view", "≤ 8 с"),
    RSS: ("million-view", "≤ 900 МиБ `[ТРЕБУЕТ ЗАМЕРА]`"),
    SCAN: ("million-search", "≤ 8 с (с прогрессом)"),
    SEARCH: ("million-search", "≤ 80 мс"),
    SIZE: ("million-search", "≤ 200 МиБ"),
    LARGE: ("many-large", "≤ 1.5× `cp`"),
    TINY: ("many-tiny", "≤ 2× `cp`"),
    NVME: ("single-nvme", "≥ 85 % от `cp`"),
    BATTERY: ("battery", "приостановлена (по умолчанию)"),
}


def catalog(text):
    rows = inventory(text)
    routes = {**dict.fromkeys(BUDGETS, "view"), SCROLL: "view",
              **dict.fromkeys(ACTIONS, "actions"), SORT: "sort", BATCH: "many-small", F5: "f5"}
    for name, (route, budget) in EXTRA.items():
        if name in routes or rows.get(name) != budget:
            raise ValueError(f"duplicate or changed budget: {name}")
        routes[name] = route
    return {name: {"budget": budget, "route": routes.get(name)} for name, budget in rows.items()}


def metric(value, limit, unit):
    if type(value) not in (int, float) or not 0 < value < float("inf"):
        raise ValueError(f"invalid {unit} measurement")
    return dict(value=value, limit=limit, unit=unit, exceeded=value > limit)


def search_metrics(log):
    def one(pattern):
        matches = re.findall("^" + pattern + "$", log, re.M)
        if len(matches) != 1:
            raise ValueError(f"missing or duplicate search evidence: {pattern}")
        return matches[0]

    elapsed = one(r"walk visited=1001001 indexed=false elapsed=(\d+\.\d+)")
    warm = one(r"warm_n=50 p50_ms=(\d+\.\d+) p95_ms=\d+\.\d+ max_ms=\d+\.\d+")
    size = int(one(r"cache_bytes (\d+)"))
    return {SCAN: metric(float(elapsed), 8, "с"), SEARCH: metric(float(warm), 80, "мс"),
            SIZE: metric(size / 2**20, 200, "МиБ")}


def copy_metrics(route, sample):
    if route == "many-small":
        result = batch_result(sample)
        evidence = {k: sample[k] for k in ("name", "mode", "files", "bytes", "seed", "vfs_batches", "vfs", "cp")}
        return {BATCH: metric(result["vfs_ns"] / 1e6, COPY[BATCH][0], "мс") | {"batch": evidence}}
    name, count, size, limit = {
        "many-large": (LARGE, 1000, 5 << 20, 1.5),
        "many-tiny": (TINY, 100000, 1024, 2),
        "single-nvme": (NVME, 1, 10 << 30, 85),
    }[route]
    if (sample["mode"], sample["name"], sample["seed"], sample["files"], sample["bytes"]) != (
            "verify", route, 87, count, count * size):
        raise ValueError("wrong copy fixture")
    times = []
    for tool in ("vfs", "cp"):
        row = sample[tool]
        ns = row["samples_ns"]
        if (type(row["runs"]) is not int or row["runs"] != 1 or type(ns) is not list
                or len(ns) != 1 or type(ns[0]) is not int or ns[0] <= 0):
            raise ValueError("invalid verify timing")
        times.append(ns[0])
    if route == "single-nvme":
        vfs, cp = times
        return {NVME: dict(value=100 * cp / vfs, limit=limit, unit="% от cp",
                           exceeded=100 * cp < limit * vfs, vfs_ns=vfs, cp_ns=cp)}
    return {name: metric(times[0] / times[1], limit, "× cp") | dict(vfs_ns=times[0], cp_ns=times[1])}


def require_nvme(root):
    source = subprocess.check_output(["findmnt", "-n", "-o", "SOURCE", "-T", root], text=True).strip()
    if not re.fullmatch(r"/dev/nvme\d+n\d+(?:p\d+)?(?:\[[^\n]*\])?", source):
        raise ValueError(f"expected a directly mounted NVMe device, got {source!r}")
    if shutil.disk_usage(root).free < 30 * 2**30:
        raise ValueError("NVMe comparison needs 30 GiB free")


def grid_metrics(row):
    if (row["rows"] != 1000 or row["low"] != 0 or row["high"] != 999
            or row["loadedPages"] < 100 or row["p99_saturated"] is not False):
        raise ValueError("incomplete or saturated thumbnail scroll")
    return {GRID: metric(row["p99_ms"], 16.7, "мс")}


def million_view(binary, work):
    # Some filesystems (notably Btrfs) do not advertise a fixed inode pool.
    capacity = os.statvfs(work)
    if capacity.f_files and capacity.f_favail < 1_100_000:
        raise ValueError("need one million inodes and a 100k reserve")
    probe = work / "probe.so"
    flags = subprocess.check_output(["pkg-config", "--cflags", "--libs", "Qt6Quick", "Qt6Test"],
                                    text=True).split()
    subprocess.run(["c++", "-fPIC", "-shared", "-std=c++20", "-O2",
                    ROOT / "qa/view-perf/probe.cpp", "-o", probe, *flags], check=True, timeout=120)
    home, target = work / "empty", work / "million"
    home.mkdir()
    target.mkdir()
    for i in range(1_000_000):
        (target / f"entry-{i:06}").touch(exist_ok=False)
    run = runpy.run_path(str(ROOT / "scripts/view-perf.py"))["run"]
    row = run(binary, probe, home, 1_000_000, 0, target=target)
    return million_metrics(row)


def million_metrics(row):
    # The configured row count alone cannot prove a complete model publication.
    times = row["batch_ms"]
    if (row["navigation"] is not True or row["rows"] != 1_000_000
            or row["tab_inserted"] != 1_000_000 or row["tab_removed"] != 0
            or len(times) != 977 or not 0 < times[0] <= times[-1] <= row["tab_ms"]
            or not times[0] <= row["first_content_ms"] <= row["tab_ms"]
            or any(not b - a >= 16 for a, b in zip(times, times[1:]))):
        raise ValueError("incomplete navigation")
    return {MILLION: metric(row["tab_ms"] / 1000, 8, "с"),
            RSS: metric(row["final_kib"] / 1024, 900, "МиБ")}


def run_route(route, work):
    target = Path(os.environ["CARGO_TARGET_DIR"]).resolve(strict=True)
    binary = target / "debug/hics-fm-app"

    def script(name, *args, **env):
        return subprocess.check_output([sys.executable, "-B", ROOT / "scripts" / name, *args],
                                       cwd=ROOT, text=True, timeout=3900, env=dict(os.environ, **env))

    if any(row[0] == route for row in chapter_routes.RULES.values()):
        return chapter_routes.measure(route, target, work)
    if route == "listing":
        return listing_cost.measure(target, work)
    if route == "view":
        from view_perf_oracle import validate
        report = json.loads(script("view-perf.py", binary, "--quick"))
        validate(report, quick=True)
        metrics = report["chapter_four"]
        empty, large = report["samples"][:2]
        metrics[START]["startup"] = {key: empty[key] for key in
                                    ("swap_ms", "ready_ms", "input_ms", "response_ms", "tab_ms")}
        metrics[TAB]["tab_ms"] = {str(r["rows"]): r["tab_ms"]
                                  for r in (empty, report["thousand"][0], large)}
        return metrics
    if route == "actions":
        from view_actions import measure, summarize
        return summarize(measure(binary, 1), 1)
    if route == "million-view":
        return million_view(binary, work)
    if route == "grid":
        log = script("test-thumbnail-grid.py", binary, "--chapter-four")
        return grid_metrics(json.loads(log.splitlines()[0]))
    if route == "million-search":
        return search_metrics(script("search-million.py", HICS_MILLION_ROOT=str(work)))
    if route == "battery":
        script("idle-acceptance.py")
        return {BATTERY: dict(value="paused", exceeded=False)}
    if route == "sort":
        from perf_gate import collect_sort
        series = collect_sort(target / "release/examples")
        result = sort_result(series)
        return {SORT: metric(result["worst_ms"], result["limit"], "мс") | {"series": series}}
    if route == "f5":
        from copy_perf import checked
        script("copy_perf.py", binary, work / "f5")
        report = json.loads((work / "f5/f01.json").read_text())
        return {F5: metric(checked(report), COPY[F5][0], "мс") |
                {"samples": report["samples"], "case": report["case"]}}
    if route == "single-nvme":
        require_nvme(work)
    if route in {"many-small", "many-large", "many-tiny", "single-nvme"}:
        raw = subprocess.check_output([target / "release/hics-fm-testkit", "verify", route],
                                      env=dict(os.environ, HICS_F01_SEED="87", TMPDIR=str(work)), timeout=1800)
        return copy_metrics(route, json.loads(raw))
    raise ValueError(f"unknown benchmark route: {route}")


def disk_root(*, reserve=30 * 2**30):
    root = Path(os.environ["TMPDIR"]).resolve(strict=True)
    if not root.is_relative_to("/var/tmp/dpfm") or not root.is_dir():
        raise ValueError("need a disk directory under /var/tmp/dpfm")
    fs = subprocess.check_output(["findmnt", "-n", "-o", "FSTYPE", "-T", root], text=True).strip()
    if not fs or fs in {"tmpfs", "ramfs"} or shutil.disk_usage(root).free < reserve:
        raise ValueError(f"need disk storage with {reserve} bytes free")
    # Pin subprocesses as well, including testkit's std::env::temp_dir().
    os.environ["TMPDIR"] = str(root)
    tempfile.tempdir = str(root)
    return root


def execute(rows, names, root, runner=run_route):
    groups = {}
    for name in names:
        route = rows[name]["route"]
        if not route:
            raise ValueError(f"no benchmark for {name}")
        groups.setdefault(route, []).append(name)
    for route, selected in groups.items():
        # Listing needs ext4 while the clone benchmark needs Btrfs.
        parent = root
        if route == "listing" and os.environ.get("HICS_CHAPTER_EXT4"):
            parent = Path(os.environ["HICS_CHAPTER_EXT4"]).resolve(strict=True)
            if not parent.is_dir() or shutil.disk_usage(parent).free < 2 * 2**30:
                raise ValueError("need a disk directory with 2 GiB free for listing")
        with tempfile.TemporaryDirectory(dir=parent, prefix="chapter-") as directory:
            results = runner(route, Path(directory))
        if results.keys() != {name for name, row in rows.items() if row["route"] == route}:
            raise ValueError(f"incomplete benchmark: {route}")
        for name in selected:
            yield dict(name=name, **rows[name], **results[name])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--list", action="store_true")
    mode.add_argument("--coverage", action="store_true")
    mode.add_argument("--run", action="append", metavar="NAME")
    mode.add_argument("--all", action="store_true")
    args = parser.parse_args()
    rows = catalog(SPEC.read_text())
    if args.list or args.coverage:
        print(json.dumps(rows, indent=2, ensure_ascii=False))
        if args.coverage and any(not row["route"] for row in rows.values()):
            parser.error("§4 benchmark coverage incomplete")
        return
    names = args.run or list(rows)
    for name in names:
        if name not in rows or not rows[name]["route"]:
            parser.error(f"unknown or unsupported §4 benchmark: {name}")
    for result in execute(rows, dict.fromkeys(names), disk_root()):
        print(json.dumps(result, ensure_ascii=False, allow_nan=False), flush=True)


if __name__ == "__main__":
    main()
