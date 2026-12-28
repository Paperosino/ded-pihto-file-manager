"""Negative controls run on a copy of an observed guest transcript."""
import json
from pathlib import Path
import sys

from verify import verify


def rejected(text, label):
    try:
        verify(text)
    except ValueError:
        return
    raise RuntimeError(f"false positive: {label}")


def main():
    text = Path(sys.argv[1]).read_text(errors="replace")
    names = verify(text)
    events = [line for line in text.splitlines() if line.startswith('{"type":"method_call"')]
    def alter(index, edit, label):
        event = json.loads(events[index])
        edit(event["payload"]["data"])
        new = json.dumps(event, separators=(",", ":"))
        rejected(text.replace(events[index], new, 1), label)

    alter(0, lambda data: data[0][1]["name"].update(data=names[-1]), "substituted sender")
    alter(1, lambda data: data.__setitem__(1, "org.hics.files.other"), "different action")
    alter(3, lambda data: data.__setitem__(0, "unrelated"), "unrelated cancellation")
    alter(5, lambda data: data[2].update(recursive="0"), "lost recursion")
    rejected(text + events[0] + "\n", "duplicate authorization")
    rejected(text.replace("password check failed for user (root)", ""), "missing PAM denial")
    rejected(text.replace("PASS locked-session", "PASS locked-session-extra"), "prefix match")
    rejected(text.replace("partial changed=2", "partial changed=1"), "wrong partial counters")
    rejected(text.replace("OWNERSHIP_GUEST_PASS", ""), "missing independent disk check")
    rejected(text.replace("entries=200000 moved=99999", "entries=200000 moved=99998"), "disk mismatch")
    rejected(text.replace("visited=100000", "visited=100001"), "over limit")
    print("PASS 11 ownership transcript negative controls")


if __name__ == "__main__":
    main()
