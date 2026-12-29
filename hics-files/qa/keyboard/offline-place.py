"""Check the real saved favorites after each process. No network or UI access."""
from pathlib import Path
import sys
import tomllib

REMOTE = "sftp://127.0.0.1:2222/docs"
LOCAL = ("local", "Local", "file:///work/home/local")
SEED = """version = 1
[[bookmark]]
id = "local"
label = "Local"
uri = "file:///work/home/local"
icon = "folder"
order = 0
"""


def check(doc, phase, lines, previous):
    if phase not in ("pin", "offline", "remove"):
        raise ValueError("unexpected phase")
    if any("hics-fm-qml:" in line or "Ambiguous shortcut" in line or line.startswith("FAIL ")
           for line in lines):
        raise ValueError("application or keyboard error")
    if [line for line in lines if line.startswith("offline-place verified ")] != [f"offline-place verified {phase}"]:
        raise ValueError("missing or duplicate keyboard observation")
    failures = [line for line in lines if line.startswith("SFTP failure ")]
    if phase == "offline":
        if failures not in (["SFTP failure refused"], ["SFTP failure offline"], ["SFTP failure connection"]):
            raise ValueError("no explicit connection failure")
    elif failures:
        raise ValueError("unexpected connection attempt")
    rows = doc["bookmark"]
    if (type(doc["version"]) is not int or doc["version"] != 1
            or any(type(r["order"]) is not int for r in rows)
            or len({r["order"] for r in rows}) != len(rows)):
        raise ValueError("ambiguous bookmark document")
    saved = [(r["id"], r["label"], r["uri"]) for r in sorted(rows, key=lambda x: x["order"])]
    expected = [LOCAL]
    if phase != "remove":
        source = previous if phase == "offline" else doc
        ids = [r["id"] for r in source["bookmark"] if r["uri"] == REMOTE]
        if len(ids) != 1 or not ids[0] or ids[0] == LOCAL[0]:
            raise ValueError("missing unique remote favorite")
        expected.insert(0 if phase == "offline" else 1,
                        (ids[0], "renamed" if phase == "offline" else REMOTE[7:], REMOTE))
    if saved != expected:
        raise ValueError("unexpected favorites, URI, identity or order")


def run(base, phase):
    path = base / "config/hics-fm/bookmarks.toml"
    local = base / "home/local"
    if phase == "prepare":
        local.mkdir()
        (local / "sentinel").write_bytes(b"untouched\n")
        with path.open("x") as stream:
            stream.write(SEED)
        return
    if local.is_symlink() or (local / "sentinel").read_bytes() != b"untouched\n":
        raise ValueError("local file changed")
    if phase == "offline":
        with (base / "error.png").open("rb") as frame:
            if frame.read(8) != b"\x89PNG\r\n\x1a\n":
                raise ValueError("invalid error frame")
    raw = path.read_bytes()
    previous = tomllib.loads((base / "pin.toml").read_text()) if phase == "offline" else None
    check(tomllib.loads(raw.decode()), phase, (base / f"{phase}.log").read_text().splitlines(), previous)
    with (base / f"{phase}.toml").open("xb") as stream:
        stream.write(raw)


def self_test():
    seed = tomllib.loads(SEED)
    remote = dict(id="remote", uri=REMOTE, label=REMOTE[7:], order=10)
    pin = dict(version=1, bookmark=[*seed["bookmark"], remote])
    changed = dict(remote, label="renamed", order=0)
    local = dict(seed["bookmark"][0], order=10)
    offline = dict(version=1, bookmark=[local, changed])
    lines = ["SFTP failure refused", "offline-place verified offline"]
    check(pin, "pin", ["offline-place verified pin"], None)
    check(offline, "offline", lines, pin)
    check(seed, "remove", ["offline-place verified remove"], None)
    for doc, log in [(seed, lines), (offline, lines[1:]), (offline, lines * 2),
                     (offline, ["SFTP failure signIn", lines[1]]),
                     *((dict(version=1, bookmark=[local, changed | delta]), lines)
                       for delta in (dict(id="new"), dict(uri=REMOTE + "/other"), dict(order=20)))]:
        try:
            check(doc, "offline", log, pin)
        except ValueError:
            continue
        raise AssertionError("accepted corrupt evidence")
    print("PASS offline-place synthetic checks")


if __name__ == "__main__":
    if sys.argv[1:] == ["--self-test"]:
        self_test()
    else:
        run(Path(sys.argv[1]), sys.argv[2])
