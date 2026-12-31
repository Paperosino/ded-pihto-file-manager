import csv
import json
from pathlib import Path
import tempfile
import unittest
from audit import audit
from run import inspect


def trace(mode):
    return [dict(width="1920", height="1080", hz="60", dpr="1", start="1",
                 input="11", model="12", tick=str(i), submitted=str(10 + i * 10),
                 settled=str(int(i >= (1 if mode == "Off" else 4))),
                 extent=str(512 if i >= (1 if mode == "Off" else 4) else 92 + i))
            for i in range(81)]


class Frames(unittest.TestCase):
    def test_control_repeated_submissions(self):
        rows = trace("Off")
        rows.insert(1, dict(rows[0], submitted="11"))
        rows.insert(3, dict(rows[2], submitted="21"))
        self.assertEqual(inspect(rows, "Off", False), 80)

    def test_active_only(self):
        rows = trace("Full")
        rows.insert(2, dict(rows[1], submitted="21"))
        self.assertEqual(inspect(rows, "Full", False), 3)
        rows[2]["extent"] = "93.5"
        self.assertEqual(inspect(rows, "Full", False), 4)

    def test_rejections(self):
        for change in (dict(extent="nan"), dict(tick="0"), dict(submitted="20"),
                       dict(settled="2"), dict(start="2"), dict(model="32")):
            with self.subTest(change=change):
                rows = trace("Full")
                rows[2].update(change)
                with self.assertRaises(ValueError):
                    inspect(rows, "Full", False)
        for change in (dict(hz="165"), dict(hz="nan"), dict(width="800"), dict(dpr="1.25")):
            with self.subTest(change=change), self.assertRaises(ValueError):
                inspect([dict(row, **change) for row in trace("Full")], "Full", False)

    def test_mode_swap(self):
        for mode, other in (("Full", "Off"), ("Off", "Full")):
            with self.assertRaises(ValueError):
                inspect(trace(other), mode, False)


class Series(unittest.TestCase):
    def test_replay(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "environment.json").write_text(json.dumps(
                dict(rehearsal=True, diagnostic=True, cold=None)))
            for launch in range(65):
                pair, pos = divmod(launch - 5, 2)
                full = launch % 2 == 0 if launch < 5 else pair % 2 == pos
                mode = "Full" if full else "Off"
                stem = f"warm-{launch}" if launch < 5 else f"pair-{pair:02}"
                path = root / f"{stem}-{mode}.csv"
                rows = trace(mode)
                for i, row in enumerate(rows):
                    for key in ("start", "submitted", "input", "model"):
                        row[key] = str(int(row[key]) + launch * 1000)
                    if full and 0 < i <= 40:
                        row.update(extent=str(92+i), settled="0")
                with path.open("w") as stream:
                    writer = csv.DictWriter(stream, fieldnames=rows[0])
                    writer.writeheader()
                    writer.writerows(rows)
                path.with_suffix(".log").write_text("platform=offscreen")
            counts = root / "counts.json"
            counts.write_text(json.dumps(dict(Full=1200, Off=2400)))
            self.assertEqual(audit(root, True)["pairs"], 30)
            with self.assertRaises(ValueError):
                audit(root)
            counts.write_text(json.dumps(dict(Full=1201, Off=2400)))
            with self.assertRaisesRegex(ValueError, "coverage"):
                audit(root, True)
            counts.write_text(json.dumps(dict(Full=1200, Off=2400)))
            path.rename(root / "pair-30-Full.csv")
            with self.assertRaisesRegex(ValueError, "expected"):
                audit(root, True)


if __name__ == "__main__":
    unittest.main()
