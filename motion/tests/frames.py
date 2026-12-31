"""Cross-check rendered pixels against the deterministic reversal trace."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

from PIL import Image, ImageChops


def check(ok, detail):
    if not ok:
        raise AssertionError(detail)


def verify(frame, image):
    check(frame["key"] == frame["morphKey"] == "A" and frame["focus"] == "play", frame)
    check(frame["mask"] == [0, 0, 1, 1], frame)
    rgb = image.convert("RGB")
    delta = ImageChops.difference(rgb, Image.new("RGB", image.size, "#ffafd3"))
    mask = delta.convert("L").point(lambda p: 255 if p == 0 else 0)
    x, y, w, h = frame["rect"]
    bounds = mask.getbbox()
    check(bounds and all(abs(a-b) <= 2 for a, b in zip(bounds, (x, y, x+w, y+h))), frame)
    r = frame["radius"]
    for left, sx in ((x, 1), (x+w, -1)):
        for top, sy in ((y, 1), (y+h, -1)):
            for offset, filled in ((.1, False), (.55, True)):
                pixel = int(left + sx*r*offset), int(top + sy*r*offset)
                check(bool(mask.getpixel(pixel)) == filled, (pixel, frame))


def run(root):
    root.mkdir()
    scenario = Path(__file__).resolve().parents[1] / "lab/reverse.json"
    output = root / "report.json"
    png = root / "frames"
    subprocess.run([sys.argv[1], "--scenario", scenario, "--output", output,
                    "--frames", png], check=True, timeout=15)
    report = json.loads(output.read_text())
    frames = report["frames"]
    check([(f["point"], f["direction"]) for f in frames] == [
        ("before", 0), ("after", 0), (.25, 1), (.5, 1), ("before", 1), ("after", 1),
        (.5, -1), ("before", -1), ("after", -1), (.5, 1), (.75, 1), ("end", 0)], frames)
    commands = 0
    images = []
    for f in frames:
        if f["point"] == "after":
            check(previous["ms"] == f["ms"] == [0, 90, 145][commands], f)
            check(max(abs(a-b) for a,b in zip(previous["rect"], f["rect"])) < .001, f)
            commands += 1
        elif isinstance(f["point"], float):
            check(abs(f["position"] - f["point"]) < .012, f)
        check(f["commands"] == commands, f)
        path = png / f["file"]
        with Image.open(path) as image:
            verify(f, image)
        images.append(path.read_bytes())
        previous = f
    check(frames[0]["position"] == 0 and frames[-1]["position"] == 1, frames)
    return frames, images


with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    first = Path(os.environ["MOTION_EVIDENCE_FRAMES"]) if "MOTION_EVIDENCE_FRAMES" in os.environ else root / "a"
    check(run(first) == run(root / "b"), "non-repeatable frames")
