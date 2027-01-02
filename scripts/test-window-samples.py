"""Offline regression tests for the two local window measurements."""
from contextlib import redirect_stderr, redirect_stdout
from io import BytesIO, StringIO
import json
from pathlib import Path
import unittest
import runpy
import subprocess
from unittest.mock import Mock, call, patch

from window_samples import MARKER, main, validate


def series(entries=0, delay=0):
    # Reverse the order, with the two central values straddling the threshold.
    samples = [dict(first_ms=i, ready_ms=104.5+i+delay) for i in range(30, 0, -1)]
    return dict(entries=entries, samples=samples, reference=False, exceeded=delay > 0,
                profile="wayland-opengl", gl_renderer="test", output=dict(window_dpr=1),
                medians=dict(first_ms=15.5, ready_ms=120+delay))


class WindowSamples(unittest.TestCase):
    def test_unresponsive_parent(self):
        stop = runpy.run_path(str(Path(__file__).with_name("test-live-window.py")))["stop_parent"]
        parent = Mock()
        parent.poll.return_value = None
        parent.wait.side_effect = [subprocess.TimeoutExpired("app", 5), -9]
        reap = Mock()
        with patch.dict(stop.__globals__, reap=reap):
            stop(parent)
        self.assertEqual(parent.mock_calls, [call.poll(), call.terminate(),
                         call.wait(timeout=5), call.kill(), call.wait()])
        reap.assert_called_once_with()

    def run_pair(self, first, second):
        with patch.object(Path, "open", side_effect=[BytesIO(x.encode()) for x in (first, second)]), redirect_stdout(StringIO()):
            return main(["empty.log", "large.log"])

    def test_renderer_fallback(self):
        for change in (dict(profile="software"), dict(gl_renderer=" "), dict(cold_child_cache=True), dict(output={})):
            data = series()
            data.update(change)
            with self.assertRaises(ValueError):
                validate(json.dumps(data), 0)
        empty = json.dumps(series())
        large = json.dumps(series(10000)).replace('"test"', '"other"')
        with redirect_stderr(StringIO()), self.assertRaises(SystemExit) as error:
            self.run_pair(empty, large)
        self.assertEqual(error.exception.code, 2)

    def test_display_change(self):
        with redirect_stderr(StringIO()), self.assertRaises(SystemExit) as error:
            self.run_pair(json.dumps(series()), json.dumps(series(10000) | dict(output=dict(window_dpr=1.5))))
        self.assertEqual(error.exception.code, 2)

    def test_limit_and_overruns(self):
        for a, b in ((0, 0), (0, .125), (.125, 0), (1, 1)):
            empty = MARKER + "\n" + json.dumps(series(0, a)) + "\n"
            self.assertEqual(self.run_pair(empty, json.dumps(series(10000, b))), int(a+b > 0))

    def test_duplicate_size_and_bad_second_after_overrun(self):
        for delay in (0, 1):
            report = json.dumps(series(0, delay))
            with redirect_stderr(StringIO()), self.assertRaises(SystemExit) as error:
                self.run_pair(report, report)
            self.assertEqual(error.exception.code, 2)

    def test_invalid_profiles_and_counts(self):
        data = series()
        rows = data["samples"]
        for change in (dict(entries=False), dict(entries=0.), dict(entries=1),
                       dict(reference=True), dict(reference=0), dict(exceeded=0),
                       dict(exceeded=True), dict(samples=rows[:29]), dict(samples=rows+rows[:1]),
                       dict(samples=None), dict(medians={}), dict(medians=dict(first_ms=15, ready_ms=120))):
            with self.subTest(key=next(iter(change))), self.assertRaises(ValueError):
                validate(json.dumps(data | change), 0)

    def test_invalid_samples(self):
        for bad in (False, True, 0, -1, "1", None, float("nan"), float("inf"), 500):
            data = series()
            data["samples"][-1]["first_ms"] = bad
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                validate(json.dumps(data), 0)

    def test_hidden_overrun_and_malformed_output(self):
        report = json.dumps(series(0, 1) | dict(exceeded=False))
        good = json.dumps(series())
        for text in ("", report, good+"\n"+good, "error "+MARKER+"\n"+good,
                     good.replace('"entries": 0', '"entries": 1, "entries": 0')):
            with self.assertRaises(ValueError):
                validate(text, 0)


if __name__ == "__main__":
    unittest.main()
