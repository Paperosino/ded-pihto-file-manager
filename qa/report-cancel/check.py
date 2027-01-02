"""Validate the report operation and recovery frame markers before forwarding."""
import re
import sys
from pathlib import Path


def verify(action, text):
    markers = [line for line in text.splitlines()
               if line.startswith(("UX003 review", "PASS report cancellation"))]
    if action == "review":
        if len(markers) != 2 or markers[1] != "PASS report cancellation review late delivery suppressed":
            raise ValueError("missing or duplicate journal retry evidence")
        prefix, suffix = "UX003 review escape", ""
    elif action in ("search", "page", "export"):
        if len(markers) != 1:
            raise ValueError(f"{action}: expected one operation marker")
        prefix, suffix = f"PASS report cancellation {action}", r" held_ns=([0-9]+) retry=1"
    else:
        raise ValueError("unknown report operation")
    match = re.fullmatch(prefix + r" ready_ns=([0-9]+) frame_ns=([0-9]+)" + suffix, markers[0])
    if not match or not 0 < int(match[1]) <= int(match[2]) <= 200_000_000:
        raise ValueError(f"{action}: missing or late cancellation frame")
    if suffix and int(match[3]) <= 200_000_000:
        raise ValueError(f"{action}: operation was not held beyond 200 ms")
    return markers


if __name__ == "__main__":
    print(*verify(sys.argv[1], Path(sys.argv[2]).read_text()), sep="\n")
