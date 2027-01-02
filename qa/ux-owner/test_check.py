"""Parser controls only. Use the existing descriptor record, never run a guest."""
import json
from pathlib import Path
import re
import unittest

from check import verify


class CancelEvidence(unittest.TestCase):
    def setUp(self):
        path = Path(__file__).resolve().parents[2] / "docs/implementation/audits/OWNER-FD-GUI-KVM-bf6ed6b9.txt"
        log = path.read_text()
        request, auth = [json.loads(row) for row in log.splitlines() if row.startswith('{"type":"method_call"')]
        node = re.search(r"^GUI before (\d+:\d+) ", log, re.M)[1]
        stamp = auth["timestamp-realtime"]
        stop = dict(request, member="Cancel", payload=None)
        stop["timestamp-realtime"] = stamp + 600_000
        revoke = dict(auth, member="CancelCheckAuthorization",
                      payload={"type": "s", "data": [auth["payload"]["data"][4]]})
        revoke["timestamp-realtime"] = stamp + 650_000
        self.events = [request, auth, stop, revoke]
        self.stat = f"Inode: {node.split(':')[1]}   Type: regular    Mode:  0644\nUser:  2101   Group:  2101\n"
        self.header = f"""Detected virtualization kvm.
GUI before {node} 2101:2101
PASS active-local-session
UX003 owner stop ready_ns=1000000 frame_ns=200000000
OWNER prompt_held_ms=500
PASS ownership guest GUI stopped changed=0 errors=0 closed
GUI after {node} 2101:2101
OWNERSHIP_GUI_CANCEL_PASS
"""

    def log(self):
        return self.header + "\n".join(json.dumps(e, separators=(",", ":")) for e in self.events)

    def test_limit(self):
        verify(self.log(), b"second file", self.stat)

    def test_bad_evidence(self):
        for old, new in (("frame_ns=200000000", "frame_ns=200000001"),
                         ("ready_ns=1000000", "ready_ns=0"),
                         ("held_ms=500", "held_ms=499"), ("changed=0", "changed=1"),
                         ("GUI after", "missing"), ("2101:2101", "2102:2102"),
                         ("OWNER prompt_", "OWNER prompt_held_ms=500\nOWNER prompt_")):
            with self.subTest(field=old), self.assertRaises(ValueError):
                verify(self.log().replace(old, new, 1), b"second file", self.stat)
        for payload, stat in ((b"second filE", self.stat), (b"second file", self.stat.replace("2101", "2102"))):
            with self.subTest(stat=stat), self.assertRaises(ValueError):
                verify(self.log(), payload, stat)

    def test_wrong_bus(self):
        for row, key, wrong in ((2, "sender", ":8.88"), (2, "member", "Chown"),
                                (2, "timestamp-realtime", self.events[1]["timestamp-realtime"] + 499999),
                                (3, "payload", {"data": ["unrelated"]}),
                                (3, "destination", ":8.81")):
            previous = self.events[row][key]
            self.events[row][key] = wrong
            with self.subTest(field=key), self.assertRaises(ValueError):
                verify(self.log(), b"second file", self.stat)
            self.events[row][key] = previous


if __name__ == "__main__":
    unittest.main()
