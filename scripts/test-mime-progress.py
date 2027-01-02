"""Negative contracts for REQ-UX-003 MIME evidence, without launching Qt."""
from pathlib import Path
import struct
import tempfile
import unittest
import zlib

from mime_progress import MARKER, crc32c, verify


def png(pixel):
    def chunk(tag, data):
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data))
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", 1, 1, 8, 0, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(bytes([0, pixel]))) + chunk(b"IEND", b""))


class MimeEvidence(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.output = Path(folder.name) / "probe.png"
        self.progress = Path(str(self.output) + ".mime-progress.png")
        self.final = Path(str(self.output) + ".detect-type.png")
        self.progress.write_bytes(png(0))
        self.final.write_bytes(png(255))
        self.frame = "MIME progress frame ns=200000000\n"
        self.log = self.frame + MARKER

    def test_deadline_and_checksum(self):
        self.assertEqual(crc32c(b"123456789"), "e3069283")
        self.assertEqual(verify(self.output, self.log), 200_000_000)

    def test_rejects_missing_late_duplicate_or_reordered_events(self):
        for log in (MARKER, self.frame, self.frame + self.log, self.log + "\n" + MARKER,
                    MARKER + "\n" + self.frame, self.log.replace("200000000", "200000001"),
                    self.log.replace("200000000", "0"), self.log.replace("stale reply rejected", "")):
            with self.subTest(log=log), self.assertRaises(ValueError):
                verify(self.output, log)

    def test_requires_two_distinct_complete_frames(self):
        for data in (b"", png(0)[:-1], png(255)):
            self.progress.write_bytes(data)
            with self.assertRaises(ValueError):
                verify(self.output, self.log)
        self.progress.unlink()
        with self.assertRaises(FileNotFoundError):
            verify(self.output, self.log)


if __name__ == "__main__":
    unittest.main()
