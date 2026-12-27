#!/usr/bin/env bash
# REQ-ENG-003. The architecture may include future crates, but every current one must be listed.
set -euo pipefail
cd "$(dirname "$0")/.."
python3 -B - "$@" <<'PY'
from pathlib import Path
import subprocess
import sys
import tomllib

docs = ("docs/spec/ARCH-SKELETON.md", "docs/spec/04-architecture.md")
def read(file):
    return tomllib.loads(Path(file).read_text())

workspace = read("Cargo.toml")["workspace"]
if "fuzz" not in workspace["exclude"] or "fuzz" in workspace["members"]:
    raise SystemExit("fuzz must build separately")
skeleton = Path(docs[0]).read_text().split("## A.")[1].split("## B.")[0]
architecture = Path(docs[1]).read_text().split("### 3.3.")[1].split("### 3.4.")[0]
for member in [*workspace["members"], "fuzz"]:
    name = read(Path(member) / "Cargo.toml")["package"]["name"]
    if name not in skeleton or f"| `{name}` |" not in architecture:
        raise SystemExit(f"missing architecture entry for {name}")

if "--staged" in sys.argv:
    def changed(*flags):
        return set(subprocess.check_output(
            ["git", "diff", "--cached", "--relative", "--name-only", *flags, "--", "."],
            text=True).splitlines())
    if any(p.endswith("/Cargo.toml") and p.startswith(("crates/", "fuzz/"))
           for p in changed("--diff-filter=A")) and not set(docs) <= changed():
        raise SystemExit("new crate requires both architecture files in the staged diff")
print("PASS architecture inventory and isolated corpus package")
PY
python3 -B scripts/dependency_graph.py
