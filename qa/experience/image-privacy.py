"""Independent D12 EXIF fixture and orientation oracle."""
import sys
from pathlib import Path
from PIL import Image, ImageOps, ImageChops

home = Path(sys.argv[1])
source = home / "portrait.jpg"
if sys.argv[2] == "setup":
    image = Image.new("RGB", (192, 96), "red")
    image.paste("blue", (96, 0, 192, 96))
    tags = Image.Exif()
    tags[274] = 6
    tags[315] = "FixtureArtist"
    tags[272] = "FixtureDevice"
    tags[34853] = {1: "N", 2: (10, 20, 30), 3: "W", 4: (40, 50, 0)}
    image.save(source, exif=tags)
    sys.exit()

target = home / "result.png"
with Image.open(source) as src, Image.open(target) as dst:
    exif = src.getexif()
    if not (exif[274] == 6 and exif[315] == "FixtureArtist" and
            exif[272] == "FixtureDevice" and exif.get_ifd(34853)[1] == "N"):
        sys.exit("fixture tags")
    if dst.getexif() or dst.text or dst.size != (96, 192):
        sys.exit("metadata or orientation mismatch")
    if any(v in target.read_bytes() for v in (b"FixtureArtist", b"FixtureDevice", b"eXIf")):
        sys.exit("source metadata leaked")
    reference = ImageOps.exif_transpose(src).convert("RGB")
    if any(high > 5 for low, high in ImageChops.difference(reference, dst.convert("RGB")).getextrema()):
        sys.exit("rotated pixels mismatch")
print("PASS Pillow EXIF GPS/artist/device removed, orientation 6 applied")
