"""Offline transcript mutations for held GUI actions. No app or fixture is run."""
from pathlib import Path
import tempfile
import unittest

from ux import action_evidence, split_evidence


class Actions(unittest.TestCase):
    def test_split_capture_rejects_mixed_panes_and_late_frames(self):
        with tempfile.TemporaryDirectory() as root:
            for side in (1, 2):
                for mode in (1, 2, 3, 4):
                    work = Path(root) / str(10 * side + mode)
                    work.mkdir()
                    deferred = f"DEFERRED F5 during sort pane={side}\n"
                    frame = "UX003 ready_ns=175000000 frame_ns=200000000\n"
                    event = "refresh" if mode >= 3 else "listing"
                    action = "button" if mode in (1, 3) else "escape"
                    log = frame + f"CANCEL_ACTION {event} {action}\n"
                    if mode >= 3:
                        for marker in ("armed", "blocked", "release", "released"):
                            (work / ("retry-" + marker)).touch()
                        log = deferred + log + "PASS F5 retry read after cancellation\n"
                    log += f"PASS isolated pane={side} mode={mode}\n"
                    self.assertEqual(split_evidence(work, log), (175000000, 200000000))
                    for bad in (log.replace("200000000", "200000001"), log.replace("175000000", "174999999"),
                                log.replace(f"pane={side}", f"pane={3-side}"), log + frame,
                                log.removeprefix(deferred) if mode >= 3 else deferred + log,
                                log.replace(frame, "") + frame):
                        with self.subTest(side=side, mode=mode, bad=bad), self.assertRaises(ValueError):
                            split_evidence(work, bad)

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
