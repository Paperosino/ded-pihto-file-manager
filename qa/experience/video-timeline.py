"""Sample the isolated media executable at known boundaries and reject bad requests."""
import io
import subprocess
import sys
from pathlib import Path
from PIL import Image

helper, fixture = map(Path, sys.argv[1:])
for position, channel in [(-1,None),(0,0),(1500,0),(5000,1),(8500,2),(10000,2),(10001,None)]:
    with fixture.open("rb") as source:
        run = subprocess.run([helper, "--video-position", str(position)], stdin=source,
                             capture_output=True, timeout=3)
    level, data = run.stdout.split(b"\n", 1)
    if not level.endswith(b"seccomp+landlock"):
        raise RuntimeError(level)
    if channel is None:
        if run.returncode != 1 or data != b"E:invalid_position\n":
            raise RuntimeError((position, data[:64]))
        continue
    if run.returncode or not data.startswith(b"P\n"):
        raise RuntimeError((position, data[:64], run.stderr[:160]))
    image = Image.open(io.BytesIO(data[2:])).convert("RGB")
    if image.width > 320 or image.height > 180:
        raise RuntimeError(image.size)
    pixel = image.getpixel((image.width//2, image.height//2))
    if pixel[channel] < 230 or sum(pixel) - pixel[channel] > 30:
        raise RuntimeError((position, pixel))
print("PASS timeline endpoints, three colors, bounded dimensions and two invalid offsets")
