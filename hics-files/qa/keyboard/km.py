#!/usr/bin/env python3
"""Validate a complete AT-SPI2 run for REQ-TEST-082, §9.2. See km.md."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import sys


sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "tests/ui"))
from hicsatspi.identity import check_launch, suite_for
from hicsatspi.contract import GESTURES, validate as validate_live

IDS = {f"{suite}-{n:02}" for suite in "KM" for n in range(1, 16)}


def unique(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError(f"duplicate JSON key {key!r}")
        result[key] = value
    return result


def compare(actual, expected):
    # JSON equality with strict types (Python considers 1 == True).
    if type(actual) is not dict or actual.keys() != expected.keys():
        raise ValueError(f"expected exactly {sorted(expected)}")
    for field, value in expected.items():
        if json.dumps(actual[field]) != json.dumps(value):
            raise ValueError(f"unexpected {field}")


def check(path, case, run_id, digest):
    if path.is_symlink() or not path.is_file() or path.stat().st_nlink != 1:
        raise ValueError("expected an independent regular file")
    data = json.loads(path.read_text(encoding="utf-8"), object_pairs_hook=unique)
    if type(data) is not dict or type(data.get("observed")) is not dict:
        raise ValueError("missing observations")
    observed = data.pop("observed")
    suite = suite_for(case)
    reference = path.parent.parent / (suite + ".launch.json")
    if reference.is_symlink() or not reference.is_file() or reference.stat().st_nlink != 1:
        raise ValueError("expected an independent launch record")
    launch = json.loads(reference.read_text(encoding="utf-8"), object_pairs_hook=unique)
    check_launch(launch, data.pop("window", None), suite, run_id, digest)
    events = data.pop("events", None)
    compare(data, dict(case=case, run_id=run_id, app_sha256=digest, backend="AT-SPI2",
                       fixture="virtual-rows"))
    if type(events) is not list:
        raise ValueError("missing seat events")
    validate_live(case, events, observed)


def validate(directory, run_id, app):
    if GESTURES.keys() != IDS:
        raise ValueError("incomplete §9.2 contract")
    if not re.fullmatch(r"[a-zA-Z0-9][a-zA-Z0-9._-]{0,127}", run_id):
        raise ValueError("invalid run ID")
    if app.name != "hics-fm-app" or not app.is_file() or not os.access(app, os.X_OK) or not app.stat().st_size:
        raise ValueError("expected executable hics-fm-app")
    if directory.is_symlink():
        raise ValueError("results directory must not be a symlink")
    actual = {p.name for p in directory.iterdir()}
    expected = {f"{case}.json" for case in IDS}
    errors = []
    if actual != expected:
        errors.append(f"missing={sorted(expected - actual)} unexpected={sorted(actual - expected)}")
    with app.open("rb") as stream:
        digest = hashlib.file_digest(stream, "sha256").hexdigest()
    for case in sorted(IDS):
        if f"{case}.json" not in actual:
            continue
        try:
            check(directory / f"{case}.json", case, run_id, digest)
        except (ValueError, OSError, RecursionError, KeyError, TypeError, AttributeError) as error:
            errors.append(f"{case}: {error}")
    if errors:
        raise ValueError("; ".join(errors))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    parser.add_argument("--run-id", required=True)
    parser.add_argument("--app", type=Path, required=True)
    args = parser.parse_args()
    try:
        validate(args.directory, args.run_id, args.app)
    except (ValueError, OSError) as error:
        print(f"FAIL REQ-TEST-082 {error}", file=sys.stderr)
        return 1
    print("PASS REQ-TEST-082 K=15/15 M=15/15 result validation")
    return 0


if __name__ == "__main__":
    sys.exit(main())
