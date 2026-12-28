"""Verify session lock during a real recursive operation."""
import json
from pathlib import Path
import re
import sys

from verify import require


def verify_revoke(text):
    lines = text.splitlines()
    markers = ["Detected virtualization kvm.", "PASS active-local-session",
               "PASS revoke-tree entries=200000 moved=0", "PASS revoke-locked-during-walk",
               "PASS ownership-guest revoke cancelled", "PASS unlocked-after-revoke",
               "OWNERSHIP_REVOKE_PASS"]
    require(all(lines.count(marker) == 1 for marker in markers), "missing or duplicate marker")
    positions = [lines.index(marker) for marker in markers]
    require(positions == sorted(positions) and "FAIL ownership-guest" not in text, "guest order")
    sender, = re.findall(r"^ownership-guest mode=revoke sender=(:[0-9.]+) caller=2101 "
                         r"before=2101:2101 target=2102:2102$", text, re.M)
    counters, = re.findall(r"^ownership-guest status=cancelled changed=(\d+) failed=0 skipped=([12]) "
                           r"visited=(\d+) after=2101:2101$", text, re.M)
    changed, skipped, visited = map(int, counters)
    require(0 < changed < 99999 and changed + skipped == visited <= 100000, "partial result")
    require(re.findall(r"^PASS revoke-tree entries=200000 moved=(\d+)$", text, re.M)
            == ["0", str(changed)], "disk count")
    event, = [json.loads(line) for line in lines if line.startswith('{"type":"method_call"')]
    require(event["member"] == "CheckAuthorization" and event["sender"] != sender
            and event["interface"] == "org.freedesktop.PolicyKit1.Authority"
            and event["destination"] == "org.freedesktop.PolicyKit1", "authority")
    subject, action, details, flags, token = event["payload"]["data"]
    require(subject == ["system-bus-name", {"name": {"type": "s", "data": sender}}]
            and action == "org.hics.files.chown" and token and flags == 1
            and details == {"uid": "2102", "gid": "2102", "recursive": "1"}, "authorization")
    return changed


if __name__ == "__main__":
    log = Path(sys.argv[1]).read_text(errors="replace")
    moved = verify_revoke(log)
    for old, new in (("PASS revoke-locked-during-walk", ""), ("status=cancelled", "status=limit"),
                     (f"moved={moved}", "moved=0"), ("failed=0", "failed=1"),
                     ('"recursive":"1"', '"recursive":"0"'), ("caller=2101", "caller=0")):
        try:
            verify_revoke(log.replace(old, new))
        except ValueError:
            continue
        raise RuntimeError(f"false positive {old}")
    print("PASS KVM session lock, six negative controls, moved", moved)
