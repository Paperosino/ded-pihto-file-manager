#!/usr/bin/env bash
# Validate effective Cargo metadata as well as the inheritance declarations.
set -euo pipefail
cd "$(dirname "$0")/.."
python3 -B - <<'PY'
import json
from pathlib import Path
import subprocess
import tomllib

shared = tomllib.loads(Path("Cargo.toml").read_text())["workspace"]["package"]
fields = ("edition", "version", "rust-version", "license", "repository")
if shared.get("edition") != "2024" or not all(shared.get(f) for f in fields):
    raise SystemExit("incomplete workspace.package or unexpected edition")
metadata = json.loads(subprocess.check_output(
    ["cargo", "metadata", "--no-deps", "--format-version", "1", "--locked", "--offline"]))
members = set(metadata["workspace_members"])
for package in metadata["packages"]:
    if package["id"] not in members:
        continue
    manifest = tomllib.loads(Path(package["manifest_path"]).read_text())["package"]
    for field in fields:
        if manifest.get(field) != {"workspace": True} or package[field.replace("-", "_")] != shared[field]:
            raise SystemExit(f'{package["name"]}: inconsistent or local {field}')
    members.remove(package["id"])
if members or not metadata["workspace_members"]:
    raise SystemExit("incomplete workspace inventory")
print("PASS workspace inheritance and resolved metadata", len(metadata["workspace_members"]))
PY
