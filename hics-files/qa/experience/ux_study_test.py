"""Only synthetic records in temporary test directories."""
import csv
import io
import tempfile
import unittest
from contextlib import redirect_stdout
from pathlib import Path

import ux_study as study


class StudyTest(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name) / "kit"
        study.prepare(self.root, 6)
        self.path = self.root / "observations.csv"

    def test_isolated_copies_and_order(self):
        with self.path.open(encoding="utf-8") as stream:
            rows = list(csv.DictReader(stream))
        self.assertEqual(len(rows), 180)
        for group in ("daily", "novice"):
            orders = []
            for n in range(1, 7):
                participant = f"{group}-{n:03}"
                order = tuple(r["app"] for r in rows if r["participant"] == participant
                              and r["task"] == "version")
                orders.append(order)
                folders = [self.root / participant / app for app in order]
                for file in folders[0].rglob("*"):
                    if file.is_file():
                        copies = [folder / file.relative_to(folders[0]) for folder in folders]
                        self.assertEqual(len({f.stat().st_ino for f in copies}), 3)
                        self.assertEqual(len({f.read_bytes() for f in copies}), 1)
                self.assertEqual(len(list((folders[0] / "photos").glob("*.jpg"))), 20)
            self.assertCountEqual(orders, study.ORDERS)
        with self.assertRaises(FileExistsError):
            study.prepare(self.root, 6)
        with self.assertRaisesRegex(ValueError, "no participant"):
            study.report(self.path)

    def simulate(self, loss):
        with self.path.open("w", encoding="utf-8", newline="") as stream:
            writer = csv.DictWriter(stream, fieldnames=study.COLUMNS)
            writer.writeheader()
            for n, elapsed in enumerate((5, 15, 99)):
                row = dict.fromkeys(study.METRICS, 0)
                row.update(participant=f"test{n}", group="daily", app="DPFM", task="photos",
                           seconds=elapsed, success=int(n < 2), help=int(n == 1), loss=loss)
                writer.writerow(row)
        with redirect_stdout(io.StringIO()) as output:
            study.report(self.path)
        return output.getvalue()

    def test_report_and_loss(self):
        self.assertIn("unassisted 1 successful_median_s 10.0", self.simulate(0))
        with self.assertRaisesRegex(SystemExit, "STOP"):
            self.simulate(1)


if __name__ == "__main__":
    unittest.main()
