"""Independent check of the public journal export and disposable home."""
import json
from pathlib import Path
import sys


def verify(work):
    home = work / "home"
    if list(home.iterdir()) != [home / "neighbor"] or (home / "neighbor").is_symlink():
        raise ValueError("unexpected changes in home")
    report = json.loads((work / "after.json").read_bytes())
    rows = report["operations"]
    if report["torn_tail_offset"] is not None or len(rows) != 2:
        raise ValueError("incomplete journal")
    expected = {"01D39ZY06FGSCTVN4T2V9PKHFZ", "01D39ZY06FGSCTVN4T2V9PKHFY"}
    if {r["op_id"] for r in rows} != expected or any(
        r["kind"] != "mkdir" or r["events"] != 1 for r in rows
    ):
        raise ValueError("unexpected operation history")


if __name__ == "__main__":
    verify(Path(sys.argv[1]))
