"""Private GTK and KDE inputs, and post-exit evidence for Places keyboard actions."""
from pathlib import Path
import sys
import tomllib

GTK = b"file:///work/home/middle Amber\nunsupported\n"
XBEL = (b'<xbel><bookmark href="file:///work/home/middle"><title>Duplicate</title></bookmark>'
        b'<bookmark href="file:///work/home/other"><title>Violet</title></bookmark></xbel>')
EVENTS = [
    "PASS mixed directories and numeric names",
    "PASS reversed natural order",
    "PASS places hide and return to list",
    "PASS GTK and KDE import twice with duplicates and skips",
    "PASS empty filter escape and imported label navigation",
]
INPUTS = {
    "config/gtk-3.0/bookmarks": GTK,
    "data/user-places.xbel": XBEL,
    "home/file.2": b"two",
    "home/file.10": b"ten",
    "home/zulu": b"last",
    "home/middle/check.txt": b"first target",
    "home/other/stamp.txt": b"second target",
}


def prepare(base):
    for name, data in INPUTS.items():
        path = base / name
        path.parent.mkdir(parents=True, exist_ok=True)
        with path.open("xb") as stream:
            stream.write(data)


def verify(base):
    lines = (base / "places-extended.log").read_text().splitlines()
    if [line for line in lines if line.startswith("PASS ")] != EVENTS:
        raise ValueError("missing, reordered or duplicate keyboard action")
    if any("hics-fm-qml:" in line or "Ambiguous shortcut" in line for line in lines):
        raise ValueError("QML or shortcut diagnostic")
    for name, data in INPUTS.items():
        path = base / name
        if path.is_symlink() or path.read_bytes() != data:
            raise ValueError(f"modified input {name}")
    file = base / "config/hics-fm/bookmarks.toml"
    if file.is_symlink():
        raise ValueError("redirected bookmarks")
    doc = tomllib.loads(file.read_text())
    rows = doc["bookmark"]
    if (type(doc["version"]) is not int or doc["version"] != 1 or len(rows) != 2
            or any(not isinstance(row["id"], str) or not row["id"].strip()
                   or type(row["order"]) is not int for row in rows)
            or rows[0]["id"] == rows[1]["id"] or rows[0]["order"] == rows[1]["order"]):
        raise ValueError("invalid or duplicate bookmark identities")
    actual = [(row["label"], row["uri"]) for row in sorted(rows, key=lambda row: row["order"])]
    if actual != [("Amber", "file:///work/home/middle"), ("Violet", "file:///work/home/other")]:
        raise ValueError(f"unexpected imported bookmarks {actual!r}")


if __name__ == "__main__":
    operation, root = sys.argv[1:]
    if operation == "prepare":
        prepare(Path(root))
    elif operation == "verify":
        verify(Path(root))
        print(*EVENTS, sep="\n")
    else:
        sys.exit("expected prepare or verify")
