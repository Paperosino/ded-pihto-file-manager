"""Synthetic reports for the offline series validator only."""
import json
from pathlib import Path
import tempfile
import unittest

from startup_reports import SERIES, audit, over_budget


def report(index, dpr):
    samples, warmups = [], []
    for group, (count, nav) in enumerate(((0, False), (10000, False), (10000, True))):
        base = (1 + index * 120 + group * 40) * 10**9
        warmups.append(dict(start_ns=base, end_ns=base + 3 * 10**9, rows=count, navigation=nav))
        for i in range(30):
            start = base + (4+i) * 10**9
            row = dict(rss_kib=81920, final_kib=82432, rows=count, navigation=nav, platform="wayland", window_dpr=dpr,
                       qt_version="6.9.3", gl_renderer="NVIDIA GeForce RTX 3080/PCIe/SSE2",
                       graphics_api="opengl", exec_ns=start, first_swap_ns=start+200_000_000,
                       quit_requested_ns=start+700_000_000, exit_observed_ns=start+800_000_000,
                       swap_ms=200, ready_ms=300, tab_ms=180 if count else 80)
            if nav:
                row.update(first_content_ms=32, batch_ms=list(range(16, 161, 16)))
            if not count:
                row.update(input_ns=start+320_000_000, response_ns=start+400_000_000,
                           input_ms=320, response_ms=400)
            samples.append(row)
    return dict(binary_sha256="a"*64, quick=False, reference=False, profile="wayland-opengl",
                warmups=warmups, samples=samples, exceeded=["large_tab_ms"],
                values=dict(startup_ms=200, interactive_ms=400, empty_tab_ms=80, large_tab_ms=180,
                            navigation_first_ms=32, navigation_full_ms=180))


class Reports(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.directory = Path(temp.name)
        self.paths = []
        for i, (fs, screen, dpr) in enumerate(SERIES):
            path = self.directory / f"{fs}-{screen}-{dpr}.json"
            path.write_text(json.dumps(report(i, dpr)))
            self.paths.append(path)

    def test_complete(self):
        result = audit(self.directory, "a"*64)
        self.assertEqual(len(result), 12)
        self.assertFalse(over_budget(result))
        data = report(0, 1)
        for row in data["samples"][:30]:
            row.update(response_ms=401, response_ns=row["exec_ns"] + 401_000_000, tab_ms=81)
        data["values"].update(interactive_ms=401, empty_tab_ms=81)
        data["exceeded"].insert(0, "interactive_ms")
        self.paths[0].write_text(json.dumps(data))
        self.assertTrue(over_budget(audit(self.directory, "a"*64)))
        with self.assertRaisesRegex(ValueError, "binary"):
            audit(self.directory, "b"*64)
        self.paths[-1].unlink()
        with self.assertRaises(FileNotFoundError):
            audit(self.directory, "a"*64)

    def test_reuse_combined_window_series(self):
        from perf177 import compare

        digest, revision = "a"*64, "b"*40
        for i, (fs, screen, dpr) in enumerate(SERIES):
            width, height = map(int, screen.split("x"))
            output = dict(width=width, height=height, hz=60, scale=1, window_dpr=dpr, qt="6.9.3")
            tabs = report(i, dpr)
            for row in tabs["samples"]:
                row["output"] = output
                if row["rows"] and not row["navigation"]:
                    row.update(input_ns=row["exec_ns"] + 320_000_000, input_ms=320,
                               response_ns=row["exec_ns"] + 500_000_000, response_ms=500)
            windows = [dict(entries=n, reference=False, output=output, profile=tabs["profile"],
                            gl_renderer=tabs["samples"][0]["gl_renderer"], exceeded=True,
                            medians=dict(first_ms=50, ready_ms=140),
                            samples=[dict(first_ms=50, ready_ms=140) for _ in range(30)])
                       for n in (0, 10000)]
            env = dict(dirty=False, sha=revision, binary_sha256=digest, fs=fs, qt="6.9.3",
                       kernel="fixture", rust="fixture", cpu="fixture", disk="fixture")
            combined = dict(requirement="REQ-PERF-177", reference=False, environment=env,
                            windows=windows, tabs=tabs, **compare(windows, tabs))
            self.paths[i].write_text(json.dumps(combined))

        def run():
            return audit(self.directory, digest, perf177_revision=revision)

        self.assertTrue(combined["exceeded"])
        self.assertFalse(over_budget(run()))
        with self.assertRaisesRegex(ValueError, "revision"):
            audit(self.directory, digest, perf177_revision="d"*40)
        self.paths[-1].write_bytes(self.paths[2].read_bytes())
        with self.assertRaisesRegex(ValueError, "filename"):
            run()
        combined["results"]["window_0"]["median_ms"] = 1
        self.paths[-1].write_text(json.dumps(combined))
        with self.assertRaisesRegex(ValueError, "summary"):
            run()

    def test_reuse(self):
        self.paths[3].write_bytes(self.paths[0].read_bytes())
        with self.assertRaisesRegex(ValueError, "reused"):
            audit(self.directory, "a"*64)

    def test_diagnostic(self):
        for change in (dict(gl_renderer="llvmpipe"), dict(gl_renderer="NVIDIA GeForce RTX 3080 Ti"),
                       dict(window_dpr=1.5), dict(qt_version="6.10.0")):
            data = report(0, 1)
            for row in data["samples"]:
                row.update(change)
            self.paths[0].write_text(json.dumps(data))
            with self.assertRaisesRegex(ValueError, "DPR, Qt version or renderer"):
                audit(self.directory, "a"*64)
        self.paths[0].write_text('{"quick":false,"quick":true}')
        with self.assertRaisesRegex(ValueError, "duplicate JSON"):
            audit(self.directory, "a"*64)


if __name__ == "__main__":
    unittest.main()
