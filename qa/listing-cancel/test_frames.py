"""Offline transcript controls for every hard and two-pane held listing."""
from pathlib import Path
import runpy
import tempfile
import unittest

here = Path(__file__).resolve().parent
ux = runpy.run_path(str(here.parent / "cancel-routes/ux.py"))


def transcript(scenario):
    side, mode = divmod(scenario, 10)
    event = "listing" if mode <= 2 else "refresh" if side else "hard-refresh"
    action = "button" if mode in (1, 3, 6, 8) else "escape"
    rows = ["PASS attached Fatal model tester"]
    if event == "refresh":
        rows.append(f"DEFERRED F5 during sort pane={side}")
    rows += [
        f"LISTING_ARMED mode={scenario} pane={side} operation={event.removeprefix('hard-')}",
        "UX003 ready_ns=175000000 frame_ns=200000000",
        f"CANCEL_ACTION {event} {action}",
    ]
    if side:
        if mode < 3:
            rows.append("PASS listing cancel and retry")
        else:
            rows += ["PASS F5 cancel retained snapshot", "PASS F5 retry read after cancellation"]
        rows.append(f"PASS isolated pane={side} mode={mode}")
    else:
        selected = int(mode >= 8)
        rows += [f"PASS hard refresh cancel retained snapshot selected={selected}",
                 f"PASS hard refresh retry applied once selected={selected}"]
    return rows


class ListingFrames(unittest.TestCase):
    def test_missing_mode(self):
        with tempfile.TemporaryDirectory(dir=here) as root:
            paths = [Path(root) / str(mode) for mode in (*ux["HARD"], *ux["SPLIT"])]
            for work in paths:
                work.mkdir()
            for work in paths:
                work.rmdir()
                with self.subTest(work=work), self.assertRaises(ValueError) as error:
                    ux["extended_frames"](Path(root))
                self.assertEqual(error.exception.args, (work,))
                work.mkdir()

    def test_owner_action_and_limits(self):
        scenarios = (6, 7, 8, 9, 11, 12, 13, 14, 21, 22, 23, 24)
        self.assertEqual((*ux["HARD"], *ux["SPLIT"]), scenarios)
        with tempfile.TemporaryDirectory(dir=here) as root:
            for scenario in scenarios:
                work = Path(root) / str(scenario)
                work.mkdir()
                for suffix in ("armed", "blocked", "release", "released"):
                    (work / ("retry-" + suffix)).touch()
                rows = transcript(scenario)
                log = "\n".join(rows)
                armed = next(line for line in rows if line.startswith("LISTING_ARMED "))
                frame = next(line for line in rows if line.startswith("UX003 "))
                verify = ux["extended_events"]
                self.assertEqual(verify(work, log), (175000000, 200000000))
                for bad in (
                    log.replace("175000000", "174999999"),
                    log.replace("200000000", "200000001"),
                    log.replace(frame, ""), log + "\n" + frame,
                    log.replace(armed, ""), log + "\n" + armed,
                    log.replace(armed, armed.replace("pane=", "pane=3")),
                    log.replace(armed, armed.replace("operation=", "operation=other")),
                    log.replace(armed + "\n" + frame, frame + "\n" + armed),
                    log.replace("CANCEL_ACTION", "UNRELATED_ACTION"),
                    "\n".join(rows[:-2] + rows[-1:]),
                ):
                    with self.subTest(scenario=scenario, bad=bad), self.assertRaises(ValueError):
                        verify(work, bad)


if __name__ == "__main__":
    unittest.main()
