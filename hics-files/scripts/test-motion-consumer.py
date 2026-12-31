"""Controls for the isolated consumer budget runner."""
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import motion_consumer as bench
from view_profile import motion_environment


class MotionConsumer(unittest.TestCase):
    def test_isolated_mode(self):
        with patch.dict(os.environ, {"HICS_FM_REDUCED_MOTION": "1"}, clear=True):
            self.assertEqual(motion_environment(), {})
            for mode, value in (("Full", "0"), ("Off", "1")):
                os.environ["HICS_BENCH_MOTION"] = mode
                self.assertEqual(motion_environment(), {
                    "HICS_FM_REDUCED_MOTION": value, "HICS_BENCH_MOTION": mode})
            os.environ["HICS_BENCH_MOTION"] = "unknown"
            with self.assertRaises(ValueError):
                motion_environment()

    def test_incomplete_or_slow_never_pass(self):
        with tempfile.TemporaryDirectory() as tmp:
            executable = Path(tmp) / "fixture"
            executable.write_bytes(b"fixture")
            for expected, first in [(2, ValueError("missing frame")),
                                    (1, {"menu": {"exceeded": True}}),
                                    (0, {"menu": {"exceeded": False}})]:
                folder = Path(tmp) / str(expected)
                argv = ["bench", str(executable), str(folder), "--sha256", bench.digest(executable),
                        "--wayland", "/test", "--size", "1920x1080", "--only", "actions"]
                with patch("sys.argv", argv), patch.object(Path, "is_socket", return_value=True), \
                        patch.object(bench, "run", side_effect=[first, {}]) as run:
                    self.assertEqual(bench.main(), expected)
                    self.assertEqual([call.args[1] for call in run.call_args_list], ["Full", "Off"])


if __name__ == "__main__":
    unittest.main()
