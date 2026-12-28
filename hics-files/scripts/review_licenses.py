"""Compare candidate notices with an unpacked installation. No legal verdict."""
import argparse
from collections import defaultdict
import hashlib
import json
from pathlib import Path
import sys

from supply_licenses import inventory
from supply_scan import FILES, licenses, read_toml, require, unique


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def review(graph, stage, fonts):
    require(stage.is_dir(), "expected an unpacked installation")
    installed = defaultdict(list)
    for path in sorted(stage.rglob("*")):
        if not path.is_symlink() and path.is_file():
            installed[digest(path)].append(path.relative_to(stage).as_posix())
    require(any("hics-fm-app" == Path(p).name for paths in installed.values() for p in paths),
            "missing staged hics-fm-app")

    def evidence(path):
        checksum = digest(path)
        return {"file": path.name, "sha256": checksum, "exact_matches": installed.get(checksum, [])}

    declarations = defaultdict(list)
    for pkg in sorted(graph["packages"], key=lambda p: p["id"]):
        root = Path(pkg["manifest_path"]).parent
        notices = [evidence(p) for p in sorted(root.iterdir())
                   if p.name.upper().startswith(("LICENSE", "LICENCE", "COPYING", "NOTICE", "COPYRIGHT"))
                   and not p.is_symlink() and p.is_file()]
        declarations[pkg["license"]].append({"id": pkg["id"], "notices": notices})
    return {"cargo_declarations": declarations,
            "fonts": [evidence(p) for p in sorted(fonts.glob("*-LICENSE"))],
            "product": evidence(FILES / "LICENSE"),
            "staged_files_by_sha256": installed}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("stage", type=Path)
    args = parser.parse_args()
    graph = json.load(sys.stdin, object_pairs_hook=unique)
    lock = read_toml(FILES / "Cargo.lock")["package"]
    inventory(graph, lock, licenses())
    report = review(graph, args.stage, FILES / "data/fonts")
    resolved = {(p["name"], p["version"], p["source"]) for p in graph["packages"]}
    report["lock_only"] = [p for p in lock if (p["name"], p["version"], p.get("source")) not in resolved]
    print(json.dumps(report, indent=2, sort_keys=True))
