"""Paired Motion bench. Never reuse an output directory or mix stands."""
import argparse
import csv
import hashlib
import json
import math
import os
from pathlib import Path
import subprocess


def inspect(rows, mode, diagnostic):
    if not rows or int(rows[0]["tick"]) != 0 or int(rows[-1]["tick"]) != 80:
        raise ValueError("incomplete frame sequence")
    previous = 0
    previous_tick = 0
    last_width = 92
    identity = rows[0].copy()
    if not 0 < int(identity["start"]) <= int(identity["submitted"]) <= int(identity["input"]):
        raise ValueError("invalid startup timestamps")
    moving = 0
    done = False
    for row in rows:
        if any(row[key] != identity[key] for key in ("width", "height", "hz", "dpr", "start", "input", "model")):
            raise ValueError("mixed runs")
        if not all(math.isfinite(float(row[k])) for k in ("hz", "dpr", "extent")):
            raise ValueError("nonfinite data")
        if not diagnostic and (int(row["width"]) != 1920 or int(row["height"]) != 1080
                               or abs(float(row["hz"]) - 60) > 0.1 or float(row["dpr"]) != 1):
            raise ValueError("expected 1920x1080 at 60 Hz and DPR 1")
        timestamp = int(row["submitted"])
        if timestamp <= previous:
            raise ValueError("non-monotone frame trace")
        previous = timestamp
        tick = int(row["tick"])
        if tick not in (previous_tick, previous_tick + 1):
            raise ValueError("missing or reordered tick")
        previous_tick = tick
        if row["settled"] not in ("0", "1"):
            raise ValueError("invalid settled flag")
        if tick == 0:
            continue
        if not int(row["input"]) <= int(row["model"]) < timestamp:
            raise ValueError("invalid command timestamps")
        if int(row["settled"]):
            if float(row["extent"]) != 512:
                raise ValueError("wrong endpoint")
            done = True
        elif done or mode in ("Reduced", "Off"):
            raise ValueError("unexpected transition")
        elif last_width < float(row["extent"]) < 512:
            last_width = float(row["extent"])
            moving += 1
    if not done or (mode == "Full" and not moving):
        raise ValueError("missing samples")
    return moving if mode == "Full" else previous_tick


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("sample", type=Path)
    parser.add_argument("out", type=Path)
    group = parser.add_mutually_exclusive_group()
    group.add_argument("--diagnostic", action="store_true")
    group.add_argument("--rehearse", action="store_true")
    parser.add_argument("--reduced", action="store_true")
    parser.add_argument("--cold", choices=["Full", "Off"])
    args = parser.parse_args()
    if args.reduced and args.cold:
        parser.error("Reduced comparison must be separate")
    if args.rehearse and args.cold:
        parser.error("cold launch must be separate")
    args.diagnostic |= args.rehearse
    args.out.mkdir(exist_ok=False)
    exe = args.sample.resolve()
    digest = hashlib.sha256(exe.read_bytes()).hexdigest()
    info = {"reduced": args.reduced, "rehearsal": args.rehearse, "cold": args.cold, "diagnostic": args.diagnostic, "sha256": digest, "platform": os.getenv("QT_QPA_PLATFORM")}
    (args.out / "environment.json").write_text(json.dumps(info))

    def capture(name, mode):
        path = args.out / f"{name}-{mode}.csv"
        with path.open("xb") as stream:
            result = subprocess.run([exe, mode], stdout=stream, stderr=subprocess.PIPE, timeout=20, check=True)
        path.with_suffix(".log").write_bytes(result.stderr)
        if not args.diagnostic and b"platform=wayland\n" not in result.stderr.splitlines(keepends=True):
            raise ValueError("native Wayland required")
        with path.open() as stream:
            return inspect(list(csv.DictReader(stream)), mode, args.diagnostic)

    if args.cold:
        capture("cold", args.cold)
        return

    if args.reduced:
        for i in range(5):
            capture(f"warm-{i}", "Reduced")
        count = sum(capture(f"control-{i:02}", "Reduced") for i in range(30))
        if count < 1000 or hashlib.sha256(exe.read_bytes()).hexdigest() != digest:
            raise ValueError("invalid Reduced series")
        (args.out / "counts.json").write_text(json.dumps({"Reduced": count}))
        return

    modes = ["Full", "Off"]
    counts = dict.fromkeys(modes, 0)
    if args.rehearse or not args.diagnostic:
        for i in range(5):
            capture(f"warm-{i}", modes[i % 2])
    for pair in range(60):
        name = "pair" if pair < 30 else "extra"
        for mode in modes[::1 if pair % 2 == 0 else -1]:
            counts[mode] += capture(f"{name}-{pair:02}", mode)
        if (args.diagnostic and not args.rehearse) or (pair >= 29 and min(counts.values()) >= 1000):
            break
    if (args.rehearse or not args.diagnostic) and min(counts.values()) < 1000:
        raise ValueError("insufficient active frames")
    if hashlib.sha256(exe.read_bytes()).hexdigest() != digest:
        raise ValueError("binary changed")
    (args.out / "counts.json").write_text(json.dumps(counts))
    print(counts)


if __name__ == "__main__":
    main()
