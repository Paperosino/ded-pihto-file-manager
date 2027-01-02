"""Only parser tests. No application measurements are produced here."""

import unittest
from verify import trace


class Contract(unittest.TestCase):
    def test_strict_trace(self):
        for action in ("button", "escape"):
            lines = [
                f"HELD search {action} pid=42 held_ns=200000001",
                f"UX003 search {action} ready_ns=1 frame_ns=200000000",
                f"CANCEL search {action} eof reaped cleared",
                f"RETRY search {action} oldhit.txt",
                f"REPLACE search {action} freshhit.txt publications=1",
                f"PASS search-cancel {action} worker-eof retry stale-reply",
            ]
            log = "\n".join(lines)
            self.assertEqual(trace(log, action, "42"), lines)
            for line in lines:
                for replacement in ("", line + "\n" + line):
                    with self.assertRaises(ValueError):
                        trace(log.replace(line, replacement), action, "42")
            for old, new in (("pid=42", "pid=43"), ("held_ns=200000001", "held_ns=200000000"),
                             ("ready_ns=1", "ready_ns=0"), ("frame_ns=200000000", "frame_ns=200000001"),
                             ("ready_ns=1", "ready_ns=200000001"), ("freshhit", "oldhit"),
                             ("publications=1", "publications=2"), ("eof reaped", "timeout"),
                             (f"RETRY search {action}", "RETRY search unknown")):
                with self.subTest(old=old, new=new), self.assertRaises(ValueError):
                    trace(log.replace(old, new), action, "42")


if __name__ == "__main__":
    unittest.main()
