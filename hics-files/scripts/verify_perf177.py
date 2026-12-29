"""Audit four saved warm reports offline. Hardware attestation remains external."""
import argparse
import json
from pathlib import Path
import re

from perf177 import compare
from view_perf_oracle import positive


def verify(reports, revision, binary_sha256, expected_dpr=None):
    if not re.fullmatch("[0-9a-f]{40}", revision) or not re.fullmatch("[0-9a-f]{64}", binary_sha256):
        raise ValueError("expected full Git revision and executable SHA-256")
    missing = {(fs, width, height) for fs in ("ext4", "btrfs")
               for width, height in ((1920, 1080), (2560, 1440))}
    results = {}
    runner = None
    for report in reports:
        env = report["environment"]
        if (report["requirement"] != "REQ-PERF-177" or report["reference"] is not False
                or env["dirty"] is not False or env["sha"] != revision
                or env["binary_sha256"] != binary_sha256
                or report["tabs"]["binary_sha256"] != binary_sha256):
            raise ValueError("wrong requirement, revision or binary")
        identity = tuple(env[k] for k in ("kernel", "rust", "qt", "cpu")) + (report["gl_renderer"],)
        if not all(isinstance(s, str) and s.strip() for s in (*identity, env["disk"])):
            raise ValueError("missing runner metadata")
        if runner is not None and runner != identity:
            raise ValueError("inconsistent runner")
        runner = identity
        output = report["output"]
        if (output["qt"] != env["qt"] or not positive(output["hz"]) or round(output["hz"]) != 60
                or not positive(output["scale"])
                or not all(type(output[k]) is int and output[k] > 0 for k in ("width", "height"))):
            raise ValueError("wrong Qt version or screen mode")
        if expected_dpr is None:
            expected_dpr = output.get("window_dpr")
        if not positive(expected_dpr) or output.get("window_dpr") != expected_dpr:
            raise ValueError("unexpected or inconsistent window DPR")
        width, height = (round(output[k] * output["scale"]) for k in ("width", "height"))
        key = env["fs"], width, height
        if key not in missing:
            raise ValueError(f"duplicate or unexpected fixture: {key}")
        missing.remove(key)
        windows, tabs = report["windows"], report["tabs"]
        summary = compare(windows, tabs)
        if any(report[k] != value for k, value in summary.items()):
            raise ValueError("stored summary differs from raw samples")
        case = f"{env['fs']}-{width}x{height}"
        results[case] = {}
        for window in windows:
            n = window["entries"]
            for route, times in (
                (f"window_{n}", [r["ready_ms"] for r in window["samples"]]),
                (f"tab_{n}", [r["response_ms"] - r["input_ms"] for r in tabs["samples"]
                              if r["rows"] == n and not r["navigation"]]),
            ):
                # Independently recover the two central ranks and the 29th order statistic.
                ranked = sorted(round(t * 1_000_000) for t in times)
                if len(ranked) != 30 or ranked[0] <= 0:
                    raise ValueError("missing samples or timestamps")
                row = summary["results"][route]
                if (abs(row["median_ms"] * 2_000_000 - sum(ranked[14:16])) > .001
                        or abs(row["p95_ms"] * 1_000_000 - ranked[28]) > .001):
                    raise ValueError("incorrect timing ranks")
                results[case][route] = dict(**row, max_ms=ranked[-1] / 1_000_000,
                                            over_120=sum(t > 120_000_000 for t in ranked))
    if missing:
        raise ValueError(f"missing fixtures: {sorted(missing)}")
    return results


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--revision", required=True)
    parser.add_argument("--binary-sha256", required=True)
    parser.add_argument("--window-dpr", type=float, help="require this surface scale in all four cases")
    parser.add_argument("reports", type=Path, nargs=4)
    args = parser.parse_args()
    reports = []
    for path in args.reports:
        with path.open("rb") as stream:
            raw = stream.read(2_000_001)
        if len(raw) > 2_000_000:
            parser.error("oversized timing report")
        reports.append(json.loads(raw))
    result = verify(reports, args.revision, args.binary_sha256, args.window_dpr)
    print(json.dumps(dict(reference=False, window_dpr=reports[0]["output"]["window_dpr"], cases=result)))
    if any(row["over_120"] for case in result.values() for row in case.values()):
        raise SystemExit(1)


if __name__ == "__main__":
    main()
