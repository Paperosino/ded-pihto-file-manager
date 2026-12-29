"""Check direct VFS transfers separately from cp, rsync and F5 (REQ-PERF-201)."""
from collections import Counter
import json
from pathlib import Path
import re
import runpy
import sys

ROOT = Path(__file__).resolve().parents[3]
transfers = runpy.run_path(str(ROOT / "qa/folder-state/batch-trace.py"))["transfers"]
batch_result = runpy.run_path(str(ROOT / "scripts/view_budgets.py"))["batch_result"]


def workers(logs):
    # strace -ff writes a separate stream per TID. Only CLONE_THREAD keeps
    # the testkit process identity. In particular, never count cp's ioctl.
    roots = []
    children = {}
    for tid, lines in logs.items():
        children[tid] = []
        for line in lines:
            if (line.startswith('execve("') and '/hics-fm-testkit", [' in line
                    and '"verify", "many-small"]' in line and re.search(r"= 0$", line)):
                roots.append(tid)
            if line.startswith(("clone(", "clone3(")) and "CLONE_THREAD" in line:
                child = re.search(r"= ([1-9][0-9]*)$", line)
                if child:
                    children[tid].append(int(child[1]))
    if len(roots) != 1:
        raise ValueError("expected one testkit verify many-small process")
    pending = roots
    seen = set()
    while pending:
        tid = pending.pop()
        if tid in seen or tid not in logs:
            raise ValueError("duplicate or missing worker trace")
        seen.add(tid)
        pending.extend(children[tid])
        yield logs[tid]


def counts(logs, expected):
    result = Counter()
    for lines in workers(logs):
        result.update(transfers(lines))
    if result.total() != expected:
        raise ValueError(f"expected {expected} VFS publications, got {result}")
    return result


def controls():
    root = 'execve("/bin/hics-fm-testkit", ["testkit", "verify", "many-small"], []) = 0'
    clone = "ioctl(4, FICLONE, 3) = 0"
    publish = 'linkat(4, "", 7, "a", AT_EMPTY_PATH) = 0'
    logs = {
        1: [root, "clone3({flags=CLONE_THREAD}, 88) = -1 ENOSYS",
            "clone(flags=CLONE_THREAD|CLONE_VM) = 2", "clone(flags=SIGCHLD) = 4"],
        2: ["clone3({flags=CLONE_THREAD|CLONE_VM}, 88) = 3"],
        3: [clone, publish],
        4: [clone, publish],
    }
    if counts(logs, 1) != Counter(clone=1):
        raise AssertionError("incorrect worker transfer count")
    for bad in (logs | {3: []}, logs | {1: []}, logs | {4: [root]}, {1: logs[1]}):
        try:
            counts(bad, 1)
        except ValueError:
            continue
        raise AssertionError("accepted missing worker evidence or ambiguous root")


if __name__ == "__main__":
    controls()
    if sys.argv[1:] == ["--self-test"]:
        print("PASS synthetic VFS worker attribution")
    else:
        directory, = map(Path, sys.argv[1:])
        report = json.loads((directory / "verify.json").read_text())
        batch_result(report)  # Check the window report. Never time a traced run.
        traces = {int(p.suffix[1:]): p.read_text(errors="replace").splitlines()
                  for p in directory.glob("calls.[0-9]*")}
        stats = counts(traces, report["files"])
        print(f"PASS direct VFS windows=79 files=5000 FICLONE={stats['clone']} "
              f"copy_file_range={stats['range']}")
