"""Inventory Qt Quick structural debt. Ambiguous var declarations need review."""
from pathlib import Path
import re
import subprocess
from presentation_contracts import QT, parse, objects, require


def inspect(path):
    roots = parse(path)
    source = path.read_text()
    formatted = subprocess.check_output([QT/"qmlformat", "-w", "4", path], text=True)
    dynamic = [name for root in roots for obj in objects(root)
               for name, defs in obj["propertyDefs"].items() if defs[0]["typeName"] == "var"]
    # A conservative witness of ordering violations, not a proof of all nine rules.
    optional_seen = False
    late_required = []
    for line in source.splitlines():
        if re.match(r"    (?:readonly )?property ", line):
            optional_seen = True
        if optional_seen and line.startswith("    required property "):
            late_required.append(line.strip())
    return len(roots)-1, int(source != formatted), len(dynamic), len(late_required)


if __name__ == "__main__":
    paths = sorted(Path("qml").rglob("*.qml"))
    require(paths, "missing QML tree")
    rows = {path: inspect(path) for path in paths}
    print("path inline format var late_required")
    for path, row in rows.items():
        if any(row):
            print(path, *row)
    print("total", len(paths), *(sum(column) for column in zip(*rows.values())))
