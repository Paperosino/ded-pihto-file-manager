"""Exercise the live Qt grid against a private, independently seeded TMS."""
import hashlib
import io
import json
import runpy
import subprocess
import sys
import tempfile
from pathlib import Path

from PIL import Image
from PIL.PngImagePlugin import PngInfo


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
    thumb = Image.new("RGB", (128, 128), "lime")
    for i in range(5000):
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
    row = run(Path(sys.argv[1]).resolve(), probe, home, 5000, 60, grid=shot)
    print(json.dumps(row), flush=True)
    if row["low"] != 0 or row["high"] != 4999 or row["loadedPages"] < 100:
        raise ValueError("incomplete grid traversal or missing thumbnails")
    with Image.open(shot) as frame:
        colors = frame.convert("RGB").getcolors(frame.width * frame.height)
        if sum(n for n, rgb in colors
               if rgb == (0, 255, 0)) < 1024:
            raise ValueError("cached color missing")
        if len(sys.argv) > 2:
            frame.save(sys.argv[2])
    if max(row["peak_sample_kib"], row["final_kib"]) - row["warm_kib"] > 20480:
        raise ValueError("grid RSS growth exceeded 20 MiB")
    print("PASS grid 5000 cached images after warmup")
