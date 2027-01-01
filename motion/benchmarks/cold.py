"""Check separate HM-PRF-001 cold traces against an audited reference series."""
import argparse
import csv
import json
from pathlib import Path
from uuid import UUID

from audit import audit
from run import inspect


def cold(full, off, digest):
    boots = set()
    result = {}
    for mode, root in (("Full", full), ("Off", off)):
        info = json.loads((root / "environment.json").read_text())
        if (info["cold"] != mode or info["platform"] != "wayland" or info["diagnostic"]
                or info["rehearsal"] or info["reduced"] or info.get("high_refresh")
                or info["sha256"] != digest):
            raise ValueError(f"wrong cold profile or executable for {mode}")
        boot = UUID(info["boot_id"])
        if not boot.int or boot in boots:
            raise ValueError("independent boots required")
        boots.add(boot)
        path = root / f"cold-{mode}.csv"
        if list(root.glob("*.csv")) != [path]:
            raise ValueError("expected one isolated cold trace")
        if "platform=wayland" not in path.with_suffix(".log").read_text().splitlines():
            raise ValueError("missing Wayland evidence")
        with path.open() as stream:
            rows = list(csv.DictReader(stream))
        inspect(rows, mode, False)
        elapsed = int(rows[0]["submitted"]) - int(rows[0]["start"])
        if elapsed <= 0:
            raise ValueError("invalid cold latency")
        result[mode] = elapsed
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    for name in ("paired", "full", "off"):
        parser.add_argument(name, type=Path)
    args = parser.parse_args()
    pairs = audit(args.paired)
    identity = json.loads((args.paired / "environment.json").read_text())
    times = cold(args.full, args.off, identity["sha256"])
    print(json.dumps({"paired": pairs, "cold_main_to_first_submit_ns": times}))
