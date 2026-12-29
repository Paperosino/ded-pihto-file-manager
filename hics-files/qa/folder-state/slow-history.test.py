"""Small in-memory mutation tests for the slow-destination journal check."""
from pathlib import Path
import runpy
import unittest

verify = runpy.run_path(str(Path(__file__).with_name("slow-history.py")))["verify"]
home = Path("/fixture/home")


class History(unittest.TestCase):
    def setUp(self):
        self.published = {"second": (8, 1, 2)}
        self.rows = []
        entries = []
        for i in range(401):
            name = f"item-{i}" if i else "first"
            target = (home / "B" / name).as_uri()
            identity = dict(device_major=8, device_minor=1, inode=i + 10)
            self.published[name] = (8, 1, i + 10)
            self.rows.extend([
                dict(k="op.begin", kind="copy", op=i + 1, source=(home / "A" / name).as_uri(),
                     target=target, copy=dict(strict_durability=True)),
                dict(k="step.done", op=i + 1, created=target, observed=identity),
                dict(k="op.commit", op=i + 1, items=1, bytes=len(f"payload {i}") if i else 10),
            ])
            entries.append(dict(target=target, identity=dict(object=identity.copy())))
        for index, chunk in enumerate((entries[:200], entries[200:])):
            self.rows.append(dict(k="copy.part", op=402, count=2, index=index, entries=chunk))

    def test_complete(self):
        verify(home, self.published, self.rows)

    def test_disk_mismatch(self):
        self.published["first"] = (8, 2, 10)
        with self.assertRaisesRegex(ValueError, "publication"):
            verify(home, self.published, self.rows)

    def test_wrong_commit(self):
        self.rows[5]["op"] = 1
        with self.assertRaisesRegex(ValueError, "transaction"):
            verify(home, self.published, self.rows)

    def test_duplicate_with_same_count(self):
        self.rows[-1]["entries"][0] = self.rows[-2]["entries"][0]
        with self.assertRaisesRegex(ValueError, "repeated"):
            verify(home, self.published, self.rows)

    def test_changed_undo_identity(self):
        self.rows[-1]["entries"][-1]["identity"]["object"]["inode"] += 1
        with self.assertRaisesRegex(ValueError, "changed"):
            verify(home, self.published, self.rows)

    def test_missing_part(self):
        with self.assertRaisesRegex(ValueError, "incomplete"):
            verify(home, self.published, self.rows[:-1])


if __name__ == "__main__":
    unittest.main()
