"""Reopen the killed GUI writer's journal twice. Compare with actual files."""
import json
import os
from pathlib import Path
import subprocess
import sys


def require(value, message):
    if not value:
        raise SystemExit(message)


cli, point = sys.argv[1:]
normal = os.environ.get("POLICY") == "normal"
limits = {"1": (0,64), "2": (64,0), "3": (64,64), "14": (401,0), "eio": (64,0)} if normal else {"1": (0, 1), "2": (1, 1), "65": (64, 0), "408": (401, 0), "eio": (64, 0)}
done, pending = limits[point]
journal = Path("../state/hics-fm/undo.jsonl").resolve()
raw = journal.read_bytes()
events = [json.loads(line) for line in raw.splitlines()]
require(len(events) == 3*done + pending, "wrong journal length")
intents = [row for row in events if row["k"]=="op.begin"]
require(len(intents)==done+pending and len({row["op"] for row in intents})==len(intents),
        "duplicate or missing intents")
for intent in intents:
    require(intent["copy"]["strict_durability"] is (os.environ.get("POLICY", "strict") == "strict"),
            "unexpected durability on interrupted copy")
expected = {"first": b"first data", **{f"item-{i}": f"payload {i}".encode() for i in range(1,401)}}
require({p.name:p.read_bytes() for p in Path("A").iterdir()} == expected, "source changed")
names = set()
for i in range(done):
    if normal:
        start = i//64*64
        size = min(64,401-start)
        begin = events[3*start + i-start]
        index = 3*start + size + 2*(i-start)
        step, commit = events[index:index+2]
    else:
        begin, step, commit = events[3*i:3*i+3]
    require([e["k"] for e in (begin, step, commit)] == ["op.begin", "step.done", "op.commit"],
            "wrong journal sequence")
    require(begin["op"] == step["op"] == commit["op"], "wrong operation id")
    name = begin["target"].split("/")[-1]
    path = Path("B")/name
    require(path.resolve().as_uri() == step["created"] == begin["target"], "wrong publication")
    require(path.stat().st_ino == step["observed"]["inode"], "wrong inode")
    require(path.read_bytes() == expected[name], "wrong contents")
    names.add(name)
require(len(names) == done and {p.name for p in Path("B").iterdir()} == names | {"second"},
        "unexpected published prefix")
require(Path("B/second").read_bytes() == b"", "unrelated target changed")
wanted = sorted(row["op"] for row in intents[done:])
for _ in range(2):
    report = json.loads(subprocess.check_output([cli, "journal", journal, "--json"], timeout=10))
    require(sorted(row["op"] for row in report["pending"]) == wanted, "wrong pending operations")
    require(report["torn_tail_offset"] is None and journal.read_bytes() == raw, "replay changed history")
print(f"PASS barrier {point} published={done} pending={pending}")

if point == "65" or (normal and point == "2"):
    # Last operation in a completed 64-file window. Model loss of the
    # unconfirmed Step/Commit, including a torn JSON record. Keep the
    # original journal intact and only inspect private prefix copies.
    lines = raw.splitlines(keepends=True)
    require(len(lines) == 192, "expected 64 complete triples")
    replay = journal.with_name("prefix.jsonl")
    for length in (190, 191, 192):
        for fraction in (range(4) if length < 192 else [0]):
            prefix = b"".join(lines[:length])
            cut = lines[length][:len(lines[length])*fraction//4] if fraction else b""
            replay.write_bytes(prefix + cut)
            results = [json.loads(subprocess.check_output(
                [cli, "journal", replay, "--json"], timeout=10)) for _ in range(2)]
            require(results[0] == results[1] and replay.read_bytes() == prefix + cut,
                    "inspection must not rewrite recovery evidence")
            require(results[0]["torn_tail_offset"] == (len(prefix) if cut else None),
                    "wrong torn tail offset")
            expected_ids = [events[-1]["op"]] if length < 192 else []
            require([row["op"] for row in results[0]["pending"]] == expected_ids,
                    "incomplete terminal record incorrectly confirmed")
    if normal:
        for length in (1, 32, 63, 64, 65, 66, 127, 128, 189):
            prefix = b"".join(lines[:length])
            replay.write_bytes(prefix)
            reopened = json.loads(subprocess.check_output([cli, "journal", replay, "--json"],timeout=10))
            committed = max(0, length-64)//2
            expected = sorted(e["op"] for e in intents[committed:min(length,64)])
            require(sorted(r["op"] for r in reopened["pending"]) == expected
                    and replay.read_bytes()==prefix, "wrong window prefix classification")
        print("PASS 9 grouped intent and publication prefixes")
    print("PASS 9 replay boundaries including torn Step and Commit")
