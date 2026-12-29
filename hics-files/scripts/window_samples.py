"""Recheck both PERF-177 window series from test-live-window.py stdout.

Exit 0 within budget, 1 over budget, 2 invalid input. These local reports
do not certify hardware or tab-opening performance.
"""
import argparse
import json
from pathlib import Path
from statistics import median

from view_perf_oracle import positive


MARKER = "PASS two ShellBridge launches use distinct profiles"
FIELDS = ("first_ms", "ready_ms")
LIMIT_MS = 120


def unique_object(pairs):
    obj = dict(pairs)
    if len(obj) != len(pairs):
        raise ValueError("duplicate JSON key")
    return obj


def validate(text, entries):
    lines = text.strip().splitlines()
    if not lines or lines[:-1] not in ([], [MARKER]):
        raise ValueError("expected one final window report")
    report = json.loads(lines[-1], object_pairs_hook=unique_object)
    if (not isinstance(report, dict) or type(report.get("entries")) is not int
            or report["entries"] != entries or report.get("reference") is not False):
        raise ValueError(f"expected a local report for {entries} entries")
    rows = report.get("samples")
    if not isinstance(rows, list) or len(rows) != 30:
        raise ValueError("expected 30 window samples")
    for row in rows:
        if (not isinstance(row, dict) or not all(positive(row.get(k)) for k in FIELDS)
                or row["first_ms"] > row["ready_ms"]):
            raise ValueError("invalid first frame or readiness time")
    renderer = report.get("gl_renderer")
    output = report.get("output")
    if (report.get("profile") != "wayland-opengl" or "cold_child_cache" in report
            or not isinstance(renderer, str) or not renderer.strip()
            or not isinstance(output, dict) or not positive(output.get("window_dpr"))
            or any(set(row) != set(FIELDS) for row in rows)):
        raise ValueError("expected warm Wayland OpenGL measurements on a known output")
    medians = {k: median(row[k] for row in rows) for k in FIELDS}
    claimed = report.get("medians")
    if (not isinstance(claimed, dict) or not all(positive(claimed.get(k)) for k in FIELDS)
            or claimed != medians):
        raise ValueError("incorrect window medians")
    exceeded = medians["ready_ms"] > LIMIT_MS
    if report.get("exceeded") is not exceeded:
        raise ValueError("incorrect window budget verdict")
    return dict(entries=entries, medians=medians, exceeded=exceeded, gl_renderer=renderer, output=output)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("empty", type=Path)
    parser.add_argument("large", type=Path)
    args = parser.parse_args(argv)
    results = []
    for path, entries in ((args.empty, 0), (args.large, 10000)):
        try:
            with path.open("rb") as stream:
                raw = stream.read(2_000_001)
            if len(raw) > 2_000_000:
                raise ValueError("oversized timing report")
            results.append(validate(raw.decode("utf-8"), entries))
        except (OSError, ValueError, OverflowError) as error:
            parser.error(f"{path}: {error}")
    if results[0]["gl_renderer"] != results[1]["gl_renderer"]:
        parser.error("different renderers across directories")
    if results[0]["output"] != results[1]["output"]:
        parser.error("different outputs across directories")
    print(json.dumps(dict(reference=False, limit_ms=LIMIT_MS, windows=results)))
    return int(any(r["exceeded"] for r in results))


if __name__ == "__main__":
    raise SystemExit(main())
