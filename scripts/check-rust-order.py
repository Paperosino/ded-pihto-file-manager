"""Report REQ-ENG-016 inversions with the locked Rust contracts parser."""
import argparse
import os
from pathlib import Path
import subprocess
import tomllib

ROOT = Path(__file__).resolve().parents[1]
QA = ROOT / "qa/rust-contracts"


def workspace_files():
    members = tomllib.loads((ROOT / "Cargo.toml").read_text())["workspace"]["members"]
    for member in sorted(members):
        root = ROOT / member
        if not (root / "Cargo.toml").is_file() or not (root / "src").is_dir():
            raise SystemExit(f"missing workspace member: {member}")
        for path in sorted(root.rglob("*.rs")):
            if "target" not in path.relative_to(root).parts:
                yield path.relative_to(ROOT)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--strict", action="store_true", help="exit 1 for inversions")
    parser.add_argument("files", nargs="*", type=Path, help="default: all workspace members")
    args = parser.parse_args()
    files = sorted({os.path.relpath(f.resolve(), ROOT) for f in args.files}
                   or set(map(str, workspace_files())))
    if not files:
        parser.error("no Rust files")
    result = subprocess.run(
        ["cargo", "run", "--quiet", "--offline", "--locked", "--manifest-path",
         str(QA / "Cargo.toml"), "--bin", "rust-order", "--",
         "strict" if args.strict else "report", *files],
        cwd=ROOT, check=False,
    )
    return result.returncode


if __name__ == "__main__":
    raise SystemExit(main())
