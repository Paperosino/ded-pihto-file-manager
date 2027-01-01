"""Synthetic traces only. No display configuration changes or physical verdicts."""
import csv
import json
from pathlib import Path
import tempfile
import unittest

from audit import audit
from refresh import report
from run import inspect
from test_run import trace


def fixture(root, pairs=30, moving=40, reference=False, slow=0):
    for reduced in (False, True):
        directory = root / ("reduced" if reduced else "pairs")
        directory.mkdir()
        info = dict(cold=None, rehearsal=False, diagnostic=False, platform="wayland",
                    high_refresh=not reference, sha256="a"*64, reduced=reduced)
        (directory/"environment.json").write_text(json.dumps(info))
        counts = {"Reduced": 2400} if reduced else {"Full": moving*pairs, "Off": 80*pairs}
        (directory/"counts.json").write_text(json.dumps(counts))
        for i in range(35 if reduced else 5+2*pairs):
            pair, pos = divmod(i-5, 2)
            full = not reduced and (i % 2 == 0 if i < 5 else pair % 2 == pos)
            mode = "Reduced" if reduced else "Full" if full else "Off"
            stem = f"warm-{i}" if i < 5 else f"control-{i-5:02}" if reduced else f"{'pair' if pair < 30 else 'extra'}-{pair:02}"
            path = directory/f"{stem}-{mode}.csv"
            base = (i + (5+2*pairs) * reduced) * 100_000_000
            rows = trace("Full" if full else "Off")
            for j, row in enumerate(rows):
                for key in ("start", "input", "model", "submitted"):
                    row[key] = str(base + int(row[key]))
                row.update(dpr="1.25", hz="119.930", sync=base+13, render_begin=base+14,
                           render_end=base+15)
                if reference:
                    row.update(dpr="1", hz="60")
                    if full and 0 <= pair < slow and j >= 2:
                        row["submitted"] = str(int(row["submitted"]) + 26_000_000)
                if full and 0 < j <= moving:
                    row.update(settled=0, extent=92+j)
            with path.open("w") as stream:
                writer = csv.DictWriter(stream, fieldnames=rows[0])
                writer.writeheader()
                writer.writerows(rows)
            log = ["platform=wayland", f"target_applied={mode},{base+11},{base+12}",
                   "cpu_scope=gui-afterAnimating-v1 tiles=32 qt=6.12.1"]
            log.extend(f"cpu_ns={min(j, moving) if full else 0},10" for j in range(81))
            log.append(f"cpu_end=81,{moving if full else 0}")
            path.with_suffix(".log").write_text("\n".join(log))


class Refresh(unittest.TestCase):
    def test_reference_tail(self):
        import pacing
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            fixture(root, pairs=40, moving=25, reference=True)
            data = pacing.report(root, False)
            morph = data["intervals"]["Full_morph"]
            self.assertEqual(morph["primary"]["n"], 30*26)
            self.assertEqual(morph["extra_n"], 10*26)
            self.assertEqual(morph["n"], 1040)
            self.assertEqual(data["intervals"]["Full"]["n"], 2400)
            self.assertTrue(data["reference_pass"])

    def test_tail_cannot_hide_primary_failure(self):
        import pacing
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            fixture(root, pairs=40, moving=25, reference=True, slow=8)
            data = pacing.report(root, False)
            morph = data["intervals"]["Full_morph"]
            self.assertTrue(morph["within_budget"])
            self.assertFalse(morph["primary"]["within_budget"])
            self.assertFalse(data["reference_pass"])

    def test_strict_display(self):
        for hz, scale in [(119.93, 1.25), (143.99, 1.5)]:
            rows = [dict(row, hz=str(hz), dpr=str(scale)) for row in trace("Full")]
            self.assertEqual(inspect(rows, "Full", False, True), 3)
            with self.assertRaises(ValueError):
                inspect(rows, "Full", False)
        for hz, scale in [(60, 1.25), (165, 1.25), (120, 1), (144, 2), (120, 0), (144, float("nan"))]:
            with self.assertRaises(ValueError):
                inspect([dict(row, hz=str(hz), dpr=str(scale)) for row in trace("Off")],
                        "Off", False, True)

    def test_full_series(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            fixture(root)
            result = report(root)
            self.assertFalse(result["reference_pass"])
            self.assertAlmostEqual(result["period_ns"], 1e9/119.93)
            self.assertAlmostEqual(result["intervals"]["Full"]["periods"]["p99"], 10*119.93/1e9)
            self.assertEqual(result["gui"]["full"]["n"], 1200)
            self.assertEqual(result["response"]["Reduced"]["p95_ns"]["total"], 9)
            with self.assertRaises(ValueError):
                audit(root/"pairs")
            path = root/"pairs/pair-02-Off.csv"
            path.write_text(path.read_text().replace("119.930", "143.990"))
            with self.assertRaisesRegex(ValueError, "mixed screens"):
                report(root)


if __name__ == "__main__":
    unittest.main()
