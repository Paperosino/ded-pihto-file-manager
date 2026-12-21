"""Exercise the shipped decoder, independent Pillow reference, Linux child RSS."""
import io
import resource
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path


def require(ok, label):
    if not ok:
        raise RuntimeError(label)


if sys.argv[1] == "--measure":
    # Start with a clean interpreter, before PIL loads the fixture.
    with open(sys.argv[3], "rb") as source:
        start = time.monotonic()
        result = subprocess.run(sys.argv[2:3] + sys.argv[4:], stdin=source, stdout=subprocess.PIPE,
                                check=True, timeout=4)
        elapsed = (time.monotonic() - start) * 1000
    rss = resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss
    sys.stdout.buffer.write(f"{elapsed} {rss}\n".encode() + result.stdout)
    sys.exit(0)

from PIL import Image, ImageOps

app = Path(sys.argv[1]).resolve()
helper = app.with_name("hics-fm-preview")


def run(path, image=True):
    cmd = [sys.executable, "-S", __file__, "--measure", helper, path]
    if image:
        cmd.append("--thumbnail-source")
    data = subprocess.check_output(cmd, timeout=8)
    metrics, level, reply = data.split(b"\n", 2)
    ms, rss = map(float, metrics.split())
    require(b"seccomp" in level and b"landlock" in level, level)
    if image:
        dims, tag, body = reply.split(b"\n", 2)
        require(dims.startswith(b"D:") and tag == b"P", reply[:60])
        reply = Image.open(io.BytesIO(body)).convert("RGB")
        require(max(reply.size) <= 256, reply.size)
    return reply, ms, rss


with tempfile.TemporaryDirectory() as tmp:
    path = Path(tmp) / "fixture"
    ref = Image.new("RGB", (400, 300))
    for i, color in enumerate(("red", "green", "blue", "yellow")):
        x, y = 200*(i % 2), 150*(i // 2)
        ref.paste(color, (x, y, x+200, y+150))
    for orientation in range(1, 9):
        exif = Image.Exif()
        exif[274] = orientation
        ref.save(path, "JPEG", exif=exif)
        actual, _, _ = run(path)
        with Image.open(path) as src:
            expected = ImageOps.exif_transpose(src)
            expected.thumbnail((256, 256))
        require(actual.size == expected.size, (orientation, actual.size))
        for x in (actual.width//4, 3*actual.width//4):
            for y in (actual.height//4, 3*actual.height//4):
                require(actual.getpixel((x,y)) == expected.getpixel((x,y)), orientation)
    print("PASS EXIF 1-8")
    large = ref.resize((4000, 3000))
    large.save(path, "JPEG", quality=92)
    measurements = [run(path) for _ in range(9)]
    median = statistics.median(v[1] for v in measurements)
    peak = max(v[2] for v in measurements)
    print(f"JPEG {median:.1f} ms {peak} KiB")
    require(median <= 80 and peak <= 32768, "JPEG budget")
    print("PASS JPEG 12MP")
    large.save(path, "PNG")
    img, ms, rss = run(path)
    print(f"PNG {ms:.1f} ms {rss} KiB")
    require(rss <= 32768 and img.getpixel((32,32)) == (255,0,0), "PNG budget or colour")
    striped = Image.new("L", (512,512))
    for y in range(1,512,2):
        striped.paste(255, (0,y,512,y+1))
    striped.save(path, "PNG")
    require(run(path)[0].getextrema() == ((128,128),)*3, "row averaging")
    print("PASS PNG 12MP")
    with path.open("wb") as file:
        file.write(b"bounded line\n"*6000)
        file.truncate(500*1024*1024)
    text, ms, _ = run(path, False)
    require(text == b"T1\n" + b"\n".join([b"bounded line"]*40) and ms <= 200, (text[:30], ms))
    print("PASS text 500MiB")
    with path.open("r+b") as file:
        file.truncate(4 * 1024**3)
    huge, _, rss = run(path, False)
    require(huge == text and rss <= 32768, ("4GiB text", rss))
    print(f"4GiB sparse text peak {rss} KiB")
    print("PASS text 4GiB")
    import runpy
    corpus = Path(__file__).resolve().parents[1] / "crates/hics-fm-testkit/fixtures/thumbs/corpus.py"
    runpy.run_path(str(corpus))["exercise"](path.parent, helper, require)
    print("PASS raster corpus")
    report = subprocess.check_output([app, "--diagnose"], timeout=6)
    require(b"preview isolation: bwrap+seccomp+landlock" in report, report[:200])
    print("PASS isolation")
