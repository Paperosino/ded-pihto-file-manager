"""Synthetic timing and fixture controls. Does not launch Qt Quick."""
import unittest
from check import verify
from fixtures import bmp


class Evidence(unittest.TestCase):
    def test_deadlines(self):
        for route in ("escape", "mouse"):
            log = (f"UX003 QuickView {route} ready_ns=100 frame_ns=200000000\n"
                   "REAPED /proc/12 elapsed_ns=380000000\n"
                   "SUCCESSOR blue_ns=600000000 final_ns=1450000001\n"
                   "WORKER held_ns=100000000 action_ns=320000000 eof_ns=370000000 released=0\n"
                   f"PASS QuickView {route}\n")
            verify(route, log)
            for before, after in (("frame_ns=200000000", "frame_ns=200000001"),
                                  ("released=0", "released=1"), ("320000000", "300000000"),
                                  ("380000000", "820000000"), ("600000000", "1350000000"),
                                  ("1450000001", "1450000000"), ("PASS", "FAIL")):
                with self.assertRaises(ValueError, msg=before):
                    verify(route, log.replace(before, after))
            with self.assertRaises(ValueError):
                verify(route, log + log)

    def test_control_must_complete(self):
        log = ("UX003 QuickView control ready_ns=100 frame_ns=200\n"
               "REAPED /proc/12 elapsed_ns=1350000001\n"
               "WORKER held_ns=100000000 action_ns=320000000 eof_ns=1350000000 released=1\n"
               "PASS QuickView control\n")
        verify("control", log)
        with self.assertRaises(ValueError):
            verify("control", log.replace("released=1", "released=0"))

    def test_only_first_fixture_matches_delay(self):
        self.assertEqual(len(bmp(320, 240, (20, 20, 230))), 230454)
        self.assertNotEqual(len(bmp(288, 216, (230, 40, 20))), 230454)


if __name__ == "__main__":
    unittest.main()
