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


def fuzz_targets(manifest, expected):
    bins = tomllib.loads(manifest.read_text())["bin"]
    names = [entry["name"] for entry in bins]
    if len(names) != len(expected) or set(names) != expected:
        raise ValueError(f"review changed fuzz targets in {manifest}")
    folder = manifest.parent / "fuzz_targets"
    sources = set(folder.glob("*.rs"))
    declared = {manifest.parent / entry["path"] for entry in bins}
    if (folder.is_symlink() or len(declared) != len(bins) or declared != sources
            or any(path.is_symlink() or not path.is_file() for path in declared)):
        raise ValueError(f"uncovered or aliased fuzz source in {manifest}")
    identities = [path.stat() for path in declared]
    if len({(st.st_dev, st.st_ino) for st in identities}) != len(bins):
        raise ValueError(f"duplicate fuzz source inode in {manifest}")
    return names


def fuzz():
    # Build once per manifest. Keep crash reproducers out of the checkout.
    with tempfile.TemporaryDirectory(prefix="major-fuzz-") as directory:
        work = Path(directory)
        for group, expected in TARGETS.items():
            manifest = Path("fuzz") / group / "Cargo.toml"
            names = fuzz_targets(manifest, expected)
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
