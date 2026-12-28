"""Validate the isolated grid's raw QRhi transcript, independently of the exit code."""
import re


def validate(log):
    steps = reused = 0
    full = 0
    counts = []
    totals = []
    peak = None
    for line in log.splitlines():
        if line.startswith("SCROLL "):
            match = re.fullmatch(r"SCROLL step=(\d+) edge=(000|255)\.png verified=(\d+) reused=(\d+)", line)
            if not match or full:
                raise ValueError("unexpected scroll record")
            index, edge, count, changed = map(int, match.groups())
            if (index != steps or edge != 255 * (steps % 2) or not 4 <= count <= 128
                    or not reused <= changed <= reused + count or (not steps and changed)):
                raise ValueError("invalid scroll observation")
            steps += 1
            reused = changed
        elif line.startswith("FULL verified="):
            if steps != 5 or not reused:
                raise ValueError("missing scroll or delegate reuse")
            if counts or full:
                raise ValueError("unexpected full-window sample")
            full = 128 if line == "FULL verified=128 fallback=128" else 0
            if full != 128:
                raise ValueError("invalid warmup count")
        elif line.startswith("GRID verified="):
            if full != 128 or len(counts) != int(bool(totals)) or peak is not None:
                raise ValueError("unexpected grid sample")
            count = 128 if line == "GRID verified=128 fallback=128" else 0
            if count != full:
                raise ValueError("insufficient or impossible grid coverage")
            counts.append(count)
        elif line.startswith("ATLAS frame="):
            match = re.fullmatch(r"ATLAS frame=(\d+) draw=(\d+) indexed=(\d+) total=(\d+)", line)
            if not match or len(counts) != 1:
                raise ValueError(line)
            index, draw, indexed, total = map(int, match.groups())
            if index != len(totals) + 1 or total != draw + indexed or not 1 <= total <= 4:
                raise ValueError("invalid grid draw count: " + line)
            totals.append(total)
        elif line.startswith("GRID peak="):
            if peak is not None or len(counts) != 2:
                raise ValueError("unexpected grid peak")
            peak = int(line.removeprefix("GRID peak="))
    if len(totals) < 10 or peak != max(totals):
        raise ValueError("incomplete grid measurement")
    return counts, len(totals), peak
