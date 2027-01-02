#!/usr/bin/env python3
"""Check resolved Tokio constructors in production libraries, separately from host binaries."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]
POLICY = Path(__file__).resolve().parent
FLAGS = ["--locked", "--offline"]
ENV = dict(os.environ, CLIPPY_CONF_DIR=str(POLICY))


def check_libraries(meta, flags):
    members = {p["id"] for p in meta["packages"] if p["id"] in meta["workspace_members"]
               and any("lib" in t["kind"] for t in p["targets"])}
    seen = set()
    tokio = None
    cmd = ["cargo", "clippy", *FLAGS, "--workspace", "--lib", "--no-deps",
           "--message-format=json", *flags, "--", "-Dclippy::disallowed_methods"]
    result = subprocess.run(cmd, cwd=ROOT, env=ENV, text=True, stdout=subprocess.PIPE)
    for line in result.stdout.splitlines():
        obj = json.loads(line)
        if obj["reason"] == "compiler-message" and obj["message"]["level"] == "error":
            print(obj["message"]["rendered"], file=sys.stderr)
        if obj["reason"] != "compiler-artifact" or "lib" not in obj["target"]["kind"]:
            continue
        if obj["package_id"] in members:
            seen.add(obj["package_id"])
        if obj["target"]["name"] == "tokio" and "rt-multi-thread" in obj["features"]:
            tokio = next(Path(f) for f in obj["filenames"] if f.endswith(".rmeta"))
    result.check_returncode()
    if not tokio or not members or seen != members:
        raise ValueError(f"incomplete library or runtime metadata: {members - seen}")
    return tokio, len(seen)


def controls(tokio):
    # Compile an external consumer with aliases to distinguish resolved methods
    # from a source-text grep. Reject a missing dependency or unrelated error.
    cases = [
        ("fn ok(_: &tokio::runtime::Handle) {}", 0),
        ("fn bad() { let _ = R::new(); }", 1),
        ("fn bad() { let _ = B::new_current_thread(); }", 1),
        ("fn bad() { let _ = B::new_multi_thread(); }", 1),
        ("fn bad(b: &mut B) { let _ = b.build(); }", 1),
    ]
    with tempfile.TemporaryDirectory(dir=tokio.parent.parent) as tmp:
        cmd = ["clippy-driver", "--edition=2024", "--crate-type=lib", "--emit=metadata",
               "--out-dir", tmp, "--extern", f"tokio={tokio}", "-L", f"dependency={tokio.parent}",
               "-Dclippy::disallowed_methods", "--error-format=json", "-"]
        for code, expected in cases:
            source = "use tokio::runtime::{Runtime as R, Builder as B};\n" + code
            run = subprocess.run(cmd, cwd=ROOT, env=ENV, input=source, text=True, capture_output=True)
            errors = [json.loads(line) for line in run.stderr.splitlines() if line.startswith("{")]
            codes = [x["code"]["code"] for x in errors if x.get("code") and x["level"] == "error"]
            if bool(run.returncode) != bool(expected) or codes != ["clippy::disallowed_methods"] * expected:
                raise ValueError(f"control {code}: rc={run.returncode}, codes={codes}, {run.stderr[-480:]}")


def main():
    meta = json.loads(subprocess.check_output(
        ["cargo", "metadata", *FLAGS, "--no-deps", "--format-version=1"], cwd=ROOT))
    for mode, flags in (("default", []), ("all", ["--all-features"])):
        tokio, count = check_libraries(meta, flags)
        controls(tokio)
        print(f"PASS REQ-API-010 {mode}: {count} libraries, 4 rejected constructors and one allowed handle")
    print("SUMMARY api-010: 2 PASS, 0 FAIL/GAP; 1 ids covered")


if __name__ == "__main__":
    try:
        main()
    except (ValueError, OSError, StopIteration, subprocess.CalledProcessError) as error:
        sys.exit(f"FAIL REQ-API-010 {error}")
