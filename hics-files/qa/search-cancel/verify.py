"""Validate one isolated search cancellation, including the rendered evidence."""

from pathlib import Path
import re
import sys


def trace(log, action, pid):
    if action not in ("button", "escape") or not re.fullmatch(r"[1-9][0-9]*", pid):
        raise ValueError("invalid action or worker")
    lines = [line for line in log.splitlines()
             if line.startswith(("HELD ", "UX003 ", "CANCEL ", "RETRY ", "REPLACE ", "PASS ", "FAIL "))]
    if len(lines) != 6:
        raise ValueError(f"missing or duplicate events {lines}")
    hold = re.fullmatch(rf"HELD search {action} pid={pid} held_ns=([0-9]+)", lines[0])
    timing = re.fullmatch(rf"UX003 search {action} ready_ns=([0-9]+) frame_ns=([0-9]+)", lines[1])
    if not hold or int(hold[1]) <= 200_000_000:
        raise ValueError(f"unconfirmed slow worker {lines[0]}")
    if not timing or not 0 < int(timing[1]) <= int(timing[2]) <= 200_000_000:
        raise ValueError(f"invalid or late frame {lines[1]}")
    if lines[2:] != [
        f"CANCEL search {action} eof reaped cleared",
        f"RETRY search {action} oldhit.txt",
        f"REPLACE search {action} freshhit.txt publications=1",
        f"PASS search-cancel {action} worker-eof retry stale-reply",
    ]:
        raise ValueError(f"incomplete cancellation or stale response {lines[2:]}")
    return lines


def verify(root):
    from PIL import Image

    worker = (root / "worker").read_text()
    late = (root / "late-worker").read_text()
    if not re.fullmatch(r"[1-9][0-9]*", late) or late == worker:
        raise ValueError("missing independent worker for late reply")
    lines = trace((root / "probe.log").read_text(), root.name, worker)
    if not (root / "eof").is_file():
        raise ValueError("worker did not observe cancellation")
    for phase, status in (("early", "searchPendingStatus"), ("held", "searchActivity")):
        with Image.open(root / f"{phase}.png") as image:
            image.verify()
        for control in (status, "closeSearchDialog"):
            with Image.open(root / f"{phase}-{control}.png") as crop:
                if crop.convert("RGB").getcolors(1) is not None:
                    raise ValueError(f"blank {phase} {control}")
    print(*lines, sep="\n")


if __name__ == "__main__":
    verify(Path(sys.argv[1]))
