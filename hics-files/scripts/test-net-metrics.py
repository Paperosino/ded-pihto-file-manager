"""Regression checks for the §12.1 exporter and §7.1 tolerance boundaries."""
import unittest

from net_metrics import acceptance, samples, within_latency_budget


class Metrics(unittest.TestCase):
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
