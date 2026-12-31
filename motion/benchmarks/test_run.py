import csv
import json
from pathlib import Path
import tempfile
import unittest
from audit import audit
from pacing import intervals, stats
from cpu import samples, summary
from response import first_change, summarize
from run import inspect


def trace(mode):
    return [dict(width="1920", height="1080", hz="60", dpr="1", start="1",
                 input="11", model="12", tick=str(i), submitted=str(10 + i * 10),
                 settled=str(int(i >= (1 if mode == "Off" else 4))),
                 extent=str(512 if i >= (1 if mode == "Off" else 4) else 92 + i))
            for i in range(81)]


class Pacing(unittest.TestCase):
    def test_keep_repeats(self):
        rows = trace("Full")
        rows.insert(1, dict(rows[0], submitted="15"))
        rows.insert(3, dict(rows[2], submitted="22"))
        self.assertEqual(intervals(rows, True), [5, 5, 2, 8, 10, 10])
        self.assertEqual(len(intervals(rows)), 82)
        with self.assertRaises(ValueError):
            intervals(rows[:4], True)
        with self.assertRaises(ValueError):
            intervals(rows[2:])

    def test_strict_threshold(self):
        base = [25_000_000]*990 + [25_000_001]*10
        self.assertEqual(stats(base, 60)["slow"], 10)
        self.assertTrue(stats(base, 60)["within_budget"])
        self.assertFalse(stats(base+[26_000_000], 60)["within_budget"])
        with self.assertRaises(ValueError):
            stats(base[1:], 60)


class Response(unittest.TestCase):
    def test_change(self):
        rows = trace("Full")
        marker = ["target_applied=Full,11,12"]
        rows[1]["extent"] = "92"
        rows[2].update(sync="21", render_begin="24", render_end="26")
        parts = first_change(rows, marker, "Full")
        self.assertEqual(parts, dict(input_model=1, model_sync=9, sync_render=3,
                                    render=2, render_submit=4, model_submit=18, total=19))
        for bad in ([], marker*2, ["target_applied=Off,11,12"]):
            with self.assertRaises(ValueError):
                first_change(rows, bad, "Full")
        for change in (dict(sync="10"), dict(render_end="31"), dict(extent="0")):
            with self.assertRaises(ValueError):
                first_change(rows[:2]+[dict(rows[2], **change)], marker, "Full")
        with self.assertRaises(ValueError):
            first_change(rows[:2], marker, "Full")

    def test_budget(self):
        values = [dict(total=20_000_000)]*29 + [dict(total=50_000_000)]
        self.assertTrue(summarize(values, 100)["within_budget"])
        self.assertFalse(summarize(values, 144)["within_budget"])
        with self.assertRaises(ValueError):
            summarize(values[:-1], 60)


class Cpu(unittest.TestCase):
    def test_population(self):
        rows = ["cpu_scope=gui-afterAnimating-v1 tiles=32 qt=6.12.1",
                "cpu_ns=0,50", "cpu_ns=1,900", "cpu_ns=1,60", "cpu_end=3,1"]
        self.assertEqual(samples(rows, "Full")[1:], ([900], [50, 60]))
        idle_zero = [rows[0], "cpu_ns=0,0", *rows[2:]]
        self.assertEqual(samples(idle_zero, "Full")[2], [0, 60])
        for bad in (rows[:-1], rows[1:], rows + rows[-1:], rows[:1] + rows[2:],
                    [rows[0].replace("32", "31"), *rows[1:]],
                    [*rows[:2], "cpu_ns=2,900", *rows[3:]],
                    [*rows[:2], "cpu_ns=1,0", *rows[3:]],
                    [*rows[:2], "cpu_ns=1,-1", *rows[3:]]):
            with self.assertRaises(ValueError):
                samples(bad, "Full")
        with self.assertRaises(ValueError):
            samples(rows, "Off")

    def test_tail(self):
        self.assertEqual(summary(range(1001, 0, -1))["p99_ns"], 991)
        self.assertEqual(summary(range(1, 1001))["p95_ns"], 950)
        with self.assertRaises(ValueError):
            summary(range(999))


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
