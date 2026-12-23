#!/usr/bin/env python3
"""REQ-UX-009: no observed outbound IP calls during ordinary product use."""
import argparse
import os
from pathlib import Path
import shutil
import shlex
from network_oracle import TRACE, CASES, controls, hits
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
parser = argparse.ArgumentParser()
parser.add_argument("--binary", type=Path, default=ROOT / "target/debug/hics-fm-app")
args = parser.parse_args()
binary = args.binary.resolve()
if not binary.is_file():
    raise SystemExit(f"binary not found: {binary}")
if shutil.which("strace") is None:
    raise SystemExit("strace is required for REQ-UX-009")
base = Path(os.environ.get("TMPDIR") or "/var/tmp")
base.mkdir(parents=True, exist_ok=True)
out = Path(tempfile.mkdtemp(prefix="hics-ux009-", dir=base))
# Each run is a real product probe under the same syscall filter. The flags cover
# startup, listing/navigation, properties, gallery thumbnails and preferences;
# the app also runs its search/index background during these sessions.
runs = {
    "nav": "HICS_FM_SMOKE_NAV=1".split(),
    "properties": "HICS_FM_SMOKE_PROPERTIES=1".split(),
    "gallery": "HICS_FM_SMOKE_GALLERY=1".split(),
    "preferences": "HICS_FM_SMOKE_PREFERENCES=1".split(),
    "recovery": "HICS_FM_SMOKE_RECOVERY=1".split(),
    "search": [],
}
if tuple(runs) != CASES:
    raise SystemExit("missing required session")
controls(out)
for name, flags in runs.items():
    wrapper = out / f"{name}.sh"
    pattern = shlex.quote(str(out / f"{name}.XXXXXX.strace"))
    log = out / f"{name}.log"
    wrapper.write_text(
        "#!/bin/sh\n"
        f'trace=$(mktemp {pattern}) || exit 1\n'
        f'exec {shlex.join(TRACE)} -o "$trace" -- {shlex.quote(str(binary))} "$@"\n'
    )
    wrapper.chmod(0o755)
    env = dict(os.environ)
    env.update({flag.split('=')[0]: flag.split('=')[1] for flag in flags})
    env["HICS_FM_UI_LANGUAGE"] = "en"
    if name == "preferences":
        command = [sys.executable, "-B", str(ROOT / "scripts/preferences-smoke.py"),
                   "--binary", str(wrapper), "--output", str(out / "preferences.png"),
                   "--language", "en"]
    elif name == "search":
        command = [sys.executable, "-B", str(ROOT / "scripts/batch-rename-smoke.py"),
                   "--binary", str(wrapper), "--output", str(out / "search"),
                   "--locale", "en", "--flow", "search", "--search-cold-only"]
    else:
        command = [sys.executable, "-B", str(ROOT / "scripts/gui-smoke.py"),
                   "--binary", str(wrapper), "--output", str(out / f"{name}.png")]
        if name == "recovery":
            # The reviewed recovery scene needs a real mutation fixture; the recovery
            # dialog itself is opened by the product smoke flag.
            env["HICS_FM_SMOKE_MKDIR"] = "1"
            command.extend(["--journal-fixture", "gui-reviewed", "--cli-binary", str(binary.with_name("hics-fm-cli"))])
    with log.open("w") as stream:
        result = subprocess.run(command, env=env, stdout=stream,
                                stderr=subprocess.STDOUT, timeout=240)
    if result.returncode:
        raise SystemExit(f"{name} smoke failed; inspect the private local log")
    traces = list(out.glob(name+".*.strace"))
    if not traces:
        raise SystemExit(f"missing trace: {name}")
    for trace in traces:
        attempts = hits(trace)
        if attempts:
            raise SystemExit(f"REQ-UX-009: outbound calls in {trace}: {attempts[:8]}")
    print(f"PASS network session: {name}")

# These diagnostic traces contain process metadata. Retain only failed runs.
shutil.rmtree(out)
