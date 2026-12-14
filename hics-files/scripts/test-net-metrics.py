"""Regression checks for the §12.1 exporter and §7.1 tolerance boundaries."""
import json
import unittest
from unittest.mock import MagicMock

from net_metrics import (
    acceptance,
    check_leave,
    check_runtime,
    samples,
    within_latency_budget,
)


class Metrics(unittest.TestCase):
    def test_leave_and_poll_deadlines(self):
        def trace(*events):
            return b"\n".join(b"NET_METRIC " + json.dumps(row).encode() for row in events)

        case = MagicMock()
        start = {"scheme": "sftp", "net_inflight": 1}
        leave = {"scheme": "other", "op": "leave", "at_us": 70}
        end = {"scheme": "sftp", "net_inflight": 0, "kind": "cancelled", "at_us": 100070}
        check_leave(trace(start, leave, end), case, "sftp")
        for change in ({"at_us": 100071}, {"kind": "other"}, {"net_inflight": 1}):
            with self.subTest(change=change), self.assertRaises(AssertionError):
                check_leave(trace(start, leave, end | change), case, "sftp")
        listing = {"scheme": "s3", "net_list_batches": 10000, "net_poll_max_us": 10000}
        check_runtime(trace(listing), case, "s3")
        with self.assertRaises(AssertionError):
            check_runtime(trace(listing, listing | {"net_poll_max_us": 10001}), case, "s3")
        with self.assertRaises(AssertionError):
            check_runtime(trace(start), case, "sftp")

    def test_distributions_and_counters(self):
        rows = list(samples([
            b"unrelated diagnostic\n",
            b'NET_METRIC {"scheme":"sftp","op":"list","net_op_duration_us":300000,"net_list_batches":1000}',
            b'NET_METRIC {"scheme":"sftp","op":"list","net_op_duration_us":300001,"net_inflight":0}',
            b'NET_METRIC {"scheme":"sftp","op":"download","net_bytes":1024,"dir":"in","net_cwnd":64,"connection":"id"}',
            b'NET_METRIC {"scheme":"sftp","op":"download","net_bytes":100,"dir":"in","net_reconnects":1,"reason":"transfer"}',
            b'NET_METRIC {"scheme":"smb","net_errors":1,"kind":"conflict"}',
            b'NET_METRIC {"scheme":"fuse","op":"read","bridge_ops":1,"bridge_latency_us":70000}',
            b'NET_METRIC {"scheme":"smb","offline_cache_hits":1}',
        ]))
        result = acceptance(rows)
        self.assertEqual(result["peaks"]["net_cwnd/sftp/id"], 64)
        self.assertEqual(result["peaks"]["net_inflight/sftp/all"], 0)
        self.assertEqual(result["counters"], {
            "net_bytes/sftp/in": 1124, "net_errors/smb/conflict": 1,
            "bridge_ops/fuse/read": 1, "net_reconnects/sftp/transfer": 1,
            "offline_cache_hits/smb/all": 1,
        })
        bins = result["histograms"]
        self.assertEqual(bins["net_op_duration_us/sftp/list"]["300000"], 1)
        self.assertEqual(bins["net_op_duration_us/sftp/list"]["400000"], 2)
        self.assertEqual(bins["net_list_batches/sftp/list"]["1000"], 1)
        self.assertEqual(bins["bridge_latency_us/fuse/read"]["100000"], 1)

    def test_reject_regressions(self):
        for field, value in (("net_cwnd", 65), ("net_inflight", 65),
                             ("bridge_latency_us", 20000001), ("net_list_batches", 10001)):
            with self.subTest(field=field), self.assertRaises(AssertionError):
                acceptance([{"scheme": "test", field: value}])

    def test_tolerance_microseconds(self):
        for op, lan, wan in [
            ("sftp_first_batch", 375000, 1125000),
            ("sftp_1000", 750000, 2250000),
            ("dav_1000", 500000, 1500000),
            ("first_byte", 250000, 875000),
            ("stat_median", 37500, 112500),
            ("rename", 187500, 500000),
            ("first_frame", 187500, 500000),
        ]:
            for network, limit in (("lan", lan), ("wan", wan)):
                with self.subTest(op=op, network=network):
                    self.assertTrue(within_latency_budget(op, network, limit))
                    self.assertFalse(within_latency_budget(op, network, limit + 1))


if __name__ == "__main__":
    unittest.main()
