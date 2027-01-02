"""Summarize one main-window trace. Include idle gaps in whole-run intervals."""
import json
import math
import statistics
import sys
from pathlib import Path


def distribution(values):
    samples = sorted(v / 1e6 for v in values)
    if not samples:
        return None
    return dict(count=len(samples), median_ms=statistics.median(samples),
                p95_ms=samples[math.ceil(0.95 * len(samples)) - 1], max_ms=max(samples))


def summarize(path):
    lines = path.read_text(errors="replace").splitlines()
    events = [line.split()[1:] for line in lines if line.startswith("UX ")]
    frames = {}
    for kind in ("render", "swap", "shown"):
        rows = [(int(e[2]), int(e[1])) for e in events if e[0] == kind]
        frames[kind] = dict(rows)
        if len(rows) != len(frames[kind]):
            raise ValueError(f"duplicate {kind} frame")
    if len(frames["swap"]) < 2:
        raise ValueError("insufficient swaps")
    result = {"source": str(path), "markers": [s for s in lines if s.startswith("PASS ")],
              "key_dispatch": distribution(int(e[1]) for e in events if e[0] == "dispatch" and e[3] == "6"),
              "metadata": [e for e in events if e[0] in ("clock", "screen", "renderer")],
              "discarded": sum(e[0] == "discarded" for e in events)}
    for kind, stamps in frames.items():
        times = sorted(stamps.values())
        result[kind + "_interval"] = distribution(b-a for a, b in zip(times, times[1:]))
    for kind in ("swap", "shown"):
        if kind == "shown" and ["clock", "1"] not in events:
            continue
        result["render_to_" + kind] = distribution(
            end - frames["render"][key] for key, end in frames[kind].items())
    if ["scroll_begin"] in events:
        start = events.index(["scroll_begin"])
        stop = events.index(["scroll_end", "600", "0", "9999"], start)
        ids = {int(e[2]) for e in events[start:stop] if e[0] == "render"}
        for kind in ("shown", "swap"):
            times = sorted(t for key, t in frames[kind].items() if key in ids)
            result["scroll_" + kind] = distribution(b-a for a, b in zip(times, times[1:]))
        result["eight_ready_ms"] = next(int(e[1]) for e in events if e[0] == "thumbnails") / 1e6
    return result


if __name__ == "__main__":
    print(json.dumps([summarize(Path(p)) for p in sys.argv[1:]], indent=2))
