"""Offline transcript mutations for held GUI actions. No app or fixture is run."""
from pathlib import Path
import tempfile
import unittest

from ux import action_evidence


class Actions(unittest.TestCase):
    def test_action_identity(self):
        for name, mode, action in (
            ("listing-cancel", 1, "listing button"), ("listing-cancel", 2, "listing escape"),
            ("mounted-cancel", 1, "listing button"), ("mounted-cancel", 2, "listing escape"),
            ("mounted-cancel", 5, "listing timeout"), ("trash-cancel", 1, "trash button"),
            ("trash-cancel", 2, "trash escape"),
        ):
            with self.subTest(name=name, mode=mode):
                event = f"CANCEL_ACTION {action}\n"
                action_evidence(Path("."), name, mode, event)
                other = "escape" if action.endswith("button") else "button"
                for bad in ("", event * 2, f"CANCEL_ACTION {action.split()[0]} {other}\n"):
                    with self.assertRaises(ValueError):
                        action_evidence(Path("."), name, mode, bad)

    def test_refresh_requires_each_barrier_and_result(self):
        with tempfile.TemporaryDirectory(dir=Path(__file__).parent) as tmp:
            work = Path(tmp)
            markers = [work / ("retry-" + suffix) for suffix in ("armed", "blocked", "release", "released")]
            for marker in markers:
                marker.touch()
            for mode, action in ((3, "button"), (4, "escape")):
                event = f"CANCEL_ACTION refresh {action}\n"
                result = "PASS F5 retry read after cancellation\n"
                log = event + result
                action_evidence(work, "listing-cancel", mode, log)
                for bad in (event, log + result, log.replace("refresh", "listing"), result):
                    with self.assertRaises(ValueError):
                        action_evidence(work, "listing-cancel", mode, bad)
                with self.assertRaises(ValueError):
                    action_evidence(work, "listing-cancel", 7 - mode, log)
                for marker in markers:
                    marker.unlink()
                    with self.assertRaises(ValueError):
                        action_evidence(work, "listing-cancel", mode, log)
                    marker.touch()


if __name__ == "__main__":
    unittest.main()
