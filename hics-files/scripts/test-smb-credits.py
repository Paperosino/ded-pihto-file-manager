"""Drive the production write budget with a negotiated SMB2 window."""
import runpy
import threading
import unittest
from pathlib import Path
from types import SimpleNamespace

worker = Path(__file__).resolve().parents[1] / "crates/hics-fm-storage/src/native/smb_worker.py"
write_window = runpy.run_path(str(worker))["write_window"]


class Credits(unittest.TestCase):
    def test_read_limits(self):
        read_window = runpy.run_path(str(worker))["read_window"]
        conn = SimpleNamespace(
            sequence_window={"low": 0, "high": 32}, sequence_lock=threading.Lock(),
            supports_multi_credit=True, max_read_size=262144,
        )
        self.assertEqual(read_window(conn, 2000000), 262144)
        conn.max_read_size = 2000000
        self.assertEqual(read_window(conn, 2000000), 1048576)
        conn.sequence_window["low"] = 30
        self.assertEqual(read_window(conn, 2000000), 131072)
        self.assertEqual(read_window(conn, 9), 9)
        conn.max_read_size = 0
        with self.assertRaises(ConnectionError):
            read_window(conn, 1)

    def test_grant_and_replenishment(self):
        unit = 65536
        size = 32 * unit
        window = {"low": 17, "high": 25}
        conn = SimpleNamespace(
            sequence_window=window, sequence_lock=threading.Lock(),
            supports_multi_credit=True, max_write_size=size,
        )
        self.assertEqual(write_window(conn, size), 8 * unit)
        window["low"] += 8
        with self.assertRaises(ConnectionError):
            write_window(conn, size)
        window["high"] += 3
        self.assertEqual(write_window(conn, size), 3 * unit)
        self.assertEqual(write_window(conn, 7), 7)
        window["high"] += 32
        self.assertEqual(write_window(conn, size), 16 * unit)
        conn.max_write_size = 2 * unit
        self.assertEqual(write_window(conn, size), 2 * unit)
        conn.supports_multi_credit = False
        self.assertEqual(write_window(conn, size), unit)


if __name__ == "__main__":
    unittest.main()
