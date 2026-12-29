"""Negative controls for the four hard refresh transcripts. No GUI."""
from pathlib import Path
import runpy
import unittest

events = runpy.run_path(str(Path(__file__).with_name("hard.py")))["events"]


class HardRefreshEvidence(unittest.TestCase):
    def test_action_selection_and_order(self):
        for mode, selected, action in (
            (6, 0, "button"), (7, 0, "escape"), (8, 1, "button"), (9, 1, "escape")
        ):
            with self.subTest(mode=mode):
                rows = [
                    "UX003 ready_ns=180000000 frame_ns=190000000",
                    f"CANCEL_ACTION hard-refresh {action}",
                    f"PASS hard refresh cancel retained snapshot selected={selected}",
                    f"PASS hard refresh retry applied once selected={selected}",
                ]
                log = "PASS attached Fatal model tester\n" + "\n".join(rows)
                events(mode, log)
                invalid = [
                    log.replace("hard-refresh", "refresh"),
                    log.replace(action, "escape" if action == "button" else "button"),
                    log.replace(f"selected={selected}", f"selected={1-selected}"),
                    log + "\nPASS F5 retry read after cancellation",
                    "\n".join(rows[:2] + rows[2:][::-1]),
                ]
                for index in range(len(rows)):
                    invalid.append("\n".join(rows[:index] + rows[index+1:]))
                    invalid.append("\n".join(rows[:index+1] + rows[index:]))
                for candidate in invalid:
                    with self.assertRaises(ValueError, msg=candidate):
                        events(mode, candidate)


if __name__ == "__main__":
    unittest.main()
