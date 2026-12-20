"""Audit captured Qt scenes and compare independently approved sRGB PNGs."""
import argparse
from collections import Counter
import html
import json
from pathlib import Path
import sys
import re

from perceptual import distances
from hierarchy import geometry
import numpy as np
from PIL import Image, ImageDraw

ROOT = Path(__file__).resolve().parents[2]


def luminance(rgb):
    c = np.array(rgb, dtype=float) / 255
    return float(np.where(c <= .04045, c/12.92, ((c+.055)/1.055)**2.4) @ [.2126,.7152,.0722])


def contrast(a, b):
    lo, hi = sorted((luminance(a), luminance(b)))
    return (hi+.05)/(lo+.05)


def outside(box, limit, tolerance=1):
    x,y,w,h = box
    a,b,c,d = limit
    return min(x-a, y-b, a+c-x-w, b+d-y-h) < -tolerance


def compare(actual, approved, dest):
    """Fixed tolerance for minor raster noise. Also catch small local regressions."""
    if actual.size != approved.size:
        return {"error": "different image dimensions"}
    delta = np.abs(np.asarray(actual, dtype=np.int16)-np.asarray(approved, dtype=np.int16))
    de = distances(np.asarray(actual), np.asarray(approved))
    mask = (delta.max(axis=2) > 16) | (de > 3.0)
    diff = np.asarray(actual).copy() // 3
    diff[mask] = [255,32,85]
    Image.fromarray(diff).save(dest)
    blocks = np.add.reduceat(mask, np.arange(0, mask.shape[0], 32), axis=0)
    peak = int(np.add.reduceat(blocks, np.arange(0, mask.shape[1], 32), axis=1).max())
    return dict(delta_e_ok_max=float(de.max()), delta_e_ok_mean=float(de.mean()),
                perceptual=int((de>3).sum()), changed=int(mask.sum()), fraction=float(mask.mean()), peak=peak,
                error="pixel mismatch" if mask.mean() > .001 or peak > 96 else "")


def inspect(image, rows):
    pixels = np.asarray(image)
    root = rows[0]["clip"]
    scale = image.width/root[2]
    base = image.resize((80,60), Image.Resampling.NEAREST)
    palette = sorted(base.getcolors(4800), reverse=True)[:6]
    dark = luminance(palette[0][1]) < .2
    results = []
    if rows[0].get("type") == "QQuickRootItem" and rows[0]["box"] != root:
        results.append(dict(level="fail", part="QQuickRootItem",
                            rect=[0, 0, image.width, image.height],
                            reason="scene and window sizes disagree"))
    measurements = []
    overlays = [(idx,r["visible"]) for idx,r in enumerate(rows)
                if r.get("popup") and r["opacity"]>.01]
    for index,row in enumerate(rows):
        x,y,w,h = row["visible"]
        if w < 1 or h < 1 or row["opacity"] < .98:
            continue
        coords = [round(v*scale) for v in (x,y,x+w,y+h)]
        def note(reason, level="review"):
            results.append(dict(level=level, part=row["part"], rect=coords, reason=reason))
        for reason in geometry(row):
            note(reason, "fail")
        if row["popup"] and outside(row["box"], root):
            note("popup outside window", "fail")
        if not (row["button"] or row["label"] or row["input"]):
            continue
        if outside(row["visible"], row["surface"]):
            note("visible control outside popup", "fail")
        if row.get("points", 5) != 5:
            note(f"hit geometry {row['points']}/5, verify scrolling and pointer delivery")
        if row.get("truncated"):
            note("elided text")
        if row.get("text") and row["content"][1] > row["box"][3]+1:
            note("text taller than item")
        if not (row["label"] or row["input"]) or not row["enabled"]:
            continue
        a,b,c,d = coords
        patch = pixels[b:d,a:c]
        # Foreground glyphs and background must come from the same surface.
        # Mask later popup regions, retaining the uncovered part of the text.
        uncovered = None
        for idx,(ox,oy,ow,oh) in overlays:
            if idx <= index:
                continue
            left,top = max(a,int(ox*scale)),max(b,int(oy*scale))
            right,bottom = min(c,int(np.ceil((ox+ow)*scale))),min(d,int(np.ceil((oy+oh)*scale)))
            if right > left and bottom > top:
                if uncovered is None:
                    uncovered = np.ones(patch.shape[:2],dtype=bool)
                uncovered[top-b:bottom-b,left-a:right-a] = False
        if uncovered is not None:
            patch = patch[uncovered].reshape((-1,1,3))
        if patch.size < 36:
            continue
        ink = bytes.fromhex(row["ink"][1:])
        if ink[0] != 255:
            continue
        fg = tuple(ink[1:])
        # Dominant flat colour in this specific text box, not the global theme.
        colors = Image.fromarray(patch).getcolors(512)
        if not colors:
            continue
        count, bg = max(colors)
        if count < .48*patch.shape[0]*patch.shape[1]:
            continue
        if row["input"] and w >= 48 and h >= 20:
            lightness = luminance(bg)
            if (dark and lightness > .88) or (not dark and lightness < .03):
                note(f"field polarity differs from scene {bg}", "fail")
        if not row["text"] or bg == fg:
            if row["text"] and bg == fg:
                note("ink matches dominant pixels, check occlusion")
            continue
        if not any(max(abs(a-b) for a,b in zip(color, fg)) <= 9 for _,color in colors):
            continue  # occlusion, antialiasing or a frame in transition
        threshold = 3 if row["px"] >= 24 or (row["bold"] and row["px"] >= 19) else 4.5
        ratio = contrast(fg,bg)
        measurements.append(dict(part=row["part"], rect=coords, fg=fg, bg=bg,
                                 ratio=round(ratio,3), minimum=threshold))
        if ratio < threshold:
            note(f"sampled contrast {ratio:.2f} < {threshold}", "fail")
    return dict(palette=palette, findings=results, samples=measurements)


def audit(run, baseline=None):
    info = json.loads((run/"run.json").read_text())
    if not info["cases"]:
        raise ValueError("empty suite")
    if any(not re.fullmatch("[A-Z_]+", k) for k in info["cases"]):
        raise ValueError("invalid case")
    if info["locale"] not in ("ru", "en", "qps-ploc"):
        raise ValueError("invalid locale")
    parts = set()
    report = {}
    failures = []
    pointers = {}
    page = ['<meta charset="utf-8"><title>HICS Visual QA</title>',
            '<style>body{background:#211c20;color:#fff;font:16px sans-serif}img{max-width:95%}a{color:pink}</style>']
    for case, code in info["cases"].items():
        folder = run/case
        frames = sorted((folder/"frames").glob("*.json"), key=lambda p:p.stat().st_mtime_ns)
        if any((folder/"frames").glob("*.resize-pending")):
            failures.append(case+" missing post-resize frame")
        if code or not frames:
            failures.append(case+" probe "+str(code))
        page.append(f"<h2>{html.escape(case)} · exit {code}</h2>")
        events = [json.loads(line) for logfile in (folder/"frames").glob("*.pointer.jsonl")
                  for line in logfile.read_text().splitlines()]
        pointers[case]=events
        page.append(f'<p>Qt pointer deliveries: {len(events)}</p>')
        counts = Counter()
        search_widths = set()
        for path in frames:
            rows = json.loads(path.read_text())
            if not rows:
                raise ValueError(f"empty scene {path}")
            parts.update(r["part"] for r in rows if r["visible"][2] > 0 and r["visible"][3] > 0)
            image = Image.open(path.with_suffix(".png")).convert("RGB")
            if case == "SEARCH" and any(r["popup"] and r["part"] == "Dialog.qml"
                                         and r["opacity"] >= .98 for r in rows):
                search_widths.add(rows[0]["clip"][2])
            data = inspect(image, rows)
            key = str(path.relative_to(run))
            report[key] = data
            draw = ImageDraw.Draw(image)
            marks = set()
            for idx, item in enumerate(data["findings"],1):
                hard = item["level"] == "fail"
                colour = "#ff3366" if hard else "#ffbd29"
                rect = item["rect"]
                draw.rectangle(rect, outline=colour, width=2)
                draw.text(tuple(rect[:2]), str(idx), fill=colour, stroke_width=2, stroke_fill="black")
                if hard:
                    marks.add((item["part"],item["reason"]))
            counts.update(marks)
            if data["findings"] or path == frames[-1] or any(r["popup"] for r in rows):
                swatches = "".join(
                    f'<span style="display:inline-block;background:rgb{rgb};width:32px;height:20px" title="{rgb}"></span>'
                    for _, rgb in data["palette"])
                lines = []
                for item in sorted(data["samples"], key=lambda s:s["ratio"]):
                    lines.append(f'{item["part"]} {item["rect"]} {item["fg"]} / {item["bg"]} '
                                 f'{item["ratio"]}:1 (min {item["minimum"]})')
                dest = path.with_suffix(".marked.png")
                image.save(dest)
                page.append(f'<details><summary>{key} · {len(data["findings"])} findings</summary>'
                            f'<a href="{path.relative_to(run).with_suffix(".png")}">PNG</a><br>'
                            f'<img loading="lazy" src="{dest.relative_to(run)}">')
                page.append(swatches+"<details><summary>Контраст · "+str(len(lines))
                            +"</summary><pre>"+html.escape("\n".join(lines))+"</pre></details><ol>")
                for item in data["findings"]:
                    page.append('<li>'+html.escape(item["part"]+" "+item["reason"])+'</li>')
                page.append("</ol></details>")
        if case == "SEARCH" and not ({660, 1100} <= search_widths):
            failures.append("SEARCH missing wide or narrow dialog")
        for (part, reason), n in counts.items():
            if n >= 1:
                failures.append(f"{case} {part} {reason} ({n})")
        if baseline:
            actual = folder/"final.png"
            expected = baseline/info["locale"]/(case+".png")
            if not expected.exists() or not actual.exists():
                failures.append(case+" missing baseline or final frame")
                continue
            delta = compare(Image.open(actual).convert("RGB"),Image.open(expected).convert("RGB"),
                            folder/"diff.png")
            report[case] = delta
            if delta["error"]:
                failures.append(case+" "+delta["error"])
                page.append(f'<a href="{case}/diff.png">diff {case}</a>')
    inventory = {p.name for p in (ROOT/"qml/Hics/Files").glob("*.qml")}
    result = dict(run=info, pointers=pointers, seen=sorted(parts & inventory), unseen=sorted(inventory-parts),
                  failures=failures, frames=report)
    (run/"audit.json").write_text(json.dumps(result,ensure_ascii=False))
    page.insert(2, "<pre>"+html.escape(json.dumps({k:v for k,v in result.items() if k!="frames"},
                                                  indent=2,ensure_ascii=False))+"</pre>")
    page.append("""<script>
    document.querySelectorAll('img').forEach(image=>{
      const output=document.createElement('output');
      image.before(output);
      image.addEventListener('pointermove',e=>{
        const x=Math.floor(e.offsetX*image.naturalWidth/image.width);
        const y=Math.floor(e.offsetY*image.naturalHeight/image.height);
        output.textContent='x='+x+' y='+y;
      });
      image.addEventListener('click',()=>image.style.maxWidth=image.style.maxWidth?'':'none');
    });
    </script>""")
    (run/"index.html").write_text("\n".join(page))
    print(len(report),"frames;",len(parts & inventory),"/",len(inventory),"QML files seen")
    print(*failures, sep="\n")
    return int(bool(failures))


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("run",type=Path)
    parser.add_argument("--baseline",type=Path)
    args = parser.parse_args()
    sys.exit(audit(args.run,args.baseline))
