"""Audit warm startup reports. Filesystem, display and host still need external evidence."""
import argparse
from itertools import product
import json
from pathlib import Path
import re
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "scripts"))
from view_perf_oracle import validate_warm

SERIES = tuple(product(("ext4", "btrfs"), ("1920x1080", "2560x1440"), (1, 1.25, 1.5)))


def unique(pairs):
    data = dict(pairs)
    if len(data) != len(pairs):
        raise ValueError("duplicate JSON field")
    return data


def audit(directory, digest, *, perf177_revision=None):
    combined = {dpr: [] for _, _, dpr in SERIES}
    seen = set()
    result = {}
    for fs, display, dpr in SERIES:
        name = f"{fs}-{display}-{dpr}.json"
        with (directory / name).open("rb") as stream:
            data = stream.read(2_000_001)
        if len(data) > 2_000_000:
            raise ValueError(f"{name}: oversized timing report")
        try:
            report = json.loads(data, object_pairs_hook=unique)
            if perf177_revision is not None:
                # Bind each result to its own case before checking the entire quartet.
                output = report["output"]
                size = tuple(round(output[k] * output["scale"]) for k in ("width", "height"))
                if report["environment"]["fs"] != fs or display != "%dx%d" % size:
                    raise ValueError("filename does not match measured filesystem/display")
                combined[dpr].append(report)
                report = report["tabs"]
            validate_warm(report)
            if (report["quick"] or report["binary_sha256"] != digest
                    or report["profile"] != "wayland-opengl"):
                raise ValueError("need a full OpenGL run of the prepared binary")
            first = report["samples"][0]
            if (first["window_dpr"] != dpr or not re.fullmatch(r"6\.9\.\d+", first["qt_version"])
                    or not re.fullmatch(r"NVIDIA GeForce RTX 3080(?:/.*)?", first["gl_renderer"])):
                raise ValueError("unexpected DPR, Qt version or renderer")
            for row in report["samples"]:
                observation = (row["exec_ns"], row["first_swap_ns"], row["exit_observed_ns"])
                if observation in seen:
                    raise ValueError("reused measurement")
                seen.add(observation)
            result[name] = {key: report["values"][key] for key in ("startup_ms", "interactive_ms")}
        except (ValueError, KeyError, TypeError) as error:
            raise ValueError(f"{name}: {error}") from error
    if perf177_revision is not None:
        from verify_perf177 import verify

        for dpr, reports in combined.items():
            # A missed window budget does not invalidate the startup timestamps.
            verify(reports, perf177_revision, digest, dpr)
    return result


def over_budget(values):
    return any(v > 400 for pair in values.values() for v in pair.values())


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    parser.add_argument("binary_sha256")
    parser.add_argument("--perf177-revision", help="read combined PERF-177 reports from this full Git SHA")
    args = parser.parse_args()
    values = audit(args.directory, args.binary_sha256, perf177_revision=args.perf177_revision)
    print(json.dumps({"reference_verified": False, "medians_ms": values}, indent=2))
    sys.exit(int(over_budget(values)))
