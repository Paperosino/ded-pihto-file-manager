"""Check APP observations against independent bookmark/section fixtures."""
from pathlib import Path
import re
import runpy
import sys
import tomllib

SOURCE = runpy.run_path(str(Path(__file__).resolve().parents[1] / "keyboard/places-extended.py"))
OLD = b'''version = 1
owner = "fixture"
[[bookmark]]
id = "stable"
uri = "file:///work/home/original"
label = "Kept"
icon = "folder"
order = 10
extra = 7
'''
ADDED = {
    "import": [("Amber", "/middle"), ("Violet", "/other")],
    "pin": [("home", "")],
    "editor": [("draft", "")],
    "section": [],
}


def prepare(base):
    SOURCE["prepare"](base)
    (base / "home/original").mkdir()
    for name, data in [("bookmarks.toml", OLD), ("places-sections", bytes([1, 0]))]:
        with (base / "config/hics-fm" / name).open("xb") as stream:
            stream.write(data)


def evidence(lines, op, route):
    events = [line for line in lines if line.startswith(("UX003 ", "PASS "))]
    if len(events) != 2 or any("hics-fm-qml:" in line or "Ambiguous shortcut" in line
                               or line.startswith("FAIL ") for line in lines):
        raise ValueError("missing, duplicate or invalid probe events")
    frame = re.fullmatch(rf"UX003 places-{op} {route} ready_ns=(\d+) frame_ns=(\d+)", events[0])
    stop = re.fullmatch(rf"PASS places {op} {route} held_ns=(\d+) stages=2 cancel and retry", events[1])
    if not frame or not stop or not (0 < int(frame[1]) <= int(frame[2]) <= 200_000_000 < int(stop[1])):
        raise ValueError(f"invalid route or deadline {events}")
    return events


def verify_summary(lines):
    """Validate an entire stage log, including order and uniqueness across processes."""
    records = [line for line in lines if line.startswith(("UX003 ", "PASS "))]
    if (len(records) != 17 or records[-1] != "PASS UX003 places-progress 8/8"
            or records[-1] != lines[-1]):
        raise ValueError("incomplete PLACES stage")
    for op in ADDED:
        for route in ("button", "escape"):
            evidence(records[:2], op, route)
            del records[:2]


def document(raw, op):
    doc = tomllib.loads(raw.decode())
    original = tomllib.loads(OLD.decode())
    rows = doc.pop("bookmark")
    if (rows[:1] != original.pop("bookmark") or doc != original or type(doc["version"]) is not int
            or len(rows) != len(ADDED[op]) + 1 or (op == "section" and raw != OLD)):
        raise ValueError("old row, document or retry count")
    ids = {"stable"}
    for i, (label, suffix) in enumerate(ADDED[op], 1):
        row = rows[i]
        key = row["id"]
        if (not isinstance(key, str) or not key.strip() or key in ids or row["label"] != label
                or row["uri"] != "file:///work/home" + suffix or row["icon"] != "folder"
                or type(row["order"]) is not int or row["order"] != 10 + i * 10):
            raise ValueError("retry content, identity or order")
        ids.add(key)


def verify(base, op, route):
    events = evidence((base / "probe.log").read_text().splitlines(), op, route)
    config = base / "config/hics-fm"
    expected = {**SOURCE["INPUTS"], "cancelled.toml": OLD, "cancelled.sections": bytes([1, 0]),
                "config/hics-fm/places-sections": bytes([1, 2 if op == "section" else 0])}
    for path, data in expected.items():
        target = base / path
        if target.is_symlink() or target.read_bytes() != data:
            raise ValueError(f"modified or redirected {path}")
    for image in ("progress.png", "stopping.png"):
        if not (base / image).read_bytes().startswith(b"\x89PNG\r\n\x1a\n"):
            raise ValueError(image)
    marks = config / "bookmarks.toml"
    if marks.is_symlink() or any(config.glob(".hics-pending-*")):
        raise ValueError("leaked stage or redirected target")
    document(marks.read_bytes(), op)
    print(*events, sep="\n")


if __name__ == "__main__":
    action, root, operation, method = sys.argv[1:]
    if operation not in ADDED or method not in ("button", "escape"):
        sys.exit("invalid operation or route")
    if action == "prepare":
        prepare(Path(root))
    elif action == "verify":
        verify(Path(root), operation, method)
    else:
        sys.exit("expected prepare or verify")
