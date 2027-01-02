"""Generate per-run statistics from a complete, paired UX-09 series."""
import sys
from pathlib import Path

from report import summarize

root = Path(sys.argv[1])
first = int(sys.argv[2])
runs = []
for state in ("обычный", "сниженный"):
    for cache in ("cold", "warm"):
        runs.append((state, cache, "preview.log"))
for state in ("обычный", "сниженный"):
    runs.append((state, "F5", "window.log"))
    runs.append((state, "поиск", None))
for state in ("обычный", "сниженный"):
    for name in ("разворот", "вкладки", "меню", "инспектор", "каскад"):
        runs.append((state, name, "preview.log"))


def fmt(stats):
    if not stats:
        return "—"
    return " / ".join(f"{stats[k]:.3f}" for k in ("median_ms", "p95_ms", "max_ms"))


print("| № | Режим | Сценарий | Выдача Qt | Показ | Интервалов показа |")
print("|---|---|---|---|---|---|")
for number, (state, name, filename) in enumerate(runs, first):
    if number >= first + 4:  # Atlas lifetime regression occupies a separate slot.
        number += 1
    for suffix in ([""] if filename else ["button", "escape"]):
        path = root / f"polish{number}" / (filename or f"{suffix}/probe.log")
        row = summarize(path)
        if not any(e[0] == "renderer" and "NVIDIA" in e for e in row["metadata"]):
            raise ValueError(f"unverified GPU {path}")
        if ["clock", "1"] not in row["metadata"]:
            raise ValueError(f"missing monotonic clock {path}")
        swap = row.get("scroll_swap", row["swap_interval"])
        shown = row.get("scroll_shown", row["shown_interval"])
        print(f"| {number} | {state} | {name} {suffix} | {fmt(swap)} | {fmt(shown)} | {shown['count']} |")
