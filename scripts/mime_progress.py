"""Independent checks for the real properties MIME smoke."""
from pathlib import Path
import re

MARKER = "PASS MIME cancel: stale reply rejected, sibling CRC32C intact, PNG retry applied"


def crc32c(data):
    """Castagnoli, distinct from the IEEE CRC inside the PNG."""
    crc = 0xffffffff
    for byte in data:
        crc ^= byte
        for _ in range(8):
            crc = (crc >> 1) ^ (0x82f63b78 if crc & 1 else 0)
    return f"{crc ^ 0xffffffff:08x}"


def verify(output, stderr):
    times = re.findall(r"^MIME progress frame ns=(\d+)$", stderr, re.MULTILINE)
    if len(times) != 1 or not 0 < int(times[0]) <= 200_000_000:
        raise ValueError("MIME progress frame missing, duplicate or late")
    if stderr.splitlines().count(MARKER) != 1 or stderr.index(MARKER) < stderr.index("MIME progress frame ns="):
        raise ValueError("missing or out-of-order MIME cancellation proof")
    frames = [Path(str(output) + suffix).read_bytes()
              for suffix in (".mime-progress.png", ".detect-type.png")]
    if frames[0] == frames[1] or not all(
        frame.startswith(b"\x89PNG\r\n\x1a\n") and frame.endswith(b"IEND\xaeB`\x82")
        for frame in frames
    ):
        raise ValueError("invalid or identical MIME frames")
    return int(times[0])
