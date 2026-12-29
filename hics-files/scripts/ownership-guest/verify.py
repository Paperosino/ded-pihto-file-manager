"""Cross-check the guest's observations against system bus monitor records."""
import json
from pathlib import Path
import re
import sys


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def verify(text):
    lines = text.splitlines()
    for marker in (
        "Detected virtualization kvm.", "  implicit active:   auth_admin",
        "  implicit any:      no", "  implicit inactive: no",
        "PASS active-local-session", "PASS locked-session",
        "PASS other-sender-cannot-cancel", "OWNERSHIP_GUEST_PASS",
        "PASS large-tree entries=200000 moved=0", "PASS large-tree entries=200000 moved=99999",
        "ownership-guest status=limit changed=99999 failed=0 skipped=1 visited=100000 after=2101:2101",
        "ownership-guest status=success changed=1 failed=0 skipped=0 visited=1 after=2102:2102",
        "ownership-guest status=partial changed=2 failed=1 skipped=0 visited=3 after=2102:2102",
    ):
        require(lines.count(marker) == 1, marker)
    require("FAIL ownership-guest" not in text, "client failure")
    modes = ["deny", "path"] + ["deny"] * 9 + ["cancel", "deny", "prompt-cancel", "allow", "recursive", "large"]
    results = {"deny": "denied", "path": "UnknownMethod", "cancel": "cancelled",
               "prompt-cancel": "cancelled", "allow": "success", "recursive": "partial", "large": "limit"}
    actual = [line for line in lines if line.startswith("PASS ownership-guest ")]
    require(actual == [f"PASS ownership-guest {m} {results[m]}" for m in modes], "scenario results")
    clients = re.findall(r"^ownership-guest mode=([a-z-]+) sender=(:[0-9.]+) caller=2101 before=(\d+:\d+) target=(\d+:\d+)$",
                         text, re.MULTILINE)
    require([c[0] for c in clients] == modes, "missing or reordered calls")
    senders = [c[1] for c in clients]
    require(len(set(senders)) == len(modes), "reused client connection")
    require([row[2] for row in clients] == ["2101:2101"] * 3 + ["0:0"] + ["2101:2101"] * 13,
            "unexpected fixture owner")
    require(all(row[3] == "2102:2102" for row in clients[:5] + clients[10:]), "wrong target")
    for block, (mode, _, before, _) in zip(text.split("ownership-guest mode=")[1:], clients, strict=True):
        require(block.splitlines().count(f"PASS ownership-guest {mode} {results[mode]}") == 1,
                f"unmatched client result for {mode}")
        if mode in ("cancel", "prompt-cancel", "deny", "path"):
            observed = [line for line in block.splitlines() if line.startswith("ownership-guest status=")]
            expected = [] if mode == "path" else [
                f"ownership-guest status={results[mode]} changed=0 failed=0 skipped=0 visited=0 after={before}"
            ]
            require(observed == expected, f"wrong refusal or cancellation counters for {mode}")
    require([c[3] for c in clients[5:10]] == [
        "4294967295:2102", "2102:4294967295", "4294967294:2102", "0:2102", "2102:0"
    ], "negative IDs")
    events = [json.loads(line) for line in lines if line.startswith('{"type":"method_call"')]
    check = "CheckAuthorization"
    cancel = "CancelCheckAuthorization"
    require([e["member"] for e in events] == [check, check, check, cancel, check, check, check],
            "unexpected polkit sequence")
    require(len({e["sender"] for e in events}) == 1, "different helpers")
    require(all(e["destination"] == "org.freedesktop.PolicyKit1"
                and e["interface"] == "org.freedesktop.PolicyKit1.Authority"
                and e["path"] == "/org/freedesktop/PolicyKit1/Authority"
                and e["sender"] not in senders for e in events), "wrong authority or caller")
    # Only the no-agent, bad-password, prompt-cancel, allow and two recursive calls
    # should reach polkit. In particular no authorization for locked sessions.
    subjects = [senders[10], *senders[-5:]]
    tokens = []
    calls = [e for e in events if e["member"] == check]
    for i, (event, sender) in enumerate(zip(calls, subjects, strict=True)):
        subject, action, details, flags, token = event["payload"]["data"]
        require(subject == ["system-bus-name", {"name": {"type": "s", "data": sender}}],
                "polkit subject differs from actual sender")
        require(action == "org.hics.files.chown" and flags == 1, "action or interaction")
        require(details == {"uid": "2102", "gid": "2102", "recursive": str(int(i >= 4))}, "details")
        require(token and token not in tokens, "empty or reused cancellation token")
        tokens.append(token)
    require(events[3]["payload"]["data"] == [tokens[2]], "wrong polkit cancellation token")
    require("password check failed for user (root)" in text and
            f"FAILED to authenticate to gain authorization for action org.hics.files.chown for system-bus-name:{subjects[1]} " in text,
            "no correlated PAM denial")
    return subjects


if __name__ == "__main__":
    log = Path(sys.argv[1]).read_text(errors="replace")
    checked = verify(log)
    print("PASS ownership KVM, 17 calls, 6 matching authorization subjects, PAM denial and correlated cancellation", *checked)
