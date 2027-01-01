"""Recompute paired coverage from the original CSVs in launch order."""
import argparse
import csv
import json
from pathlib import Path
from run import inspect


def audit(root, rehearsal=False, high_refresh=False):
    info = json.loads((root / "environment.json").read_text())
    if info.get("high_refresh", False) is not high_refresh:
        raise ValueError("unexpected display profile")
    if high_refresh and (rehearsal or info.get("platform") != "wayland"):
        raise ValueError("high refresh requires Wayland")
    if info["cold"] or info["diagnostic"] != rehearsal or info["rehearsal"] != rehearsal:
        raise ValueError("unexpected series type")
    paths = sorted(root.glob("*.csv"))
    launches = []
    screens = set()
    for path in paths:
        with path.open() as stream:
            rows = list(csv.DictReader(stream))
        if not rows:
            raise ValueError(f"empty trace {path}")
        screens.add(tuple(rows[0][key] for key in ("width", "height", "hz", "dpr")))
        if len(screens) != 1:
            raise ValueError("mixed screens")
        launches.append((int(rows[0]["start"]), path, rows))
    if len(launches) < 65 or len(launches) > 125 or len(launches) % 2 == 0:
        raise ValueError("incomplete series")
    end = 0
    counts = {"Full": 0, "Off": 0}
    pairs = (len(launches) - 5) // 2
    for i, (start, path, rows) in enumerate(sorted(launches, key=lambda x: x[0])):
        if start <= end:
            raise ValueError("overlapping or repeated launches")
        end = int(rows[-1]["submitted"])
        if i < 5:
            mode = "Full" if i % 2 == 0 else "Off"
            expected = f"warm-{i}-{mode}"
        else:
            pair, position = divmod(i - 5, 2)
            mode = "Full" if position == pair % 2 else "Off"
            expected = f"{'pair' if pair < 30 else 'extra'}-{pair:02}-{mode}"
        if path.stem != expected:
            raise ValueError(f"expected {expected}, found {path.stem}")
        log = path.with_suffix(".log").read_text().splitlines()
        if not rehearsal and "platform=wayland" not in log:
            raise ValueError("missing Wayland evidence")
        active = inspect(rows, mode, rehearsal, high_refresh)
        if i >= 5:
            counts[mode] += active
    if counts != json.loads((root / "counts.json").read_text()) or min(counts.values()) < 1000:
        raise ValueError("coverage mismatch")
    return {"rehearsal": rehearsal, "pairs": pairs, "active": counts}


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("directory", type=Path)
    parser.add_argument("--rehearse", action="store_true")
    args = parser.parse_args()
    print(json.dumps(audit(args.directory, args.rehearse)))
