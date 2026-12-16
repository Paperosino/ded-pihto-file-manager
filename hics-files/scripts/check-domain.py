#!/usr/bin/env python3
"""Run P-01…P-12 and protect proptest's persisted counterexamples."""
import argparse
import hashlib
import os
from pathlib import Path
import re
import subprocess

ROOT = Path(__file__).resolve().parents[1]
SUITE = Path("qa/domain")
CORPUS = SUITE / "proptest-regressions"
CRASHES = Path("fuzz/regressions")
SOURCE = SUITE / "src/properties.rs"


def git(*args):
    return subprocess.check_output(["git", *args], cwd=ROOT, text=True)


def check(base, staged):
    prefix = git("rev-parse", "--show-prefix").strip()
    paths = [str(CORPUS), str(CRASHES)]
    revision = ["--cached"] if staged else []
    if git("ls-files", "--others", "--", *paths).strip() or git("diff", "--name-only", "--", *paths):
        raise SystemExit("Uncommitted regression data. Stage seeds with their regression tests.")
    if git("diff", "--no-renames", "--name-only", "--diff-filter=DMT", *revision,
           base, "--", str(CRASHES)):
        raise SystemExit("Removing or rewriting persisted fuzz cases is forbidden")
    changes = git("diff", "--no-ext-diff", "--no-renames", "-U0",
                  *revision, base, "--", str(CORPUS))
    if any(line.startswith("-cc ") for line in changes.splitlines()):
        raise SystemExit("Removing or rewriting persisted cc seeds is forbidden")
    source = git("show", ":" + prefix + str(SOURCE)) if staged else (ROOT / SOURCE).read_text()
    required = set()
    payloads = {}
    for path in git("ls-files", "-z", "--", *paths).split("\0"):
        if not path:
            continue
        blob = ":" + prefix + path
        if Path(path).is_relative_to(CRASHES):
            if not re.fullmatch(r"fuzz/regressions/[a-z0-9_-]+/[a-f0-9]{64}", path):
                raise SystemExit("Expected fuzz/regressions/<target>/<sha256>")
            if not git("ls-files", "--stage", "--", path).startswith("100644 "):
                raise SystemExit("Fuzz cases must be ordinary non-executable files")
            payload = subprocess.check_output(["git", "show", blob], cwd=ROOT)
            seed = hashlib.sha256(payload).hexdigest()
            if Path(path).name != seed:
                raise SystemExit("Fuzz case digest mismatch")
            name = "regression_" + seed[:12]
            if name in payloads:
                raise SystemExit("Duplicate fuzz regression identifier")
            payloads[name] = path
            required.add(name)
        elif path.endswith(".txt"):
            for line in git("show", blob).splitlines():
                if not line.strip() or line.lstrip().startswith("#"):
                    continue
                match = re.fullmatch(r"cc ([a-f0-9]{64})(?:\s.*)?", line)
                if not match:
                    raise SystemExit("Malformed persisted property seed")
                required.add("regression_" + match[1][:12])
    for name in sorted(required):
        test = re.search(r"(?m)^#\[test\]\s+fn " + name + r"\s*\(\s*\)\s*\{", source)
        if not test:
            raise SystemExit(f"Add an ordinary {name} test for this seed")
        body = source[test.end():].split("\n}", 1)[0].strip()
        if not body or body.startswith("}"):
            raise SystemExit(f"Empty regression: {name}")
        if name in payloads and "../../../" + payloads[name] not in body:
            raise SystemExit(f"Replay the original fuzz case in {name}")
    return required


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--base", default="HEAD")
    parser.add_argument("--staged", action="store_true")
    args = parser.parse_args()
    base = git("rev-parse", "--verify", "--end-of-options", args.base + "^{commit}").strip()
    required = check(base, args.staged)
    if args.staged:
        return
    cmd = ["cargo", "test", "--offline", "--locked", "--lib"]
    cwd = ROOT / SUITE
    names = subprocess.check_output([*cmd, "--", "--list"], cwd=cwd, text=True)
    for name in sorted(required):
        exact = f"properties::{name}"
        if f"{exact}: test" not in names.splitlines():
            raise SystemExit(f"Missing compiled regression: {exact}")
        run = subprocess.check_output([*cmd, "--", "--exact", exact], cwd=cwd, text=True)
        if "test result: ok. 1 passed; 0 failed; 0 ignored;" not in run:
            raise SystemExit(f"Regression did not run: {exact}")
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
