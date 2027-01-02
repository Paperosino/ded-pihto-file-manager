"""Synthetic states for the post-process disk checker. No application or GUI."""
import shutil
import tempfile
import unittest
from pathlib import Path

from publication import check


class PublicationTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name) / "25"
        self.home = self.root / "home"
        self.dest = self.root / "dest"
        self.home.mkdir(parents=True)
        self.dest.mkdir()
        entries = [self.home / "a", self.home / "z", self.dest / "m"]
        for path, data in zip(entries, [b"source", b"second", b"untouched"], strict=True):
            path.write_bytes(data)
        self.root.with_suffix(".before").write_text("".join(f"{p.stat().st_ino}\n" for p in entries))

    def test_copy_requires_independent_files_and_original_neighbour(self):
        for name in ("a", "z"):
            shutil.copyfile(self.home / name, self.dest / name)
        check(self.root, "copy")
        old = self.dest / "m"
        old.rename(self.root / "displaced")
        old.write_bytes(b"untouched")
        with self.assertRaises(ValueError):
            check(self.root, "copy")

    def test_link_does_not_count_as_copy(self):
        shutil.copyfile(self.home / "a", self.dest / "a")
        (self.dest / "z").hardlink_to(self.home / "z")
        with self.assertRaises(ValueError):
            check(self.root, "copy")

    def test_partial_move_and_leftover_source_are_rejected(self):
        target = self.root / "move"
        self.dest.rename(target)
        (self.home / "a").rename(target / "a")
        with self.assertRaises(ValueError):
            check(self.root, "move")
        (self.home / "z").rename(target / "z")
        check(self.root, "move")
        (self.home / ".extra").touch()
        with self.assertRaises(ValueError):
            check(self.root, "move")


if __name__ == "__main__":
    unittest.main()
