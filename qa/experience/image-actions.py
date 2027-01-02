"""Exercise the actual isolated image-action worker using independent codecs."""
import io
import struct
import subprocess
import sys
import tempfile
from pathlib import Path

from PIL import Image


def picture(color, fmt="PNG", orientation=1):
    out = io.BytesIO()
    exif = Image.Exif()
    exif[274] = orientation
    Image.new("RGBA", (80, 40), color).convert(
        "RGB" if fmt == "JPEG" else "RGBA").save(out, fmt, exif=exif)
    data = out.getvalue()
    return struct.pack(">I", len(data)) + data


def run(data, fmt="png", angle=0, edge=0, reject=False):
    with tempfile.TemporaryFile() as stream:
        stream.write(data)
        stream.seek(0)
        result = subprocess.run([sys.argv[1], "--image-action", fmt, str(angle), str(edge)],
                                stdin=stream, stdout=subprocess.PIPE, timeout=12)
    isolation, payload = result.stdout.split(b"\n", 1)
    assert isolation.endswith(b"seccomp+landlock"), isolation
    if reject:
        assert result.returncode == 1 and payload.startswith(b"E:"), result
        return
    assert result.returncode == 0 and payload.startswith(b"A\n"), (result.returncode, payload[:80])
    return payload[2:]


def main():
    alpha = picture((200, 30, 50, 128))
    red = picture("red", "JPEG", 6)
    blue = picture("blue")
    rotated = Image.open(io.BytesIO(run(alpha, angle=90, edge=32)))
    assert rotated.size == (16, 32) and rotated.getpixel((8, 8))[3] == 128
    oriented = Image.open(io.BytesIO(run(red, edge=500)))
    assert oriented.size == (40, 80) and not oriented.getexif().get(274)
    assert Image.open(io.BytesIO(run(red, angle=270))).size == (80, 40)
    flattened = Image.open(io.BytesIO(run(alpha, "jpeg")))
    assert flattened.format == "JPEG" and 140 <= flattened.getpixel((4, 4))[1] <= 146
    with tempfile.TemporaryDirectory() as tmp:
        pdf = Path(tmp) / "pages.pdf"
        pdf.write_bytes(run(red + blue, "pdf"))
        subprocess.run(["pdftoppm", "-scale-to", "128", str(pdf), str(pdf.parent / "page")],
                       check=True, timeout=10)
        pages = sorted(pdf.parent.glob("*.ppm"))
        assert len(pages) == 2
        for index, path in enumerate(pages):
            image = Image.open(path)
            assert (image.width < image.height) == (index == 0)
            r, g, b = image.getpixel((image.width // 2, image.height // 2))
            assert (r > 240 and b < 10) if index == 0 else (b > 240 and r < 10)
    run(alpha + blue, reject=True)
    run(red + blue[:-16], "pdf", reject=True)
    run(alpha, angle=45, reject=True)
    run(alpha, edge=-1, reject=True)
    run(alpha, "svg", reject=True)
    run(picture("blue", "BMP"), reject=True)
    run(blue * 65, "pdf", reject=True)
    print("PASS isolated PNG alpha, JPEG EXIF and flatten, resize, PDF order, 7 rejections")


if __name__ == "__main__":
    main()
