"""Recheck both Arabic guests from a complete nightly export on its source checkout."""
import argparse
import json
from pathlib import Path
import subprocess
import sys

import direction

SCRIPTS = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(SCRIPTS))
import nightly
import nightly_rtl


def replay(evidence, folder):
    files = nightly_rtl.unpack(evidence)
    folder.mkdir()
    for name, content in files.items():
        (folder / name).write_bytes(content)
    (folder / "manifest.json").write_text(json.dumps(evidence["manifest"]))
    # The guest launches the observer through an unchanged copy of this script.
    direction.verify(folder, SCRIPTS / "nightly_launch.py", "ar")
    return direction.approved_comparison(folder, "ar")["reference"]


def check_checkout(revision):
    root = SCRIPTS.parent
    head = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=root, text=True).strip()
    direction.require(head == revision, "nightly replay checkout does not match revision")
    changed = subprocess.check_output(
        ["git", "status", "--porcelain", "--untracked-files=all", "--",
         "scripts/visual", "scripts/nightly*.py", "scripts/supply_scan.py", "qml", "visual-baselines/rtl-ar"],
        cwd=root)
    direction.require(not changed, "modified nightly replay inputs")


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("revision", help="expected full nightly commit")
    parser.add_argument("output", type=Path)
    parser.add_argument("reports", nargs=4, type=Path)
    parser.add_argument("--require-match", action="store_true")
    parser.add_argument("--github-context", action="store_true")
    args = parser.parse_args(argv)
    check_checkout(args.revision)
    evidence = nightly.verify(args.reports, revision=args.revision, github_context=args.github_context)
    direction.require(set(evidence) == {5, 12}, "missing Arabic guests")
    args.output.mkdir()
    results = {number: replay(item, args.output / f"guest-{number:02}")
               for number, item in sorted(evidence.items())}
    print("RTL references", results)
    if args.require_match:
        direction.require(set(results.values()) == {"MATCH"}, "trusted Arabic match required for both guests")


if __name__ == "__main__":
    main()
