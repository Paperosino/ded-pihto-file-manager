"""Generate disposable inputs for the product's sandboxed thumbnail decoders."""
from concurrent.futures import ThreadPoolExecutor
from io import BytesIO
from pathlib import Path
import re
import struct
import subprocess
import time

from PIL import Image


def dng(path):
    # Single uncompressed 6000×4000 RGGB strip, no embedded previews.
    width, height = 6000, 4000
    fields = {}
    def tag(key, kind, fmt, *values):
        fields[key] = (kind, len(values), struct.pack("<" + fmt * len(values), *values))
    for key, value in [(256, width), (257, height), (273, 4096), (278, height),
                       (279, width * height * 2), (50717, 65535)]:
        tag(key, 4, "I", value)
    for key, value in [(258, 16), (259, 1), (262, 32803), (277, 1), (284, 1), (50778, 21)]:
        tag(key, 3, "H", value)
    tag(33421, 3, "H", 2, 2)
    tag(33422, 1, "B", 0, 1, 1, 2)
    tag(50706, 1, "B", 1, 4, 0, 0)
    tag(50707, 1, "B", 1, 1, 0, 0)
    for key in (271, 272, 50708):
        tag(key, 2, "B", *b"HICS Fixture Camera\0")
    fields[50721] = (10, 9, b"".join(struct.pack("<ii", int(i == j), 1)
                                    for i in range(3) for j in range(3)))
    table = bytearray(struct.pack("<2sHIH", b"II", 42, 8, len(fields)))
    extra = bytearray()
    for key, (kind, count, value) in sorted(fields.items()):
        if len(value) > 4:
            offset = 14 + 12 * len(fields) + len(extra)
            extra.extend(value)
            value = struct.pack("<I", offset)
        table.extend(struct.pack("<HHI4s", key, kind, count, value))
    with path.open("xb") as f:
        f.write(table + bytes(4) + extra)
        f.seek(4096)
        for y in range(height):
            f.write(struct.pack("<H", 3000 + y * 12) * width)


def fixture(name, work):
    path = work / ("source." + name)
    if name == "dng":
        dng(path)
    elif name == "svg":
        path.write_text('<svg xmlns="http://www.w3.org/2000/svg" width="640" height="480">'
                        '<rect width="640" height="480" fill="#39a662"/></svg>')
    elif name == "mp4":
        subprocess.run(["ffmpeg", "-v", "error", "-f", "lavfi", "-i",
                        "testsrc2=size=1280x720:rate=25", "-t", "2", "-threads", "2",
                        "-c:v", "mpeg4", path], timeout=30, check=True)
    else:
        Image.effect_noise((4000, 3000), 40).convert("RGB").save(path)
    return path


def decode(helper, path):
    with path.open("rb") as source:
        start = time.perf_counter_ns()
        out = subprocess.run([helper, "--thumbnail-source"], stdin=source, capture_output=True,
                             timeout=10)
        ns = time.perf_counter_ns() - start
    match = re.fullmatch(rb"S:seccomp\+landlock\nD:(\d+):(\d+)\nP\n(.+)", out.stdout, re.S)
    if out.returncode or not match:
        raise ValueError(f"{path.suffix} helper exit {out.returncode}: {out.stdout[:90]!r}")
    if path.suffix == ".jpg" and match.groups()[:2] != (b"4000", b"3000"):
        raise ValueError("wrong JPEG dimensions")
    return ns, match.group(3)


def validate(data):
    with Image.open(BytesIO(data)) as image:
        image.load()
        if image.format != "PNG" or not 1 <= min(image.size) <= max(image.size) <= 256:
            raise ValueError("invalid thumbnail")


def measure(name, target, work):
    kind = "jpg" if name == "throughput" else name
    helper = target / "debug" / ("hics-fm-preview" if kind in {"jpg", "svg"} else "hics-fm-media")
    path = fixture(kind, work)
    if name != "throughput":
        ns, data = decode(helper, path)
        validate(data)
        return ns / 1e6
    with ThreadPoolExecutor(max_workers=4) as pool:
        start = time.perf_counter_ns()
        results = list(pool.map(lambda _: decode(helper, path), range(32)))
        elapsed = time.perf_counter_ns() - start
    for _, data in results:
        validate(data)
    return len(results) * 1e9 / elapsed
