"""UX-10 participant kit. No system trash access or simulated user results."""
import argparse
import csv
import io
import itertools
import statistics
from collections import defaultdict
from pathlib import Path

from PIL import Image, ImageDraw

APPS = ("DPFM", "Nautilus", "Dolphin")
ORDERS = list(itertools.permutations(APPS))
TASKS = ("version", "move", "restore", "photos", "update")
METRICS = ("success", "help", "errors", "reopens", "returns", "switches", "loss")
COLUMNS = ("participant", "group", "position", "app", "task", "seconds", *METRICS, "workaround")


def files():
    data = {"move/from/plan.txt": b"revision 2", "move/to/plan.txt": b"revision 1",
            "restore/note.txt": b"recover this note", "update/from/project.txt": b"current",
            "update/from/nested/new.txt": b"new", "update/to/project.txt": b"previous",
            "update/to/local.txt": b"keep me"}
    for i in range(1, 21):
        image = Image.new("RGB", (240, 160), (i * 11, 72, 90))
        ImageDraw.Draw(image).text((40, 60), str(i), fill="white")
        image.save(buf := io.BytesIO(), "JPEG")
        data[f"photos/IMG_{i:02}.jpg"] = buf.getvalue()
        if i in (2, 3):
            image.save(buf := io.BytesIO(), "PDF", creationDate=False, modDate=False)
            data[f"version/Отчёт-январь-2026-версия-{i}.pdf"] = buf.getvalue()
    return data


def prepare(root, count):
    if count < 1:
        raise ValueError("positive participant count per group required")
    root.mkdir(mode=0o700)
    data = files()
    with (root / "observations.csv").open("x", encoding="utf-8", newline="") as stream:
        writer = csv.DictWriter(stream, fieldnames=COLUMNS)
        writer.writeheader()
        for group in ("novice", "daily"):
            for i in range(count):
                participant = f"{group}-{i+1:03}"
                for pos, app in enumerate(ORDERS[i % len(ORDERS)], 1):
                    for name, payload in data.items():
                        path = root / participant / app / name
                        path.parent.mkdir(parents=True, exist_ok=True)
                        path.write_bytes(payload)
                    for task in TASKS:
                        writer.writerow(dict(participant=participant, group=group, position=pos,
                                             app=app, task=task))


def report(path):
    groups = defaultdict(list)
    seen = set()
    with path.open(encoding="utf-8", newline="") as stream:
        reader = csv.DictReader(stream)
        if reader.fieldnames != list(COLUMNS):
            raise ValueError("unexpected CSV columns")
        records = list(reader)
    # A moderator may stop immediately and record only the loss flag.
    if any((row["loss"] or "").strip() == "1" for row in records):
        raise SystemExit("STOP: unintended data loss")
    cohorts = {}
    orders = defaultdict(dict)
    for record in records:
        if None in record or None in record.values():
            raise ValueError("malformed observation")
        key = record["participant"], record["app"], record["task"]
        if key in seen or not key[0] or key[1] not in APPS or key[2] not in TASKS:
            raise ValueError(key)
        seen.add(key)
        group = record["group"]
        if group not in ("novice", "daily") or cohorts.setdefault(key[0], group) != group:
            raise ValueError(key)
        position = int(record["position"])
        if position not in (1, 2, 3):
            raise ValueError(key)
        order = orders[key[0]]
        if order.setdefault(position, key[1]) != key[1] or len(set(order.values())) != len(order):
            raise ValueError(key)
        if not any(record[k] for k in ("seconds", *METRICS)):
            if record["workaround"]:
                raise ValueError(key)
            continue
        metrics = {k: int(record[k]) for k in METRICS}
        seconds = float(record["seconds"])
        if not 0 < seconds < float("inf") or min(metrics.values()) < 0:
            raise ValueError(key)
        if metrics["loss"]:
            raise SystemExit("STOP: unintended data loss")
        if any(metrics[k] > 1 for k in ("success", "help", "loss")):
            raise ValueError(key)
        groups[group, key[1], key[2]].append(dict(metrics, seconds=seconds))
    if not groups:
        raise ValueError("no participant observations")
    planned = len(cohorts) * len(APPS) * len(TASKS)
    observed = sum(map(len, groups.values()))
    print("observed", observed, "planned", planned, "missing_rows", planned - len(seen),
          "unstarted", len(seen) - observed)
    for group in ("novice", "daily"):
        print(group, "observed_cells", sum(key[0] == group for key in groups),
              "expected_cells", len(APPS) * len(TASKS))
    for key, rows in sorted(groups.items()):
        durations = [r["seconds"] for r in rows if r["success"]]
        totals = {k: sum(r[k] for r in rows) for k in METRICS}
        print(*key, "attempts", len(rows), "unassisted",
              sum(r["success"] and not r["help"] for r in rows),
              "successful_median_s", statistics.median(durations) if durations else None, totals)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("action", choices=("prepare", "report"))
    parser.add_argument("path", type=Path)
    parser.add_argument("--per-group", type=int, default=6)
    args = parser.parse_args()
    if args.action == "prepare":
        prepare(args.path, args.per_group)
    else:
        report(args.path)
