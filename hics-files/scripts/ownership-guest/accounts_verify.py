"""An authorized action must still fail when an NSS name changes mid-prompt."""
import json
from pathlib import Path
import re
import sys

from verify import require


def verify_accounts(text):
    lines = text.splitlines()
    for marker in ("Detected virtualization kvm.", "PASS active-local-session",
                   "PASS renamed passwd during challenge", "PASS renamed group during challenge",
                   "OWNERSHIP_ACCOUNTS_PASS"):
        require(lines.count(marker) == 1, marker)
    denied = "ownership-guest status=denied changed=0 failed=0 skipped=0 visited=0 after=2101:2101"
    senders = re.findall(r"^ownership-guest mode=deny sender=(:[0-9.]+) caller=2101 "
                         r"before=2101:2101 target=2102:2102$", text, re.M)
    require(len(senders) == len(set(senders)) == 2, "independent clients")
    require(lines.count("PASS ownership-guest deny denied") == lines.count(denied) == 2,
            "two refusals without mutation")
    for database, part in zip(("passwd", "group"), text.split("ownership-guest mode=")[1:], strict=True):
        marker = f"PASS renamed {database} during challenge"
        require(part.index(marker) < part.index(denied) < part.index("PASS ownership-guest deny denied"),
                "rename and refusal order")
    events = [json.loads(line) for line in lines if line.startswith('{"type":"method_')]
    calls = [e for e in events if e["type"] == "method_call"]
    replies = [e for e in events if e["type"] == "method_return"]
    require(len(events) == 4 and len({c["cookie"] for c in calls}) == 2, "two distinct calls")
    require(len({c["sender"] for c in calls}) == len({r["sender"] for r in replies}) == 1,
            "stable helper and authority")
    for sender, call, reply in zip(senders, calls, replies, strict=True):
        subject, action, details, flags, token = call["payload"]["data"]
        require(call["member"] == "CheckAuthorization" and call["sender"] != sender
                and call["destination"] == "org.freedesktop.PolicyKit1"
                and call["interface"] == "org.freedesktop.PolicyKit1.Authority", "authority")
        require(subject == ["system-bus-name", {"name": {"type": "s", "data": sender}}]
                and action == "org.hics.files.chown" and token and flags == 1
                and details == {"uid": "2102", "gid": "2102", "recursive": "0"}, "subject")
        require(reply["destination"] == call["sender"] and reply["reply_cookie"] == call["cookie"],
                "correlated decision")
        require(reply["payload"]["type"] == "(bba{ss})"
                and reply["payload"]["data"][0][0] is True
                and reply["payload"]["data"][0][1] is False
                and reply["payload"]["data"][0][2].get("polkit.result") == "auth_admin",
                "positive authorization")


if __name__ == "__main__":
    log = Path(sys.argv[1]).read_text(errors="replace")
    verify_accounts(log)
    for old, new in (("PASS renamed passwd", ""), ("PASS renamed group", ""),
                     ("status=denied", "status=success"), ("changed=0", "changed=1"),
                     ('[[true,', '[[false,'), ("org.hics.files.chown", "another.action"),
                     ('"reply_cookie":', '"reply_cookie":9'), ("auth_admin", "no")):
        try:
            verify_accounts(log.replace(old, new))
        except ValueError:
            continue
        raise RuntimeError(f"false positive {old}")
    print("PASS KVM UID and GID revalidation after positive polkit replies, eight negative controls")
