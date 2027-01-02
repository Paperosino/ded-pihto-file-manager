"""Verify the painted cache route independently of the QML ready count."""
import sys
from pathlib import Path

from PIL import Image, ImageChops

path = Path(sys.argv[1])
r, g, b = Image.open(path).convert("RGB").split()
if sys.argv[2] == "warm":
    r, g = g, r
mask = ImageChops.subtract(r, ImageChops.lighter(g, b)).point(lambda n: 255 if n > 190 else 0)
count = 0
while (box := mask.getbbox()) is not None:
    top = box[1]
    row = mask.crop((0, top, mask.width, top + 1)).getbbox()
    left = row[0]
    # Require a full 32 by 32 block, ignore rounded corners and single pixels.
    if mask.crop((left, top, left+32, top+32)).getextrema()[0] == 255:
        count += 1
        mask.paste(0, (max(0, left-16), top, left+70, top+70))
    else:
        mask.putpixel((left, top), 0)
if count < 8:
    raise SystemExit(f"insufficient {sys.argv[2]} tiles: {count}")
print(f"PASS {sys.argv[2]} tiles={count}")
