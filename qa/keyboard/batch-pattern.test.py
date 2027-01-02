"""Disk and receipt checks for REQ-KBD-131 / REQ-OPS-140, without Qt."""
import json
from pathlib import Path
import runpy
import tempfile
import unittest

probe = runpy.run_path(str(Path(__file__).with_name("batch-pattern.py")))
names = probe["INPUT"]


class Checkpoints(unittest.TestCase):
    def setUp(self):
        root = Path(self.enterContext(tempfile.TemporaryDirectory(dir=Path(__file__).parent)))
        self.home = root / "home"
        self.home.mkdir()
        self.journal = root / "undo.jsonl"
        for name, data in zip(names, probe["DATA"], strict=True):
            (self.home / name).write_bytes(data)
        self.before = probe["inventory"](self.home, names)

    def change_names(self, old, new):
        for a, b in zip(old, new, strict=True):
            if a != b:
                (self.home / a).rename(self.home / b)

    def check(self, stage, receipt=b""):
        return probe["verify"](self.home, self.journal, self.case, self.before, stage, receipt)

    def rename(self, old, new, op, undo=None):
        rows = [dict(k="batch.begin", count=2, undo_of=undo)]
        for index, (a, b) in enumerate(zip(old, new, strict=True)):
            source, target = self.home / a, self.home / b
            source.rename(target)
            rows.append(dict(k="batch.plan", index=index,
                             entry=dict(source=source.as_uri(), target=target.as_uri())))
        rows.append(dict(k="batch.ready"))
        rows.extend(dict(k="step.done") for _ in range(4))
        rows.append(dict(k="op.commit", items=2))
        return b"".join(json.dumps(dict(row, op=op)).encode() + b"\n" for row in rows)

    def test_round_trip_and_corrupt_receipts(self):
        for self.case, targets in probe["OUTPUT"].items():
            with self.subTest(case=self.case):
                sources = probe["inputs"](self.case)
                self.change_names(names, sources)
                for stage in probe["stages"](self.case)[:-2]:
                    self.check(stage)
                forward = self.rename(sources, targets, 1)
                self.journal.write_bytes(forward)
                receipt = self.check("applied")
                inverse = self.rename(targets, sources, 2, 1)
                self.journal.write_bytes(forward + inverse)
                self.check("restored", receipt)
                for bad in (inverse[:-1], inverse + inverse,
                            inverse.replace(b'"undo_of": 1', b'"undo_of": 3'),
                            inverse.replace(b'"op": 2', b'"op": 1'),
                            inverse.replace((self.home / sources[0]).as_uri().encode(), b"file:///wrong.txt"),
                            inverse.replace(b"step.done", b"step.failed", 1)):
                    self.journal.write_bytes(forward + bad)
                    with self.assertRaises(ValueError):
                        self.check("restored", receipt)
                self.journal.unlink()
                self.change_names(sources, names)

    def test_wrong_effect_despite_matching_receipt_and_original_inodes(self):
        for self.case, wrong in {
            "scope": ("new.txt", "new.bin"),
            "case": ("12-ALPHA.TXT", "34-BRAVO.BIN"),
            "translit": ("12-ezh.txt", "34-shuka.bin"),
            "conflicts": ("joined", "joined (3)"),
        }.items():
            with self.subTest(case=self.case):
                sources = probe["inputs"](self.case)
                self.change_names(names, sources)
                targets = probe["OUTPUT"][self.case]
                self.journal.write_bytes(self.rename(sources, targets, 1))
                self.change_names(targets, wrong)
                with self.assertRaisesRegex(ValueError, "unexpected directory contents"):
                    self.check("applied")
                self.change_names(wrong, names)
                self.journal.unlink()

    def test_early_write(self):
        self.journal.write_bytes(b"{}\n")
        for self.case in ("regex", "case", "conflicts"):
            for stage in probe["stages"](self.case)[:-2]:
                with self.assertRaisesRegex(ValueError, "before confirmation"):
                    self.check(stage)

    def test_identical_replacement(self):
        self.case = "range"
        original = self.home / names[0]
        displaced = original.rename(self.home.parent / "displaced")
        original.write_bytes(displaced.read_bytes())
        with self.assertRaisesRegex(ValueError, "inode"):
            self.check("preview")


if __name__ == "__main__":
    unittest.main()
