#!/usr/bin/env python3
"""Acceptance probe for the REQ-ENG-016 element order check.

REQ-ENG-016 is a SHOULD rule: a module starts with ``//!`` documentation,
then ``use`` items, ``const``/``static``, types and traits, ``impl`` blocks,
free functions and finally ``#[cfg(test)] mod tests``. The probe verifies the
syntax-based checker itself: positive and negative parser tests, strict/report
exit codes on real fixture files, and a deterministic inventory of the
workspace. The current workspace has no exceptions. Fail on any new inversion
until the corresponding order or explicitly reviewed exception is resolved.
"""
from __future__ import annotations

import os
from pathlib import Path
import subprocess
import sys
import tempfile
import tomllib

ROOT = Path(__file__).resolve().parents[2]
MANIFEST = ROOT / "qa/rust-contracts/Cargo.toml"


def workspace_files() -> list[str]:
    members = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))["workspace"]["members"]
    files = []
    for member in sorted(members):
        root = ROOT / member
        if not (root / "Cargo.toml").is_file() or not (root / "src").is_dir():
            raise SystemExit(f"missing workspace member: {member}")
        for path in sorted(root.rglob("*.rs")):
            if "target" not in path.relative_to(root).parts:
                files.append(str(path.relative_to(ROOT)))
    return files


def run(args: list[str], **kwargs) -> subprocess.CompletedProcess:
    return subprocess.run(args, cwd=ROOT, text=True, capture_output=True, **kwargs)


def cargo(*args: str) -> list[str]:
    return ["cargo", "run", "--quiet", "--offline", "--locked",
            "--manifest-path", str(MANIFEST), "--bin", "rust-order", "--", *args]


def scratch() -> Path:
    base = os.environ.get("TMPDIR") or "/var/tmp/dpfm"
    Path(base).mkdir(parents=True, exist_ok=True)
    return Path(tempfile.mkdtemp(prefix="eng016-", dir=base))


def main() -> int:
    results: list[tuple[bool, str]] = []
    passed = 0
    failed = 0

    test = run(["cargo", "test", "--quiet", "--locked", "--offline",
                "--manifest-path", str(MANIFEST), "--bin", "rust-order"])
    ok = test.returncode == 0
    results.append((ok, "parser self-tests" if ok else
                    f"parser self-tests: {test.stderr.strip()[-200:]}"))

    sample = scratch()
    try:
        good = sample / "good.rs"
        good.write_text(
            "//! Module documentation.\n"
            "use std::fmt;\n"
            "const LIMIT: usize = 4;\n"
            "struct Item;\n"
            "enum Mode { A }\n"
            "impl Item { fn show(&self) {} }\n"
            "fn helper() {}\n"
            "#[cfg(test)] mod tests { #[test] fn ok() {} }\n",
            encoding="utf-8")
        bad = sample / "bad.rs"
        bad.write_text(
            "fn late() {}\n"
            "use std::fmt;\n"
            "struct After;\n"
            "impl After { fn method(&self) {} }\n"
            "const C: usize = 1;\n",
            encoding="utf-8")
        clean = run(cargo("strict", str(good)))
        dirty = run(cargo("strict", str(bad)))
        report = run(cargo("report", str(bad)))
        ok = (clean.returncode == 0 and dirty.returncode == 1
              and "inversions=0" in clean.stdout
              and "inversions=2" in dirty.stdout
              and report.returncode == 0 and "affected=1" in report.stdout
              and "Value after Impl" in report.stdout)
        results.append((ok, "strict and report exit codes on ordered and inverted fixtures"
                        if ok else
                        f"fixture mismatch clean={clean.returncode}/{clean.stdout.strip()} "
                        f"dirty={dirty.returncode}/{dirty.stdout.strip()}"))
    finally:
        for path in sample.iterdir():
            path.unlink()
        sample.rmdir()

    files = workspace_files()
    inventory = run(cargo("strict", *files))
    summary = inventory.stdout.splitlines()[-1] if inventory.stdout.splitlines() else ""
    ok = inventory.returncode == 0 and summary.startswith("files=")
    if ok:
        fields = dict(item.split("=", 1) for item in summary.split() if "=" in item)
        ok = (int(fields["files"]) == len(files)
              and int(fields["classified"]) > 0
              and int(fields["affected"]) == 0 and int(fields["inversions"]) == 0)
    results.append((ok, f"workspace inventory {summary}" if ok else
                    f"workspace inventory failed: {summary} {inventory.stderr.strip()[-200:]}"))

    for ok, detail in results:
        if ok:
            passed += 1
            print(f"PASS REQ-ENG-016 {detail}")
        else:
            failed += 1
            print(f"FAIL REQ-ENG-016 {detail}")
    if ok and summary:
        print(f"MEASURE eng-016 {summary} (strict workspace inventory)")
    print(f"SUMMARY eng-016: {passed} PASS, {failed} FAIL/GAP; 1 ids covered")
    return int(bool(failed))


if __name__ == "__main__":
    sys.exit(main())
