"""Verify the admin operation independently of the unprivileged DAC exercise."""
import hashlib
import json
from pathlib import Path
import sys
from verify import require


def verify(text):
    lines = text.splitlines()
    for marker in ("Detected virtualization kvm.", "PASS active-local-session", "PASS-admin-session",
                   "OWNERSHIP_SYSTEM_COPY_PASS"):
        require(lines.count(marker) == 1, marker)
    require([line for line in lines if line.startswith("admin-copy: ")] ==
            ["admin-copy: denied", "admin-copy: success", "admin-copy: denied"], "admin sequence")
    calls = [json.loads(line) for line in lines if line.startswith("{") and
             '"member":"CheckAuthorization"' in line]
    require(len(calls) == 3, "missing or extra policy request")
    senders = [line.split("=", 1)[1] for line in lines if line.startswith("admin-copy sender=")]
    require(len(set(senders)) == len(senders) == 3, "missing or shared sender")
    require(len({event["sender"] for event in calls}) == 1, "different helpers")
    tokens = set()
    for event, sender, leaf in zip(calls, senders, ["admin", "admin", "second"], strict=True):
        subject, action, details, flags, token = event["payload"]["data"]
        require(event["destination"] == "org.freedesktop.PolicyKit1" and
                event["interface"] == "org.freedesktop.PolicyKit1.Authority", "authority")
        require(action == "org.hics.files.publish" and flags == 1 and token, "action")
        require(subject == ["system-bus-name", {"name": {"type": "s", "data": sender}}], "subject")
        tokens.add(token)
        require(details == {"target": f"/etc/hics-{leaf}.conf", "bytes": "13",
                            "sha256": hashlib.sha256(b"copy-fixture\n").hexdigest()}, "payload")
    require(len(tokens) == 3, "shared token")


if __name__ == "__main__":
    verify(Path(sys.argv[1]).read_text(errors="replace"))
    print("PASS admin publish scoped polkit and durable bytes")
