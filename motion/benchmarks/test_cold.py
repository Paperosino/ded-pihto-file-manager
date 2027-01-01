import csv
import json
from pathlib import Path
import tempfile
import unittest

from cold import cold
from test_run import trace


class Cold(unittest.TestCase):
    def test_isolation(self):
        with tempfile.TemporaryDirectory() as tmp:
            full, off = (Path(tmp) / mode for mode in ("Full", "Off"))
            digest = "a" * 64
            for index, root in enumerate((full, off), 1):
                root.mkdir()
                info = dict(cold=root.name, platform="wayland", diagnostic=False,
                            rehearsal=False, reduced=False, sha256=digest, boot_id=str(index)*32)
                (root / "environment.json").write_text(json.dumps(info))
                path = root / f"cold-{root.name}.csv"
                path.with_suffix(".log").write_text("platform=wayland\n")
                rows = trace(root.name)
                with path.open("w") as stream:
                    writer = csv.DictWriter(stream, fieldnames=rows[0])
                    writer.writeheader()
                    writer.writerows(rows)
            self.assertEqual(cold(full, off, digest), {"Full": 9, "Off": 9})
            for key, value in (("boot_id", "1"*32), ("diagnostic", True),
                               ("sha256", "b"*64), ("cold", "Full")):
                with self.subTest(key=key), self.assertRaises(ValueError):
                    (off / "environment.json").write_text(json.dumps(info | {key: value}))
                    cold(full, off, digest)
            (off / "environment.json").write_text(json.dumps(info))
            (off / "pair-00-Off.csv").touch()
            with self.assertRaisesRegex(ValueError, "isolated"):
                cold(full, off, digest)
