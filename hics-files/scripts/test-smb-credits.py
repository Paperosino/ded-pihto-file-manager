"""Drive the production write budget with a negotiated SMB2 window."""
import os
import runpy
import socket
import struct
import threading
import tempfile
from unittest.mock import patch
import unittest
from pathlib import Path
from types import SimpleNamespace

worker = Path(__file__).resolve().parents[1] / "crates/hics-fm-storage/src/native/smb_worker.py"
write_window = runpy.run_path(str(worker))["write_window"]


class Journal(unittest.TestCase):
    def test_explicit_state(self):
        journal = runpy.run_path(str(worker))["journal"]
        with tempfile.TemporaryDirectory(dir="/var/tmp/dpfm") as fixture:
            root = Path(fixture) / "state"
            with patch.dict(os.environ, XDG_STATE_HOME=str(root)):
                with journal(["host"], "folder", False) as fd:
                    self.assertIsNone(fd)
                self.assertEqual(list(Path(fixture).iterdir()), [])
                with journal(["host"], "folder") as fd:
                    identity = os.fstat(fd).st_ino
                with journal(["host"], "folder", False) as fd:
                    self.assertEqual(os.fstat(fd).st_ino, identity)
            for bad in ("", "relative", str(root / ".." / "escape")):
                with patch.dict(os.environ, XDG_STATE_HOME=bad, HOME=fixture):
                    with self.assertRaises(ValueError), journal(["host"], "folder"):
                        self.fail("invalid storage path accepted")


class Credits(unittest.TestCase):
    def test_link(self):
        api = runpy.run_path(str(worker))
        slow = api["slow_socket"]
        for delay in (300000, 300001):
            sock = SimpleNamespace(getsockopt=lambda *_args, us=delay: bytes(68) + struct.pack("=I", us))
            self.assertEqual(slow(sock, 1), delay > 300000)
        if os.getenv("HICS_BENCH_PROFILE") == "slow":
            with (
                socket.create_server(("127.0.0.1", 0)) as server,
                socket.create_connection(server.getsockname(), timeout=3) as client,
            ):
                self.assertTrue(slow(client, 0))
        conn = SimpleNamespace(
            sequence_window={"low": 0, "high": 32}, sequence_lock=threading.Lock(),
            supports_multi_credit=True, max_read_size=262144, max_write_size=262144,
            hics_slow=True,
        )
        self.assertEqual(api["read_window"](conn, 100000), 16384)
        self.assertEqual(write_window(conn, 100000), 16384)
        self.assertEqual(write_window(conn, 100), 100)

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
