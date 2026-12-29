"""Small synthetic fixtures for the long-copy evidence reader. No Qt process."""
import os
from pathlib import Path
import tempfile
import unittest

from copy_cancel_fixture import verify


LOG = """UX003 copy button ready_ns=100 frame_ns=200000000
PASS: long copy paused at 5/11
PASS: reopened background copy
PASS: long copy resumed after 2000 ms pause
PASS copyCancel pressed after resume processed=6
PASS copyCancel terminal retry copied=6
PASS: long copy pause/cancel: paused at 5/11, held 2000 ms, resumed, cancelled at 7/11; phase 4 partial report
"""


class CopyCancellation(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory(dir=os.environ["TMPDIR"])
        self.addCleanup(directory.cleanup)
        self.home = Path(directory.name)
        self.folder = self.home / "folder"
        self.folder.mkdir()
        (self.home / "file2.txt").write_bytes(b"second file")
        (self.home / "file10.txt").write_bytes(b"#!/bin/sh\n")
        for i in range(8):
            name = f"payload-{i:04}.bin"
            data = bytes([0, i]) * 8192
            (self.home / name).write_bytes(data)
            if i < 6:
                (self.folder / name).write_bytes(data)

    def test_deadline_and_report(self):
        markers = verify(self.home, 8, LOG)
        self.assertEqual(markers[0], LOG.splitlines()[0], "200 ms is inclusive")
        self.assertIn("sources=10 copied=6", markers[1], "measured source and output counts")

    def test_missing_duplicate_late_or_inconsistent(self):
        for line in LOG.splitlines():
            for replacement in ("", line + "\n" + line):
                with self.subTest(line=line, replacement=replacement), self.assertRaises(ValueError):
                    verify(self.home, 8, LOG.replace(line, replacement))
        for old, new in (("200000000", "200000001"), ("100 ", "0 "), ("100 ", "200000001 "),
                         ("copy button", "copy escape"), ("2000 ms pause", "1999 ms pause"),
                         ("processed=6", "processed=5"), ("copied=6", "copied=7"),
                         ("phase 4", "phase 3"), ("7/11", "11/11")):
            with self.subTest(old=old, new=new), self.assertRaises(ValueError):
                verify(self.home, 8, LOG.replace(old, new))
        with self.assertRaises(ValueError):
            verify(self.home, 8, "\n".join(reversed(LOG.splitlines())))

    def test_damage_and_staging(self):
        for file in (self.home / "payload-0007.bin", self.folder / "payload-0000.bin",
                     self.home / "file2.txt"):
            data = file.read_bytes()
            file.write_bytes(data[:-1])
            with self.subTest(file=file), self.assertRaises(ValueError):
                verify(self.home, 8, LOG)
            file.write_bytes(data)
        (self.folder / ".hics-copy-stale").mkdir()
        with self.assertRaises(ValueError):
            verify(self.home, 8, LOG)

    def test_link_in_place_of_copy(self):
        path = self.folder / "payload-0001.bin"
        for link in (path.hardlink_to, path.symlink_to):
            path.unlink()
            link(self.home / path.name)
            with self.assertRaises(ValueError):
                verify(self.home, 8, LOG)


if __name__ == "__main__":
    unittest.main()
