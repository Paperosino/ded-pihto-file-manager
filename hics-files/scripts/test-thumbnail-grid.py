"""Exercise the live Qt grid against a private, independently seeded TMS."""
import argparse
import math
import hashlib
import io
import json
import re
import runpy
import subprocess
import tempfile
from pathlib import Path

from PIL import Image
from PIL.PngImagePlugin import PngInfo


parser = argparse.ArgumentParser()
parser.add_argument("binary", type=Path)
parser.add_argument("capture", type=Path, nargs="?")
parser.add_argument("--dense", action="store_true")
parser.add_argument("--chapter-four", action="store_true", help="1000 cached 256 px thumbnails")
args = parser.parse_args()
if args.chapter_four and args.dense:
    parser.error("dense grid uses a separate fixture")
count = 1000 if args.chapter_four else 5000
def lime_tiles(frame):
    # Independent of the QML status. Count distinct solid 32 px fixtures,
    # excluding partial rows at viewport boundaries.
    rgb = frame.convert("RGB")
    pixels = rgb.tobytes()
    width = rgb.width * 3
    stripe = b"\x00\xff\x00" * 32
    tiles = 0
    for hit in re.finditer(stripe, pixels):
        pos = hit.start()
        if pos % 3 or pos % width + len(stripe) > width:
            continue
        if pos >= width and pixels.startswith(stripe, pos-width):
            continue
        if all(pixels.startswith(stripe, pos+i*width) for i in range(1,32)):
            tiles += 1
    return tiles


root = Path(__file__).resolve().parents[1]
run = runpy.run_path(str(root / "scripts/view-perf.py"))["run"]
with tempfile.TemporaryDirectory() as tmp:
    work = Path(tmp)
    probe = work / "probe.so"
    flags = subprocess.check_output(["pkg-config", "--cflags", "--libs", "Qt6Quick", "Qt6Test"], text=True)
    subprocess.run(["c++", "-fPIC", "-shared", "-std=c++20", "-O2",
                    root / "qa/view-perf/probe.cpp", "-o", probe, *flags.split()], check=True)
    home = work / "home"
    home.mkdir()
    cache = work / "cache/thumbnails/large"
    cache.mkdir(parents=True)
    source = io.BytesIO()
    Image.new("RGB", (256, 256), "red").save(source, "PNG")
    thumb = Image.new("RGB", (256, 256) if args.chapter_four else (128, 128), "lime")
    for i in range(count):
        path = home / f"{i:05}.png"
        path.write_bytes(source.getvalue())
        uri = path.as_uri()
        info = PngInfo()
        info.add_text("Thumb::URI", uri)
        info.add_text("Thumb::MTime", str(int(path.stat().st_mtime)))
        info.add_text("Thumb::Size", str(path.stat().st_size))
        info.add_text("Software", "External test producer")
        cached = cache / (hashlib.md5(uri.encode()).hexdigest() + ".png")
        thumb.save(cached, pnginfo=info)
        cached.chmod(0o600)
    shot = work / "grid.png"
    row = run(args.binary.resolve(), probe, home, count, 60, grid=shot, dense=args.dense)
    if args.dense:
        with Image.open(shot) as frame:
            row["visibleTiles"] = lime_tiles(frame)
            if frame.size != (2560, 1440) or row["visibleTiles"] < 100:
                raise ValueError(f"insufficient rendered tiles: {row['visibleTiles']}")
        times = sorted(row["move100_ms"])
        if not 100 <= len(times) <= row["framesWith100Ready"] or not all(
                math.isfinite(t) and t > 0 for t in times):
            raise ValueError(f"insufficient dense moves: {len(times)}, peak {row['maxReadyVisible']}")
        row["move100_p99_ms"] = times[math.ceil(len(times)*.99)-1]
    print(json.dumps(row), flush=True)
    if row["low"] != 0 or row["high"] != count - 1 or row["loadedPages"] < 100:
        raise ValueError("incomplete grid traversal or missing thumbnails")
    with Image.open(shot) as frame:
        colors = frame.convert("RGB").getcolors(frame.width * frame.height)
        if sum(n for n, rgb in colors
               if rgb == (0, 255, 0)) < 1024:
            raise ValueError("cached color missing")
        if args.capture:
            frame.save(args.capture)
    if max(row["peak_sample_kib"], row["final_kib"]) - row["warm_kib"] > 20480:
        raise ValueError("grid RSS growth exceeded 20 MiB")
    print(f"PASS grid {count} cached images after warmup")
