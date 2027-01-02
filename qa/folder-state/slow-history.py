"""REQ-OPS-132. Match every fallback receipt to the disk snapshot before Undo."""
import json
from pathlib import Path
import sys


def verify(home, published, events):
    files = {"first": 10, **{f"item-{i}": len(f"payload {i}") for i in range(1, 401)}}
    if set(published) != files.keys() | {"second"}:
        raise ValueError("unexpected names before slow Undo")
    expected = {(home / "B" / name).as_uri(): name for name in files}
    retained = {}
    seen = set()
    end = 3 * len(files)
    for i in range(0, end, 3):
        begin, step, commit = events[i:i + 3]
        if ([begin["k"], step["k"], commit["k"]] != ["op.begin", "step.done", "op.commit"]
                or begin["kind"] != "copy" or begin["copy"]["strict_durability"] is not True
                or not begin["op"] or begin["op"] in seen
                or not begin["op"] == step["op"] == commit["op"]):
            raise ValueError(f"invalid per-file transaction at {i}")
        seen.add(begin["op"])
        target = begin["target"]
        name = expected.pop(target, None)
        identity = step["observed"]
        if (not name or begin["source"] != (home / "A" / name).as_uri()
                or step["created"] != target or step.get("unsafe_direct")
                or commit["items"] != 1 or commit["bytes"] != files[name]
                or tuple(identity[k] for k in ("device_major", "device_minor", "inode")) != published[name]):
            raise ValueError(f"publication differs from receipt at {i}")
        retained[target] = identity
    parts = events[end:]
    if (len(parts) < 2 or not parts[0]["op"] or parts[0]["op"] in seen
            or any(p["k"] != "copy.part" or p["op"] != parts[0]["op"]
                   or p["index"] != i or p["count"] != len(parts) or not p["entries"]
                   for i, p in enumerate(parts))):
        raise ValueError("incomplete slow Undo group")
    for part in parts:
        for entry in part["entries"]:
            if entry["target"] not in retained or retained.pop(entry["target"]) != entry["identity"]["object"]:
                raise ValueError("foreign, repeated or changed Undo target")
    if retained:
        raise ValueError("missing Undo targets")


if __name__ == "__main__":
    root = Path(sys.argv[1])
    raw = (root / "before-undo.jsonl").read_bytes()
    if not raw.endswith(b"\n"):
        raise ValueError("torn slow copy journal")
    published = {}
    for line in (root / "published.tsv").read_text().splitlines():
        name, major, minor, inode = line.split("\t")
        if name in published:
            raise ValueError("duplicate published name")
        published[name] = (int(major), int(minor), int(inode))
    verify(root / "home", published, [json.loads(line) for line in raw.splitlines()])
    print("PASS 401 slow copy receipts match published objects and multipart Undo")
