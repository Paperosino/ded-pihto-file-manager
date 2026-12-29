"""Diagnose scheduling for TEST-120 from a complete gh api --paginate --slurp export."""

import json
import sys
from pathlib import Path

from nightly import shard, unique
from nightly_schedule import positive

BASE = {"self-hosted", "linux", "files-nightly"}


def inventory(pages):
    if not isinstance(pages, list) or not pages:
        raise ValueError("expected a nonempty array of GitHub runner pages")
    total = None
    ids = set()
    for page in pages:
        if not isinstance(page, dict) or not isinstance(page.get("runners"), list):
            raise ValueError("invalid runner page")
        count = page.get("total_count")
        if type(count) is not int or count < 0 or total not in (None, count):
            raise ValueError("invalid or changing runner count")
        total = count
        for row in page["runners"]:
            if not isinstance(row, dict) or not positive(row.get("id")) or row["id"] in ids:
                raise ValueError("invalid or repeated runner ID")
            ids.add(row["id"])
            labels = row.get("labels")
            if (not isinstance(labels, list) or any(
                    not isinstance(label, dict) or not isinstance(label.get("name"), str)
                    or not label["name"].strip() for label in labels)):
                raise ValueError("invalid runner labels")
            if (row.get("status") not in ("online", "offline") or type(row.get("busy")) is not bool
                    or not isinstance(row.get("name"), str) or not row["name"].strip()
                    or not row["name"].isprintable()):
                raise ValueError("invalid runner status or name")
            yield row, {label["name"].lower() for label in labels}
    if total != len(ids):
        raise ValueError("incomplete runner inventory, fetch every page")


def diagnose(pages):
    agents = {number: [] for number in range(1, 5)}
    names = set()
    issues = []
    for row, labels in inventory(pages):
        if not BASE <= labels:
            continue
        slots = [n for n in agents if f"agent-{n}" in labels]
        if len(slots) != 1:
            issues.append(f"runner {row['id']} needs exactly one agent label")
            continue
        if row["name"] in names:
            issues.append(f"runner {row['id']} has a repeated nightly runner name")
        names.add(row["name"])
        agents[slots[0]].append(row)
    result = []
    for number, rows in agents.items():
        guests = [f"files-{i:02}" for i in shard(number)]
        if not rows:
            state = "missing"
        elif not any(row["status"] == "online" for row in rows):
            state = "offline"
        elif all(row["busy"] for row in rows if row["status"] == "online"):
            state = "busy"
        else:
            state = "idle"
        result.append(dict(agent=number, state=state, guests=guests))
    return dict(nightly=result, issues=issues)


def main(path):
    report = diagnose(json.loads(Path(path).read_text(encoding="utf-8"), object_pairs_hook=unique))
    print(json.dumps(report, indent=2))
    return int(bool(report["issues"]) or any(row["state"] != "idle" for row in report["nightly"]))


if __name__ == "__main__":
    try:
        if len(sys.argv) != 2:
            raise ValueError("usage: nightly_inventory.py RUNNERS.json")
        sys.exit(main(sys.argv[1]))
    except (ValueError, OSError) as exc:
        print(f"inventory error: {exc}", file=sys.stderr)
        sys.exit(2)
