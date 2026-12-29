"""Correlate the guest application's request, authorization and file mutation."""
import argparse
import json
from pathlib import Path
import os
import re

from verify import require


def read_log():
    parser = argparse.ArgumentParser()
    parser.add_argument("log", type=Path)
    parser.add_argument("--partial", action="store_true")
    args = parser.parse_args()
    return args.log.read_text(errors="replace"), args.partial


def verify_gui(text, partial=False):
    lines = text.splitlines()
    for marker in ("Detected virtualization kvm.", "PASS active-local-session",
                   "PASS ownership guest GUI 2102:2102", "OWNERSHIP_GUI_PASS"):
        require(lines.count(marker) == 1, marker)
    require(lines.count("PASS GUI partial trap") == int(partial), "partial trap")
    before = re.findall(r"^GUI before (\d+:\d+) 2101:2101$", text, re.M)
    after = re.findall(r"^GUI after (\d+:\d+) 2102:2102$", text, re.M)
    require(len(before) == 1 and before == after, "file identity or owner")
    request, auth = [json.loads(line) for line in lines if line.startswith('{"type":"method_call"')]
    return verify_exchange(request, auth, before, partial)


def verify_exchange(request, auth, before, partial=False):
    helper = "org.hics.Files.Helper1"
    require(request["member"] == "Chown" and request["interface"] == helper
            and request["path"] == "/org/hics/Files/Helper1", "helper method")
    require(request["payload"]["type"] == "huub"
            and len(request["payload"]["data"]) == 4
            and request["payload"]["data"][1:3] == [2102, 2102]
            and request["payload"]["data"][3] is partial, "fd-only target")
    fd = request["payload"]["data"][0]
    require(isinstance(fd, dict) and type(fd.get("fd")) is int and fd["fd"] >= 0, "descriptor")
    st = fd["stat"]
    dev = os.makedev(st["dev"]["major"], st["dev"]["minor"])
    require(before == [f"{dev}:{st['inode']}"]
            and st["uid"] == st["gid"] == 2101, "descriptor identity")
    if partial:
        require(fd.get("path") == "/var/tmp/ownership-fixture/home/tree"
                and st["type"] == "dir" and type(st.get("linkCount")) is int
                and st["linkCount"] >= 2, "directory descriptor")
    else:
        require(st["type"] == "reg" and st["linkCount"] == 1
                and st["size"] == 11, "regular descriptor")
    require(request["destination"] == auth["sender"]
            and auth["path"] == "/org/freedesktop/PolicyKit1/Authority", "helper identity")
    require(auth["member"] == "CheckAuthorization"
            and auth["interface"] == "org.freedesktop.PolicyKit1.Authority"
            and auth["destination"] == "org.freedesktop.PolicyKit1", "polkit method")
    sender = request["sender"]
    require(re.fullmatch(r":\d+\.\d+", sender) and sender != auth["sender"], "bus sender")
    subject, action, details, flags, token = auth["payload"]["data"]
    require(subject == ["system-bus-name", {"name": {"type": "s", "data": sender}}],
            "polkit subject")
    require(action == "org.hics.files.chown" and flags == 1 and token
            and details == {"uid": "2102", "gid": "2102", "recursive": "1" if partial else "0"},
            "authorization")
    return sender


if __name__ == "__main__":
    print("PASS GUI KVM", verify_gui(*read_log()))
