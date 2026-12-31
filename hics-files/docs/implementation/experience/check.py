"""Cross-check the UX and motion queues against both pairs of source documents."""
import csv
import json
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parent


def rows(filename):
    with (ROOT / filename).open(encoding="utf-8-sig", newline="") as stream:
        return list(csv.DictReader(stream))


def require(condition, message):
    if not condition:
        raise ValueError(message)


def inventory():
    ux = (ROOT / "DPFM-111.md").read_text()
    motion = (ROOT / "HICS-Motion-Spec.md").read_text()
    cards = re.findall(r"^### ([A-H]\d\d) · (.*?) · (P\d)", ux, re.M)
    specs = re.findall(r"^\*\*(HM-[\w-]+) · (P\d) · (.*?)\*\*", motion, re.M)
    polish = rows("DPFM-Polish-25.csv")
    animations = rows("HICS-Motion-Registry.csv")
    for group, expected in [(cards, 111), (specs, 126)]:
        require(len(group) == len({row[0] for row in group}) == expected, "missing or repeated ID")
    for records, source in [
        (polish, [(i, p) for i, _, p in cards if i.startswith("H")]),
        (animations, [(i, p) for i, p, _ in specs]),
    ]:
        require(sorted((r["ID"], r["Приоритет"]) for r in records) == sorted(source),
                "CSV and specification disagree")
        require(all(r["Приёмка"].strip() for r in records), "missing acceptance criteria")
    return {i: p for i, _, p in cards} | {i: p for i, p, _ in specs}


if __name__ == "__main__":
    expected = inventory()
    queue = json.loads((ROOT / "progress.json").read_text())
    require(len(queue) == len(expected), "wrong queue length")
    require({item["id"]: item["priority"] for item in queue} == expected, "queue drift")
    for item in queue:
        require(item["status"] in {"unassessed", "partial", "met", "deferred"}, item["id"])
        if item["id"].startswith("HM-SHL-"):
            require(item["status"] == "deferred" and item.get("reason") == "owner-shell-hold",
                    f'{item["id"]} deferred by owner')
        if item["status"] == "met":
            require(item.get("evidence") and (ROOT / item["evidence"]).is_file(), item["id"])
    print("111 UX + 126 Motion · IDs, priorities and CSV acceptance fields checked")
