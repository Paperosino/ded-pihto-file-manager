"""Negative controls for order, source lifetime and target offer identity."""
import runpy
import unittest
from pathlib import Path

TRACE = runpy.run_path(str(Path(__file__).with_name("trace.py")))
MIME = "application/x-hics-tab-v1-1-test"
SOURCE = [
    f'wl_data_source#5.offer("{MIME}")',
    "wl_data_device#3.start_drag(wl_data_source#5, wl_surface#10)",
    "wl_data_source#5.dnd_drop_performed()",
    "wl_data_source#5.dnd_finished()",
    "wl_data_source#5.destroy()",
    "discarded wl_data_source#5.cancelled()",
]
TARGET = [
    f'wl_data_offer#52.offer("{MIME}")',
    "wl_data_device#9.enter(14, wl_surface#12, 2, 2, wl_data_offer#52)",
    f'wl_data_offer#52.accept(14, "{MIME}")',
    "wl_data_device#9.drop()",
    "wl_data_offer#52.finish()",
]


class Transport(unittest.TestCase):
    def test_discarded_after_destroy_only(self):
        verify = TRACE["verify"]
        self.assertEqual(verify(SOURCE, False), MIME)
        for i in range(5):
            with self.assertRaises(ValueError):
                verify(SOURCE[:i] + SOURCE[i+1:], False)
        for suffix in [["wl_data_source#5.cancelled()"], [SOURCE[5], SOURCE[4]]]:
            with self.assertRaises(ValueError):
                verify(SOURCE[:4] + suffix, False)

    def test_receiver_is_bound_to_matching_offer(self):
        check = TRACE["verify_target"]
        check(TARGET, MIME)
        for i in range(len(TARGET)):
            with self.assertRaises(ValueError):
                check(TARGET[:i] + TARGET[i+1:], MIME)
        for target in [TARGET[:3] + ["wl_data_device#9.leave()"] + TARGET[3:],
                       TARGET[:4] + ["wl_data_offer#53.finish()"],
                       TARGET[:3] + ["wl_data_device#8.drop()"] + TARGET[4:]]:
            with self.assertRaises(ValueError):
                check(target, MIME)
        with self.assertRaises(ValueError):
            check(TARGET, MIME + "-other")


if __name__ == "__main__":
    unittest.main()
