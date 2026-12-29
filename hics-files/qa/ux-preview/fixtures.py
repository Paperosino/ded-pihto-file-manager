"""Known solid BGR rows. 24-bit BMP scanlines are already four-byte aligned."""
from pathlib import Path
import struct
import sys


def bmp(width, height, bgr):
    pixels = bytes(bgr) * width * height
    return (struct.pack("<2sIII", b"BM", 54 + len(pixels), 0, 54)
            + struct.pack("<IiiHHIIiiII", 40, width, height, 1, 24, 0, len(pixels), 0, 0, 0, 0)
            + pixels)


if __name__ == "__main__":
    root = Path(sys.argv[1])
    (root / "a.bmp").write_bytes(bmp(320, 240, (20, 20, 230)))
    (root / "b.bmp").write_bytes(bmp(288, 216, (230, 40, 20)))
