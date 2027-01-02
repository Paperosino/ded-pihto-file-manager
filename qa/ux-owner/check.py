"""REQ-UX-003. Validate the real guest's timing, D-Bus calls and disk evidence."""
import json
from pathlib import Path
import re
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "scripts/ownership-guest"))
from gui_verify import verify_exchange
from verify import require


def verify(text, payload, disk_stat):
    lines = text.splitlines()
    markers = ("Detected virtualization kvm.", "PASS active-local-session",
               "PASS ownership guest GUI stopped changed=0 errors=0 closed",
               "OWNERSHIP_GUI_CANCEL_PASS")
    for marker in markers:
        require(lines.count(marker) == 1, marker)
    before = re.findall(r"^GUI before (\d+:\d+) 2101:2101$", text, re.M)
    after = re.findall(r"^GUI after (\d+:\d+) 2101:2101$", text, re.M)
    require(len(before) == 1 and before == after and
            sum(line.startswith(("GUI before ", "GUI after ")) for line in lines) == 2,
            "changed owner or inode")
    inode = before[0].split(":")[1]
    require(payload == b"second file" and
            re.search(rf"^Inode:\s+{inode}\s+Type:\s+regular\b", disk_stat, re.M)
            and re.search(r"^User:\s+2101\s+Group:\s+2101\b", disk_stat, re.M), "guest disk")

    timing = [line for line in lines if line.startswith("UX003 ")]
    hold = [line for line in lines if line.startswith("OWNER prompt_held_ms=")]
    require(len(timing) == len(hold) == 1, "timing count")
    clock = re.fullmatch(r"UX003 owner stop ready_ns=(\d+) frame_ns=(\d+)", timing[0])
    delay = re.fullmatch(r"OWNER prompt_held_ms=(\d+)", hold[0])
    require(clock and 0 < int(clock[1]) <= int(clock[2]) <= 200_000_000, "late or missing frame")
    require(delay and 500 <= int(delay[1]) < 40_000, "challenge not held")
    order = [lines.index(item) for item in (f"GUI before {before[0]} 2101:2101", markers[1],
             timing[0], hold[0], markers[2], f"GUI after {before[0]} 2101:2101", markers[3])]
    require(order == sorted(order), "unexpected operation order")
    events = [json.loads(line) for line in lines if line.startswith('{"type":"method_call"')]
    require(len(events) == 4, "expected exactly one request and cancellation on each interface")
    request, auth, stop, revoke = events
    verify_exchange(request, auth, before)
    # The guest prints monitor streams grouped by method, so verify their
    # actual observation times independently of the order in the transcript.
    start, asked, stopped, revoked = [event["timestamp-realtime"] for event in events]
    require(start <= asked and 500_000 <= stopped - asked < 40_000_000 and stopped <= revoked,
            "wrong bus order or authorization not held")
    for start, end, method in ((request, stop, "Cancel"), (auth, revoke, "CancelCheckAuthorization")):
        require(end["member"] == method and all(start[key] == end[key] for key in
                ("sender", "destination", "interface", "path")), method)
    require(revoke["payload"]["data"] == [auth["payload"]["data"][4]], "authorization token")
    return timing[0], hold[0]


def check(log):
    text = log.read_text(errors="replace")
    payload = log.with_suffix(".payload").read_bytes()
    disk_stat = log.with_suffix(".stat").read_text()
    timing, hold = verify(text, payload, disk_stat)
    pending, result = [log.with_suffix(suffix).read_bytes() for suffix in (".pending.png", ".png")]
    require(all(image.startswith(b"\x89PNG\r\n\x1a\n") for image in (pending, result))
            and pending != result, "missing or identical GUI states")
    print(timing)
    print(hold)
    print("PASS UX003 owner authorization stopped, file unchanged on disk")


if __name__ == "__main__":
    check(Path(sys.argv[1]))
