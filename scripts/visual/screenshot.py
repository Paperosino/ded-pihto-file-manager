"""Review a standalone screenshot. Opposite-polarity rectangles are leads, not verdicts."""
import argparse
import json
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw

from audit import compare, contrast, luminance


def regions(image):
    small = image.resize((100, 80), Image.Resampling.NEAREST)
    palette = sorted(small.getcolors(8000), reverse=True)[:8]
    dominant = palette[0][1]
    dark = luminance(dominant) < .20
    rgb = np.asarray(image)
    mask = rgb.min(axis=2) >= 235 if dark else rgb.max(axis=2) < 28
    # Field-sized bright/dark spans with short gaps for placeholder glyphs.
    ys, xs = np.nonzero(mask)
    spans = {}
    boxes = []
    for y, line in zip(np.unique(ys), np.split(xs, np.flatnonzero(np.diff(ys))+1)):
        if line.size == 0:
            continue
        y = int(y)
        for group in np.split(line, np.flatnonzero(np.diff(line)>14)+1):
            left, right = int(group[0]), int(group[-1])
            width = right-left+1
            if width < 36 or len(group) < width*.55:
                continue
            key = left//5, right//5
            old = spans.get(key)
            if old and y-old[3] <= 3:
                old[3] = y
            else:
                spans[key] = [left,y,right,y]
                boxes.append(spans[key])
    return {"palette": palette, "dark": dark,
            "review": [b for b in boxes if b[3]-b[1]>=15 and b[2]-b[0]>=b[3]-b[1]]}


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("image", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--approved", type=Path)
    parser.add_argument("--pair", nargs=4, type=int, action="append", metavar=("X1","Y1","X2","Y2"))
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=False)
    image = Image.open(args.image).convert("RGB")
    result = regions(image)
    if args.approved:
        result["comparison"] = compare(image, Image.open(args.approved).convert("RGB"),
                                       args.output/"diff.png")
    result["pairs"] = []
    for x,y,u,v in args.pair or []:
        if min(x,y,u,v)<0 or max(x,u)>=image.width or max(y,v)>=image.height:
            parser.error("point outside image")
        a,b = image.getpixel((x,y)),image.getpixel((u,v))
        result["pairs"].append(dict(points=[x,y,u,v], colours=[a,b], ratio=contrast(a,b)))
    draw = ImageDraw.Draw(image)
    for n, box in enumerate(result["review"],1):
        draw.rectangle(box, outline="#ff2060", width=2)
        draw.text(tuple(box[:2]), str(n), fill="red", stroke_width=2, stroke_fill="black")
    image.save(args.output/"review.png")
    (args.output/"report.json").write_text(json.dumps(result, indent=2))
    print(json.dumps(result))
    return int(bool(result.get("comparison",{}).get("error")))


if __name__ == "__main__":
    raise SystemExit(main())
