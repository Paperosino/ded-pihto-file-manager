"""Generate large fixtures on disk only inside the caller's temporary directory."""
import io
import subprocess
import zipfile

from PIL import Image


def exercise(root, helper, require):
    def decode(path):
        with path.open("rb") as source:
            result = subprocess.run([helper, "--thumbnail-source"], stdin=source, timeout=5, stdout=subprocess.PIPE)
        reply = result.stdout
        isolation, payload = reply.split(b"\n", 1)
        require(result.returncode == int(payload.startswith(b"E:")), result.returncode)
        require(b"seccomp" in isolation and b"landlock" in isolation, isolation)
        return payload

    for fmt in ("JPEG", "PNG", "WEBP"):
        path = root / ("large." + fmt.lower())
        Image.new("RGB", (4000, 3000), "lime").save(path, fmt)
        dimensions, tag, png = decode(path).split(b"\n", 2)
        require(tag == b"P" and b"4000" in dimensions and b"3000" in dimensions, dimensions)
        with Image.open(io.BytesIO(png)) as thumb:
            require(thumb.size == (256, 192) and thumb.convert("RGB").getpixel((30, 30))[1] > 240, fmt)

    bomb = root / "bomb.png"
    Image.new("1", (20000, 10000)).save(bomb)
    require(decode(bomb) == b"E:image_too_large\n", "PNG bomb")

    svg = root / "external.svg"
    svg.write_text('<svg xmlns="http://www.w3.org/2000/svg"><image href="https://example.invalid/a"/></svg>')
    archive = root / "many.zip"
    with zipfile.ZipFile(archive, "w") as z:
        for index in range(10000):
            z.writestr(str(index), b"")
    for path in (svg, archive):
        require(decode(path) == b"E:unsupported\n", path.name)
