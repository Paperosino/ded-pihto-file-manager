"""Private Places fixture and post-exit checks for REQ-KBD-131 §8.2.2."""
from pathlib import Path
import sys
import tomllib

EVENTS = {
    "edit": "PASS bookmarks cancel rename reorder collapse",
    "reopen": "PASS bookmarks restore expand delete navigate focus",
}


def run(base, phase):
    config = base / "edit/config/hics-fm"
    path = config / "bookmarks.toml"
    if phase == "prepare":
        with path.open("x") as stream:
            stream.write('version = 1\n')
            for order, name in enumerate(("child", "second")):
                stream.write(f'''[[bookmark]]
id = "{name}"
uri = "file:///work/home/{name}"
label = "{name}"
icon = "folder"
order = {order}
''')
        return
    log = (base / f"{phase}.log").read_text().splitlines()
    if [line for line in log if line.startswith("PASS ")] != [EVENTS[phase]]:
        raise ValueError(f"{phase}: incomplete or duplicate observation")
    state = (config / "places-sections").read_bytes()
    if state != bytes([1, 2 if phase == "edit" else 0]):
        raise ValueError(f"{phase}: incorrect section state {state!r}")
    doc = tomllib.loads(path.read_text())
    rows = doc["bookmark"]
    if (type(doc["version"]) is not int or doc["version"] != 1
            or any(type(row["order"]) is not int for row in rows)
            or len({row["order"] for row in rows}) != len(rows)):
        raise ValueError("invalid bookmark version or ambiguous order")
    expected = [("second", "renamed", "file:///work/home/second")]
    if phase == "edit":
        expected.append(("child", "child", "file:///work/home/child"))
    actual = [(row["id"], row["label"], row["uri"]) for row in sorted(rows, key=lambda row: row["order"])]
    if actual != expected:
        raise ValueError(f"{phase}: unexpected saved bookmarks {actual!r}")
    for file, text in (("child/nested.txt", "nested\n"), ("second/other.txt", "second\n")):
        if (base / "home" / file).read_bytes() != text.encode():
            raise ValueError(f"{phase}: changed bookmark target {file}")
    print(EVENTS[phase])


if __name__ == "__main__":
    run(Path(sys.argv[1]), sys.argv[2])
