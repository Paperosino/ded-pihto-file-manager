"""Synthetic post-exit checks for the two Places keyboard phases."""
from contextlib import redirect_stdout
import io
from pathlib import Path
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "qa/keyboard"))
import bookmarks


class Bookmarks(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.base = Path(tmp.name)
        config = self.base / "edit/config/hics-fm"
        config.mkdir(parents=True)
        for file, text in (("child/nested.txt", "nested\n"), ("second/other.txt", "second\n")):
            path = self.base / "home" / file
            path.parent.mkdir(parents=True)
            path.write_text(text)
        for phase, marker in bookmarks.EVENTS.items():
            (self.base / f"{phase}.log").write_text(marker + "\n")
        bookmarks.run(self.base, "prepare")
        self.path = config / "bookmarks.toml"
        self.mask = config / "places-sections"
        self.mask.write_bytes(bytes([1, 2]))
        self.initial = self.path.read_text()
        self.saved = self.initial.replace('label = "second"', 'label = "renamed"').replace("order = 0", "order = 2")
        self.path.write_text(self.saved)

    def verify(self, phase="edit"):
        with redirect_stdout(io.StringIO()):
            bookmarks.run(self.base, phase)

    def test_edit(self):
        self.verify()
        for bad in (self.initial, self.saved.replace("order = 2", "order = 0"),
                    self.saved.replace("order = 2", "order = 1"),
                    self.saved.replace("/home/child", "/home/second"),
                    self.saved.replace('id = "second"', 'id = "other"')):
            self.path.write_text(bad)
            with self.assertRaises(ValueError):
                self.verify()

    def test_restore(self):
        self.mask.write_bytes(bytes([1, 0]))
        with self.assertRaises(ValueError):
            self.verify("reopen")
        self.path.write_text('version = 1\n[[bookmark]]' + self.saved.split("[[bookmark]]")[-1])
        self.verify("reopen")
        (self.base / "home/child/nested.txt").write_bytes(b"")
        with self.assertRaisesRegex(ValueError, "target"):
            self.verify("reopen")

    def test_mask_and_log(self):
        for bad in (b"", bytes([1, 0]), bytes([1, 3]), bytes([2, 2])):
            self.mask.write_bytes(bad)
            with self.assertRaisesRegex(ValueError, "section"):
                self.verify()
        self.mask.write_bytes(bytes([1, 2]))
        log = self.base / "edit.log"
        for bad in (log.read_text() * 2, "", bookmarks.EVENTS["reopen"]):
            log.write_text(bad)
            with self.assertRaisesRegex(ValueError, "observation"):
                self.verify()


if __name__ == "__main__":
    unittest.main()
