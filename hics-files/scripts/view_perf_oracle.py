"""Reconstruct Qt timing summaries independently of the benchmark producer."""
import json
import math
from pathlib import Path
from statistics import median
import sys


def positive(value):
    return type(value) in (float, int) and math.isfinite(value) and value > 0


def validate(report, *, quick):
    count = 1 if quick else 30
    rows = report["samples"]
    if (report["profile"] != "offscreen-software" or report["quick"] is not quick
            or [r["rows"] for r in rows] != [0]*count + [10000]*(2*count) + [100000]
            or any(r["navigation"] is not (count <= i < len(rows)-1 and (i-count)%2 == 1)
                   for i, r in enumerate(rows))):
        raise ValueError("missing directory measurements")
    empty, large, nav, scroll = rows[:count], rows[count:-1:2], rows[count+1:-1:2], rows[-1]
    if (not all(positive(r.get(k)) for r in rows for k in ("swap_ms", "ready_ms", "rss_kib", "final_kib"))
            or any(r["swap_ms"] > r["ready_ms"] for r in rows)
            or not all(positive(r.get("tab_ms")) for r in rows[:-1])
            or not all(positive(r.get("first_content_ms")) and r["first_content_ms"] <= r["tab_ms"]
                       for r in nav)):
        raise ValueError("invalid frame timing or RSS")
    if not (scroll["recycled"] is True and scroll["frames"] >= 30
            and scroll["scroll_ms"] >= (5000 if quick else 600000)
            and scroll["high"] - scroll["low"] >= 1000 and positive(scroll["p99_ms"])):
        raise ValueError("incomplete scroll")

    def mid(series, field):
        return median(row[field] for row in series)

    values = dict(navigation_ms=mid(nav, "first_content_ms"), startup_ms=mid(empty, "swap_ms"),
                  interactive_ms=mid(empty, "ready_ms"), empty_tab_ms=mid(empty, "tab_ms"),
                  large_tab_ms=mid(large, "tab_ms"), rss_delta_kib=scroll["rss_kib"]-mid(empty, "rss_kib"),
                  scroll_p99_ms=scroll["p99_ms"])
    limits = dict(navigation_ms=100, startup_ms=400, interactive_ms=400, empty_tab_ms=120,
                  large_tab_ms=120, rss_delta_kib=61440, scroll_p99_ms=16.7)
    if (report["values"] != values or report["limits"] != limits
            or report["exceeded"] != [k for k in limits if values[k] > limits[k]]):
        raise ValueError("inconsistent Qt benchmark totals, budgets or violations")


if __name__ == "__main__":
    validate(json.loads(Path(sys.argv[1]).read_text()), quick=False)
