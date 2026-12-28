"""Run independent QA workspaces inside major_gate's lock on a disposable VM."""
import os
from pathlib import Path
import re
import subprocess
import tempfile
import tomllib

import isolated_contracts

TARGETS = {
    "parsers": {"mime_magic", "uri", "thumbnail_png", "trashinfo", "search_query",
                "desktop", "exec", "views", "session"},
    "archive": {"archive_zip", "archive_tar", "archive_7z"},
}


def fuzz():
    # Build once per manifest. Keep crash reproducers out of the checkout.
    with tempfile.TemporaryDirectory(prefix="major-fuzz-") as directory:
        work = Path(directory)
        for group, expected in TARGETS.items():
            manifest = Path("fuzz") / group / "Cargo.toml"
            names = [entry["name"] for entry in tomllib.loads(manifest.read_text())["bin"]]
            if len(names) != len(expected) or set(names) != expected:
                raise ValueError(f"review changed fuzz targets in {manifest}")
            target = work / group
            subprocess.run(["cargo", "+nightly-2026-12-23", "build", "--release", "--locked",
                            "--offline", "--bins", "--manifest-path", manifest, "--target-dir", target],
                           check=True, timeout=1200)
            for name in names:
                subprocess.run([target / "release" / name, "-max_total_time=60"],
                               cwd=work, check=True, timeout=90)


def run():
    if os.geteuid() == 0:
        raise ValueError("unprivileged runner required")
    base = os.environ["HICS_PR_BASE"]
    if not re.fullmatch("[0-9a-f]{40}", base):
        raise ValueError("missing PR base SHA")
    app = Path(os.environ["CARGO_TARGET_DIR"]).resolve() / "debug/hics-fm-app"
    subprocess.run(["python3", "-B", "scripts/check-domain.py", "--base", base], check=True)
    subprocess.run(["python3", "-B", "scripts/rust_contracts.py", app], check=True)
    isolated_contracts.models()
    isolated_contracts.archives()
    fuzz()


if __name__ == "__main__":
    run()
