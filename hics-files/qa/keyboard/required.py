"""Read-only input acceptance gate. Never rebuild or replay the two suites."""
import argparse
import hashlib
import json
from pathlib import Path
import sys

import command_effects
import keymap
import km


def check(run, run_id, app):
    with app.open("rb") as stream:
        binary = hashlib.file_digest(stream, "sha256").hexdigest()
    diagnostic = json.loads((run / "diagnostic.json").read_text(), object_pairs_hook=km.unique)
    if diagnostic["binary"] != binary:
        raise ValueError("application differs from acceptance binary")
    cases = keymap.manifest()
    for suite in ("keyboard-routes", "keyboard-extended"):
        stage = diagnostic["steps"]["script:" + suite]
        log = (run / ("script_" + suite + ".log")).read_bytes()
        if (stage["status"] != "PASS" or stage["exit"] != 0
                or hashlib.sha256(log).hexdigest() != stage["log"]):
            raise ValueError(f"{suite}: failed or changed since acceptance")
        basic = suite == "keyboard-routes"
        keymap.check_routes(cases, run / suite, basic)
        if not basic and log.decode().splitlines().count(keymap.qt_marker(cases)) != 1:
            raise ValueError("missing or duplicate Qt key map result")
        if not basic and log.decode().splitlines().count(command_effects.MARKER) != 1:
            raise ValueError("missing or duplicate command effect verification")
    km.validate(run / "km", run_id, app)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("run", type=Path)
    parser.add_argument("--run-id", required=True)
    parser.add_argument("--app", type=Path, required=True)
    args = parser.parse_args()
    try:
        check(args.run, args.run_id, args.app)
    except (ValueError, KeyError, TypeError, OSError) as exc:
        print(f"FAIL input acceptance: {exc}", file=sys.stderr)
        return 1
    print("PASS input acceptance: key map, K=15/15 M=15/15")
    return 0


if __name__ == "__main__":
    sys.exit(main())
