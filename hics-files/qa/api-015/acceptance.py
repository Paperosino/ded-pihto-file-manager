#!/usr/bin/env python3
"""Prove the public session lifetimes with an external, unlinked Rust consumer."""
import json
from pathlib import Path
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]
PREFIX = """
use hics_fm_api::*;
use hics_fm_core::Uri;
use hics_fm_ops::Mutation;
use hics_fm_vfs::{WatchMode, ListOptions};
"""
ROUTES = {
    "DirSession": "manager.open_dir(uri, ListOptions::default())",
    "WatchHandle": "manager.watch(uri, WatchMode::Shallow).await",
    "JobHandle": "manager.operate(operation)",
    "SearchSession": 'manager.search(uri, "needle")',
}
LIBS = {"hics_fm_api", "hics_fm_core", "hics_fm_vfs", "hics_fm_ops"}


def consumer(name, route, borrowed):
    manager = "&'a FileManager<'a>" if borrowed else "FileManager<'static>"
    lifetime = "'a" if borrowed else "'static"
    return PREFIX + f"""
pub async fn check<'a>(manager: {manager}, uri: &Uri, operation: Mutation)
    -> Option<{name}<{lifetime}>> {{
    {route}.ok()
}}
"""


def main():
    raw = subprocess.check_output(["cargo", "check", "--locked", "--offline", "--lib",
                                   "-p", "hics-fm-api", "--message-format=json"],
                                  cwd=ROOT, text=True)
    libs = {}
    for line in raw.splitlines():
        obj = json.loads(line)
        if obj["reason"] != "compiler-artifact" or obj["target"]["name"] not in LIBS:
            continue
        libs[obj["target"]["name"]] = next(Path(f) for f in obj["filenames"] if f.endswith(".rmeta"))
    if libs.keys() != LIBS:
        raise ValueError(f"missing artifacts: {LIBS - libs.keys()}")
    deps = libs["hics_fm_api"].parent
    with tempfile.TemporaryDirectory(dir=deps.parent, prefix="handles-") as work:
        cmd = ["rustc", "--edition=2024", "--crate-type=lib", "--emit=metadata",
               "--error-format=json", "--out-dir", work, "-L", f"dependency={deps}"]
        for lib, path in libs.items():
            cmd.extend(["--extern", f"{lib}={path}"])
        for name, route in ROUTES.items():
            for borrowed in (True, False):
                result = subprocess.run([*cmd, "-"], text=True, cwd=ROOT, capture_output=True,
                                        input=consumer(name, route, borrowed))
                diagnostics = [json.loads(line) for line in result.stderr.splitlines() if line.startswith("{")]
                codes = [d["code"]["code"] for d in diagnostics if d["level"] == "error" and d.get("code")]
                if borrowed:
                    if result.returncode:
                        raise ValueError(f"{name} valid borrow rejected: {result.stderr[:800]}")
                elif not result.returncode or codes != ["E0515"]:
                    raise ValueError(f"{name} escape: {codes}, {result.stderr[:800]}")
            print(f"PASS REQ-API-015 {name}: valid borrow and rejected owner escape (E0515)")
    print(f"SUMMARY api-015: {len(ROUTES)} PASS, 0 FAIL/GAP; 1 ids covered")


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, StopIteration, subprocess.CalledProcessError) as error:
        sys.exit(f"FAIL REQ-API-015 {error}")
