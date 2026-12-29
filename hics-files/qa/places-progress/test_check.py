"""Boundary and corruption controls for the PLACES evidence reader."""
from pathlib import Path
import tempfile
import unittest

from check import OLD, document, evidence, prepare, verify, verify_summary


class Places(unittest.TestCase):
    events = ["UX003 places-pin button ready_ns=1 frame_ns=200000000",
              "PASS places pin button held_ns=200000001 stages=2 cancel and retry"]
    addition = b'''[[bookmark]]
id="new"
label="home"
uri="file:///work/home"
icon="folder"
order=20
'''

    def test_deadlines_and_routes(self):
        frame, stop = self.events
        self.assertEqual(evidence(self.events, "pin", "button"), self.events)
        for lines in ([frame.replace("200000000", "200000001"), stop],
                      [frame.replace("ready_ns=1", "ready_ns=0"), stop],
                      [frame.replace("ready_ns=1", "ready_ns=200000001"), stop],
                      [frame, stop.replace("200000001", "200000000")],
                      [frame, stop.replace("stages=2", "stages=3")],
                      [frame, stop.replace("button", "escape")], [stop, frame], [frame],
                      [frame, stop, stop], [frame, stop, "Ambiguous shortcut"]):
            with self.subTest(lines=lines), self.assertRaises(ValueError):
                evidence(lines, "pin", "button")

    def test_summary(self):
        lines = [line.replace("pin", op).replace("button", route)
                 for op in ("import", "pin", "editor", "section")
                 for route in ("button", "escape") for line in self.events]
        lines.append("PASS UX003 places-progress 8/8")
        verify_summary(lines)
        for bad in (lines[2:], lines[:-1], lines[:2] + lines, lines[:2] + lines[:2] + lines[4:],
                    lines + ["late output"]):
            with self.assertRaises(ValueError):
                verify_summary(bad)

    def test_retry(self):
        data = OLD + self.addition
        document(data, "pin")
        document(OLD, "section")
        for raw in (OLD, data + self.addition, data.replace(b"extra = 7", b""),
                    data.replace(b'"new"', b'"stable"'), data.replace(b"20", b"10"),
                    data.replace(b"/home", b"/tmp")):
            with self.subTest(raw=raw), self.assertRaises(ValueError):
                document(raw, "pin")

    def test_cancelled_bytes(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            (root / "config/hics-fm").mkdir(parents=True)
            prepare(root)
            (root / "probe.log").write_text("\n".join(self.events))
            (root / "cancelled.toml").write_bytes(OLD + b"\n")
            (root / "cancelled.sections").write_bytes(bytes([1, 0]))
            with self.assertRaisesRegex(ValueError, "cancelled.toml"):
                verify(root, "pin", "button")
            (root / "cancelled.toml").write_bytes(OLD)
            (root / "cancelled.sections").write_bytes(bytes([1, 2]))
            with self.assertRaisesRegex(ValueError, "cancelled.sections"):
                verify(root, "pin", "button")


if __name__ == "__main__":
    unittest.main()
