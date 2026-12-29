"""Independent gate for one isolated QuickView route. Times are monotonic ns from Space."""
from pathlib import Path
import re
import sys


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def verify(mode, log):
    require(mode in ("control", "escape", "mouse"), mode)
    rows = [s for s in log.splitlines() if s.startswith(("UX003 ", "REAPED ", "WORKER ", "SUCCESSOR ", "PASS QuickView "))]
    control = mode == "control"
    require(len(rows) == (4 if control else 5) and rows[-1] == f"PASS QuickView {mode}", rows)
    first = re.fullmatch(rf"UX003 QuickView {mode} ready_ns=(\d+) frame_ns=(\d+)", rows[0])
    worker = re.fullmatch(r"WORKER held_ns=(\d+) action_ns=(\d+) eof_ns=(\d+) released=([01])", rows[-2])
    reaped = re.fullmatch(r"REAPED /proc/([1-9]\d*) elapsed_ns=(\d+)", rows[1])
    require(first and worker and reaped, rows)
    ready, frame = map(int, first.groups())
    held, action, eof, released = map(int, worker.groups())
    require(0 < ready <= frame <= 200_000_000, rows[0])
    require(0 < held and held + 200_000_000 < action < eof and released == int(control), rows[-2])
    pid, ended = map(int, reaped.groups())
    require(pid > 1 and ended >= eof, rows[1])
    if control:
        require(eof - held >= 1_000_000_000, rows[-2])
    else:
        require(ended - action < 500_000_000 and ended - held < 1_000_000_000 and ended < 1_500_000_000, rows[-2])
        result = re.fullmatch(r"SUCCESSOR blue_ns=(\d+) final_ns=(\d+)", rows[2])
        require(result, rows[2])
        blue, final = map(int, result.groups())
        require(ended < blue < held + 1_250_000_000 and final > held + 1_350_000_000, rows[2])
    return rows


if __name__ == "__main__":
    root = Path(sys.argv[1])
    lines = verify(root.name, (root / "probe.log").read_text())
    for name in (["progress", "result"] if root.name == "control" else ["progress", "result", "final"]):
        png = (root / (name + ".png")).read_bytes()
        require(png.startswith(b"\x89PNG\r\n\x1a\n") and png.endswith(b"IEND\xaeB`\x82"), name)
    print(*lines, sep="\n")
