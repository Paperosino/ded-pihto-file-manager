"""Synthetic timing and evidence checks. No GUI or disk benchmark."""
import unittest

from f5_stages import analyze

LOG = """MEASURE copy windows=79 items=5000
MEASURE copy 5000 files wall_ms=95 snapshots=2
MEASURE snapshot_ns 1000000 80000000
MEASURE progress 0:0:0 0:5000:5000
SYNC journal calls=34 ns=5000 errors=0
SYNC directory calls=19 ns=4000 errors=0
SYNC other calls=19 ns=3000 errors=0
PASS 5000 × 4096 bytes verified
"""
TRACE = ("MEASURE f5_stages_ns start:2000000:1 scan:4000000:1 apply:79000000:1 "
         "applied:81000000:101 settled:81500000:101 idle:82000000:101 "
         "scan:84000000:101 poll:95500000:101 apply:97000000:101 "
         "applied:100000000:5001 settled:101000000:5001 done:115000000:5001")


class Stages(unittest.TestCase):
    def test_overlap_and_late_destination(self):
        row = analyze(LOG + TRACE)
        self.assertEqual(row["applied"], dict(count=2, total_ns=5000000,
                                             during_busy_ns=2000000, after_poll_ns=3000000))
        self.assertEqual(row["refreshing"]["after_poll_ns"], 5500000)
        self.assertEqual(row["poll_to_observed_ns"], 19500000)
        self.assertEqual(sum(row[k] for k in ("click_to_busy_ns", "busy_to_terminal_ns",
                                              "terminal_to_idle_ns", "idle_to_poll_ns")), 95500000)

    def test_sampled_progress(self):
        log = (LOG.replace("snapshots=2", "snapshots=3")
               .replace(" 80000000", " 45000000 80000000")
               .replace(" 0:5000:5000", " 1:64:1 0:5000:5000"))
        row = analyze(log + TRACE)
        self.assertEqual(row["first_processed_observed_ns"], 45000000)
        self.assertEqual(row["checked_all_observed_ns"], 80000000)

    def test_stale_scan(self):
        row = analyze(LOG + TRACE.replace("applied:81000000:101 ", ""))
        self.assertEqual(row["interrupted_applies"], 1)
        self.assertEqual(row["applied"]["count"], 1)

    def test_destination_ready_before_idle(self):
        trace = TRACE.split(" idle")[0].replace(":101", ":5001")
        row = analyze(LOG + trace + " idle:82000000:5001 poll:95500000:5001 done:95500000:5001")
        self.assertEqual(row["last_full_applied_ns"], 81000000)
        self.assertEqual(row["poll_to_observed_ns"], 0)

    def test_cf382_reentrant_refresh(self):
        pair = "scan:4333601060:5001 scan:4333616151:5001"
        tail = ("apply:4318161763:101 applied:4333014583:5001 " + pair
                + " apply:5522997602:5001 applied:5541487370:5001"
                  " settled:5543816439:5001 done:5546171719:5001")
        log = LOG + TRACE.split("apply:97000000")[0] + tail
        row = analyze(log)
        self.assertEqual(row["reentrant_restarts"], 1)
        self.assertEqual(row["refreshing"]["count"], 3)
        self.assertEqual(row["refreshing"]["after_poll_ns"], 5543816439 - 95500000)
        self.assertEqual(row["last_full_applied_ns"], 5541487370)
        for bad in ("scan:4333601060:5001", pair + " scan:4333616152:5001",
                    pair.replace("5001", "5000", 1), pair.replace("6151:5001", "6151:5000"),
                    pair.replace("4333616151", "4333601059")):
            with self.subTest(pair=bad), self.assertRaises(ValueError):
                analyze(log.replace(pair, bad))

    def test_invalid_evidence(self):
        log = LOG + TRACE
        for bad in (LOG, log + "\n" + TRACE, log.replace("wall_ms=95", "wall_ms=96"),
                    log.replace("calls=34", "calls=33"), log.replace("PASS", "FAIL"),
                    log.replace("start:2000000", "start:500000"), log.replace("5001", "5000"),
                    log.replace("idle:82000000", "idle:81000000"), log.replace("apply:97000000:101 ", ""),
                    log.replace("settled:101000000:5001 ", ""), log.replace("done:", "idle:"),
                    log.replace("applied:100000000:5001", "applied:100000000:5000")):
            with self.subTest(log=bad), self.assertRaises(ValueError):
                analyze(bad)


if __name__ == "__main__":
    unittest.main()
