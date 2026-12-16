#!/usr/bin/env python3
"""Run P-01…P-12 and protect proptest's persisted counterexamples."""
import argparse
import os
from pathlib import Path
import re
import subprocess

ROOT = Path(__file__).resolve().parents[1]
SUITE = Path("qa/domain")
CORPUS = SUITE / "proptest-regressions"
SOURCE = SUITE / "src/properties.rs"


def git(*args):
    return subprocess.check_output(["git", *args], cwd=ROOT, text=True)


def check(base, staged):
    prefix = git("rev-parse", "--show-prefix").strip()
    changes = git("diff", "--no-ext-diff", "--no-renames", "-U0",
                  *(["--cached"] if staged else []), base, "--", str(CORPUS))
    if git("ls-files", "--others", "--", str(CORPUS)).strip() or git("diff", "--name-only", "--", str(CORPUS)):
        raise SystemExit("Uncommitted regression data. Stage seeds with their regression tests.")
    source = git("show", ":" + prefix + str(SOURCE)) if staged else (ROOT / SOURCE).read_text()
    for line in changes.splitlines():
        if line.startswith("-cc "):
            raise SystemExit("Removing or rewriting persisted cc seeds is forbidden")
        if line.startswith("+cc "):
            seed = line.split()[1]
            if not re.fullmatch("[a-f0-9]{64}", seed) or not re.search(
                r"#\[test\]\s+fn regression_" + seed[:12] + r"\s*\(", source
            ):
                raise SystemExit(f"Add an ordinary regression_{seed[:12]} test for this seed")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--base", default="HEAD")
    parser.add_argument("--staged", action="store_true")
    args = parser.parse_args()
    base = git("rev-parse", "--verify", "--end-of-options", args.base + "^{commit}").strip()
    check(base, args.staged)
    if args.staged:
        return
    cmd = ["cargo", "test", "--offline", "--locked", "--lib"]
    cwd = ROOT / SUITE
    names = subprocess.check_output([*cmd, "--", "--list"], cwd=cwd, text=True)
    found = re.findall(r"^properties::(p_\d+): test$", names, re.M)
    if sorted(found) != [f"p_{i:02}" for i in range(1, 13)]:
        raise SystemExit(f"Missing or duplicate property IDs: {found}")
    if int(os.environ.get("HICS_PROPTEST_CASES", "2048")) < 2048:
        raise SystemExit("Acceptance needs at least 2048 cases per property")
    try:
        subprocess.run(cmd, check=True, cwd=cwd)
    finally:
        check(base, False)


if __name__ == "__main__":
    main()
