"""Generate two minimal metadata envelopes with deterministic expected values."""
from pathlib import Path
from struct import pack
import sys

home = Path(sys.argv[1])
if sys.argv[2] in ("table", "stale"):
    (home / "first\nline.txt").write_bytes(b"first")
    (home / "second.txt").write_bytes(b"second")
    sys.exit(0)
for index in (1, 2):
    if sys.argv[2] == "photo":
        model = b"Camera Alpha\0"
        date = f"2024:02:{index:02} 12:45:00\0".encode()
        tiff = b"II*\0" + pack("<IH", 8, 2)
        tiff += pack("<HHII", 0x110, 2, len(model), 56)
        tiff += pack("<HHIII", 0x8769, 4, 1, 38, 0)
        tiff += pack("<HHHIII", 1, 0x9003, 2, len(date), 56 + len(model), 0)
        app = b"Exif\0\0" + tiff + model + date
        data = b"\xff\xd8\xff\xe1" + pack(">H", len(app) + 2) + app + b"\xff\xd9"
        ext = "jpg"
    else:
        def frame(tag, value):
            payload = b"\x03" + value.encode()
            return tag + pack(">IH", len(payload), 0) + payload
        tags = frame(b"TRCK", f"{index:02}/12") + frame(b"TPE1", "Test Band")
        data = b"ID3\x04\0\0" + pack(">I", len(tags)) + tags
        ext = "mp3"
    (home / f"item{index}.{ext}").write_bytes(data)
