"""Measure command to first changed Qt submission, never physical presentation."""
import argparse
import csv
import json
from pathlib import Path
from audit import audit
from run import inspect


def first_change(rows, log, mode):
    first = rows[0]
    start, model = int(first["input"]), int(first["model"])
    markers = [line for line in log if line.startswith("target_applied=")]
    if markers != [f"target_applied={mode},{start},{model}"] or model <= start:
        raise ValueError("missing synchronous target change")
    for row in rows:
        width = float(row["extent"])
        if int(row["tick"]) == 0:
            if width != 92 or row["settled"] != "0":
                raise ValueError("unexpected initial content")
            continue
        if width == 92:
            continue
        stamps = [start, model, *(int(row[k]) for k in ("sync", "render_begin", "render_end", "submitted"))]
        if not 92 < width <= 512 or stamps != sorted(stamps):
            raise ValueError("invalid first changed submission")
        keys = ("input_model", "model_sync", "sync_render", "render", "render_submit")
        parts = {key: b-a for key, a, b in zip(keys, stamps, stamps[1:])}
        return dict(parts, model_submit=stamps[-1]-model, total=stamps[-1]-start)
    raise ValueError("unchanged surface")


def summarize(results, hz):
    if len(results) != 30 or not 1 <= hz <= 1000:
        raise ValueError("expected 30 launches and a valid refresh rate")
    p95 = {key: sorted(r[key] for r in results)[28] for key in results[0]}
    periods = p95["total"] * hz / 1e9
    return dict(p95_ns=p95, periods=periods, within_budget=periods <= 2)


def report(root, rehearsal, high_refresh=False):
    pairs, reduced = root / "pairs", root / "reduced"
    audit(pairs, rehearsal, high_refresh)
    meta = json.loads((pairs / "environment.json").read_text())
    extra = json.loads((reduced / "environment.json").read_text())
    if meta.get("reduced") or extra != dict(meta, reduced=True) or meta["platform"] != "wayland":
        raise ValueError("mixed binaries or environments")
    names = [f"warm-{i}-Reduced" for i in range(5)] + [f"control-{i:02}-Reduced" for i in range(30)]
    if sorted(p.stem for p in reduced.glob("*.csv")) != sorted(names):
        raise ValueError("incomplete Reduced series")
    groups = {m: [] for m in ("Full", "Off", "Reduced")}
    profiles = set()
    end = count = 0
    for path in [*sorted(pairs.glob("*.csv")), *(reduced / (n+".csv") for n in names)]:
        with path.open() as stream:
            rows = list(csv.DictReader(stream))
        mode = path.stem.split("-")[-1]
        log = path.with_suffix(".log").read_text().splitlines()
        if "platform=wayland" not in log:
            raise ValueError("expected Wayland")
        profiles.add(tuple(rows[0][k] for k in ("width", "height", "hz", "dpr")))
        result = first_change(rows, log, mode)
        if mode == "Reduced":
            if int(rows[0]["start"]) <= end:
                raise ValueError("Reduced overlaps a previous launch")
            active = inspect(rows, mode, rehearsal, high_refresh)
            if path.name.startswith("control-"):
                count += active
        end = max(end, int(rows[-1]["submitted"]))
        if path.name.startswith(("pair-", "control-")):
            groups[mode].append(result)
    if len(profiles) != 1 or count < 1000 or json.loads((reduced/"counts.json").read_text()) != {"Reduced": count}:
        raise ValueError("wrong coverage or mixed screens")
    profile = profiles.pop()
    summaries = {key: summarize(values, float(profile[2])) for key, values in groups.items()}
    return dict(profile=profile, diagnostic=rehearsal, summary=summaries, launches_ns=groups,
                reference_pass=not high_refresh and not rehearsal and all(r["within_budget"] for r in summaries.values()))


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("directory", type=Path)
    parser.add_argument("--rehearse", action="store_true")
    args = parser.parse_args()
    result = report(args.directory, args.rehearse)
    print(json.dumps(result))
    if not args.rehearse and not result["reference_pass"]:
        raise SystemExit(1)
