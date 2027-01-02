"""Identical grid fixture with empty or independently prepopulated TMS."""
import hashlib
import io
import os
import sys
from pathlib import Path

from PIL import Image
from PIL.PngImagePlugin import PngInfo

base = Path(sys.argv[1])
warm = {"cold": False, "warm": True}[sys.argv[2]]
cache = base / "cache/thumbnails/large"
cache.mkdir(parents=True)
data = io.BytesIO()
Image.new("RGB", (256, 256), "red").save(data, "PNG")
thumb = Image.new("RGB", (256, 256), "lime")
for i in range(10000):
    path = base / "home" / f"{i:05}.png"
    path.write_bytes(data.getvalue())
    os.utime(path, (1700000000, 1700000000))
    if warm and (i < 200 or i >= 9800):
        uri = "file:///work/home/" + path.name
        info = PngInfo()
        info.add_text("Software", "External test producer")
        info.add_text("Thumb::URI", uri)
        info.add_text("Thumb::MTime", str(int(path.stat().st_mtime)))
        info.add_text("Thumb::Size", str(path.stat().st_size))
        thumb.save(cache / (hashlib.md5(uri.encode()).hexdigest() + ".png"), pnginfo=info)
