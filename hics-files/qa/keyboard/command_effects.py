"""Verify artifacts produced by keyboard-only actions in the private profile."""
import json
from pathlib import Path
import re
import subprocess
import sys
import tarfile
import tomllib
import xml.etree.ElementTree as ET

from km import unique

EVENTS = [
    "PASS settings theme and compact rows",
    "PASS keys export cancel reset import PDF focus",
    "PASS archive TAR selection confirmation focus",
    "PASS trash cancel confirm purge focus",
]
MARKER = "PASS keyboard effects 10 77 120 121 123 124 125 126"
SOURCE = b"keyboard-only source\n"
BINDINGS = {"fullscreen": ["Ctrl+Shift+Y"]}


def sheet_layout(xml):
    # Poppler at 3x reports thirds of a point. Check rendered runs, not unused fonts.
    page, = ET.fromstring(xml).findall("page")
    width, height = int(page.get("width")), int(page.get("height"))
    fonts = {f.get("id"): int(f.get("size")) for f in page.findall("fontspec")}
    columns = set()
    for run in page.findall("text"):
        if not "".join(run.itertext()).strip():
            continue
        x, y, w, h = (int(run.get(k)) for k in ("left", "top", "width", "height"))
        right = x >= width / 2
        if (fonts.get(run.get("font"), 0) < 27 or min(x, y) < 0 or min(w, h) <= 0
                or x + w > (width if right else width / 2) or y + h > height):
            raise ValueError("shortcut sheet font or column overflow")
        columns.add(right)
    if len(columns) != 2:
        raise ValueError("shortcut sheet requires both columns")


def verify(base):
    log = (base / "preview.log").read_text().splitlines()
    if [line for line in log if line.startswith("PASS ")] != EVENTS:
        raise ValueError("missing, reordered or duplicate keyboard effects")
    config = base / "config/hics-fm"
    data = tomllib.loads((config / "config.toml").read_text())
    theme = data["a11y"]["theme_mode"]
    density = data["a11y"].get("density")
    if (type(theme) is not int or theme != 1 or type(density) is not int or density != 1
            or "compact_rows" in data["a11y"]):
        raise ValueError("appearance settings did not persist")
    keys = data["kbd"]
    if keys["scheme"] != "dolphin" or keys["bindings"] != BINDINGS or keys.get("disabled"):
        raise ValueError("shortcut import did not restore the custom profile")
    exported = json.loads((config / "shortcuts.json").read_text(), object_pairs_hook=unique)
    if (exported != dict(version=1, scheme="dolphin", bindings=BINDINGS)
            or type(exported["version"]) is not int):
        raise ValueError("unexpected exported shortcuts")
    home = base / "home"
    if (home / "source.txt").read_bytes() != SOURCE:
        raise ValueError("source changed")
    with tarfile.open(home / "source.txt.tar", "r:") as archive:
        entry, = archive.getmembers()
        if (not entry.isfile() or entry.name != "source.txt" or entry.size != len(SOURCE)
                or archive.extractfile(entry).read() != SOURCE):
            raise ValueError("wrong TAR contents")
    for folder in ("files", "info"):
        if any((base / "data/Trash" / folder).iterdir()):
            raise ValueError("trash objects or metadata remain")
    pdf = config / "shortcuts.pdf"
    info = subprocess.check_output(["/usr/bin/pdfinfo", pdf], env={"LC_ALL": "C"},
                                   text=True, timeout=5)
    text = subprocess.check_output(["/usr/bin/pdftotext", pdf, "-"], text=True, timeout=5)
    sheet_layout(subprocess.check_output(
        ["/usr/bin/pdftohtml", "-xml", "-i", "-zoom", "3", "-stdout", pdf], timeout=5))
    if (not re.search(r"^Pages:\s+1\s*$", info, re.M)
            or not re.search(r"^Page size: +[0-9.]+ x [0-9.]+ pts \(A4\) *$", info, re.M)
            or not {"Ctrl+Shift+Y", "Ctrl+Alt+E", "Ctrl+F1", "Alt+Down"} <= set(text.split())):
        raise ValueError("shortcut sheet lacks the restored binding or menu shortcuts")


if __name__ == "__main__":
    verify(Path(sys.argv[1]))
    print(MARKER)
