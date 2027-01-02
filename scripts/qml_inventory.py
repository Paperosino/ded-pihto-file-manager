"""Inventory Qt Quick structural debt. Ambiguous var declarations need review."""
from pathlib import Path
import argparse
import re
import subprocess
from presentation_contracts import QT, parse, objects, require


def inspect(path):
    roots = parse(path)
    source = path.read_text()
    formatted = subprocess.check_output(
        [QT/"qmlformat", "-s", str(Path(__file__).resolve().parents[1] / "qmlformat.ini"), path],
        text=True,
    )
    dynamic = [name for root in roots for obj in objects(root)
               for name, defs in obj["propertyDefs"].items() if defs[0]["typeName"] == "var"]
    return len(roots)-1, int(source != formatted), len(dynamic), len(late_required(source))


def late_required(source):
    # Conservative top-level witness, not a proof of all nine ordering rules.
    optional_seen = False
    witnesses = []
    for line in source.splitlines():
        if re.match(r"    (?:readonly )?property ", line):
            optional_seen = True
        if optional_seen and line.startswith("    required property "):
            witnesses.append(line.strip())
    return witnesses


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--source", type=Path, default=Path("qml"))
    parser.add_argument("--required-order-only", action="store_true",
                        help="check the existing top-level required-before-optional witness")
    args = parser.parse_args()
    paths = sorted(args.source.rglob("*.qml"))
    require(paths, "missing QML tree")
    if args.required_order_only:
        witnesses = [(path, declaration) for path in paths
                     for declaration in late_required(path.read_text())]
        for path, declaration in witnesses:
            print(path, declaration)
        print(f"required-order: files={len(paths)} late_required={len(witnesses)}")
        raise SystemExit(bool(witnesses))
    rows = {path: inspect(path) for path in paths}
    print("path inline format var late_required")
    for path, row in rows.items():
        if any(row):
            print(path, *row)
    print("total", len(paths), *(sum(column) for column in zip(*rows.values())))
