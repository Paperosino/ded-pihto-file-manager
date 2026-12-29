"""Capture opposite directions on one build. These are release evidence, not signed goldens."""
import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

from PIL import Image
from policy import decide

ROOT = Path(__file__).resolve().parents[2]
HEADERS = ("headerNameSlot", "headerSizeSlot", "headerModifiedSlot")
CELLS = ("rowNameSlot", "fileSize", "fileModified")
FILLS = ("copyBatchFill", "copyFileFill")


def require(ok, reason):
    if not ok:
        raise ValueError(reason)


def sha(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def sources():
    return {str(p.relative_to(ROOT)): sha(p) for p in sorted((ROOT/"qml").rglob("*"))
            if p.is_file() and (p.suffix in (".qml", ".js", ".qrc") or p.name == "qmldir")}


def read_evidence(path):
    def unique(pairs):
        obj = dict(pairs)
        require(len(obj) == len(pairs), "duplicate direction field")
        return obj

    require(not path.is_symlink() and path.is_file(), "invalid evidence file")
    return json.loads(path.read_text(), object_pairs_hook=unique)


def inventory(rows):
    items = {}
    for row in rows:
        if row.get("probe") and row["opacity"] >= .99 and min(row["visible"][2:]) > 0:
            items.setdefault(row["probe"], []).append(row)
    return items


def single(items, key):
    require(len(items.get(key, [])) == 1, f"missing or duplicate {key}")
    return items[key][0]


def check(rows, rtl, copying, image):
    items = inventory(rows)
    columns = [single(items, key)["box"] for key in HEADERS]
    for key in (*HEADERS, *CELLS):
        for item in items.get(key, ()):
            box = item["box"]
            require(len(box) == 4 and all(type(n) in (float, int) and math.isfinite(n) for n in box)
                    and min(box[2:]) > 0, f"invalid column geometry {key}")
    require(max(y for _,y,_,_ in columns) - min(y for _,y,_,_ in columns) <= 1,
            "headers on different lines")
    ordered = columns[::-1] if rtl else columns
    require(all(a[0]+a[2] <= b[0]+.5 for a,b in zip(ordered, ordered[1:])), "column order")
    centers = None
    for key, header in zip(CELLS, columns):
        require(len(items.get(key, [])) == 3, f"incomplete {key}")
        boxes = sorted((cell["box"] for cell in items[key]), key=lambda box: box[1])
        for box in boxes:
            require(all(abs(box[i]-header[i]) <= 1 for i in (0,2)), f"misaligned {key}")
        require(all(a[1]+a[3] <= b[1]+.5 for a,b in zip(boxes, boxes[1:])), f"overlap {key}")
        current = [y+h/2 for _,y,_,h in boxes]
        if centers is None:
            centers = current
        else:
            require(all(abs(a-b) <= 1 for a,b in zip(centers, current)), f"row alignment {key}")
    place = single(items, "placesButton")["box"]
    require((place[0]+place[2]/2 > image.width/2) == rtl, "places side")
    for key in (("placesButton", "copyPause", "copyCancel") if copying else ("placesButton",)):
        button = single(items, key)
        require(button.get("named") and button.get("role") == 43, f"button accessibility {key}")
        require(min(button["visible"][2:]) >= 44, f"small target {key}")
    if not copying:
        require("copyPause" not in items, "list covered")
        return
    for key, fraction in zip(FILLS, (.125, .5)):
        fill = single(items, key)
        x,y,w,h = fill["track"]
        fx,fy,fw,fh = fill["box"]
        require(abs(fw-w*fraction) < 1 and abs(fx-x-(w-fw if rtl else 0)) < 1
                and abs(fy-y) <= .5 and abs(fh-h) <= .5, f"progress geometry {key}")
        # Sample actual pixels away from the rounded ends, at both sides of the track.
        def sample(t):
            return image.getpixel((int(x+w*(1-t if rtl else t)),int(y+h/2)))[:3]
        ink = sample(fraction/2)
        paper = sample((1+fraction)/2)
        require(max(abs(a-b) for a,b in zip(ink,paper)) >= 30, f"invisible progress {key}")
        require(all(max(abs(a-b) for a,b in zip(sample(t),color)) <= 10
                    for t,color in [(fraction*.7,ink),(fraction+.05,paper),(.95,paper)]),
                f"progress pixels {key}")


def check_progress_probe(output, rtl):
    markers = [line for line in output.splitlines() if line.startswith(b"PASS: both progress fills rtl=")]
    require(markers == [f"PASS: both progress fills rtl={int(rtl)}".encode()], "progress probe")


def arabic_marker(name):
    return "Qt system locale=ar_SA native-rtl=1 override=" + ("none" if name == "rtl" else "0")


def capture_series(binary, destinations):
    before, digest = sources(), sha(binary)
    # Build once per invocation. Each locale still starts fresh processes and frame directories.
    with tempfile.TemporaryDirectory() as tmp:
        plugin = Path(tmp)
        subprocess.run(["bash", ROOT/"scripts/visual/build.sh",plugin],check=True)
        for output, locale in destinations:
            _capture(binary, output, locale, plugin, before, digest)


def capture(binary, output, locale):
    capture_series(binary, [(output, locale)])


def _capture(binary, output, locale, plugin, before, digest):
    output.mkdir(mode=0o700,parents=True,exist_ok=False)
    with tempfile.TemporaryDirectory() as tmp:
        scratch = Path(tmp)
        for rtl in (False, True):
            name = "rtl" if rtl else "ltr"
            frames = scratch/name
            frames.mkdir()
            env = {k:v for k,v in os.environ.items() if not k.startswith(("HICS_FM_", "HICS_VISUAL_"))}
            env.update(HICS_VISUAL_APP=str(binary), HICS_VISUAL_DIR=str(frames),
                       HICS_VISUAL_DIRECTION="1", HICS_FM_FORCE_RTL=str(int(rtl)),
                       HICS_FM_UI_LANGUAGE=locale, HICS_FM_SMOKE_TRANSFER_FIGURE="1")
            if locale == "ar" and rtl:
                env.pop("HICS_FM_FORCE_RTL")
            result = subprocess.run([sys.executable,"-B",ROOT/"scripts/gui-smoke.py","--binary",
                                     plugin/"app","--output",scratch/(name+".png")],env=env,
                                    stdout=subprocess.PIPE, stderr=subprocess.STDOUT,timeout=120)
            paths = sorted(frames.glob("*.json"), key=lambda p:int(p.stem.split("-")[-1]))
            if result.returncode:
                sys.stderr.buffer.write(result.stdout)
                raise RuntimeError(f"{name} smoke failed: {result.returncode}")
            check_progress_probe(result.stdout, rtl)
            if locale == "ar":
                marker = arabic_marker(name).encode("ascii")
                require(result.stdout.splitlines().count(marker) == 1, "wrong or forced Arabic locale")
                (output/(name+".locale")).write_bytes(marker+b"\n")
                print("PASS Arabic Qt locale", name, "native" if rtl else "control")
            for copying, scene in [(False,"list"), (True,"copy")]:
                for path in reversed(paths):
                    rows = read_evidence(path)
                    items = inventory(rows)
                    if len(items.get("rowNameSlot",[])) != 3:
                        continue
                    if copying:
                        if not all(key in items for key in FILLS):
                            continue
                        # The fixture also exercises finalization. Select the known data phase.
                        if abs(single(items,"copyFileFill")["box"][2]/single(items,"copyFileFill")["track"][2]-.5) > .01:
                            continue
                    elif "copyCancel" in items:
                        continue
                    with Image.open(path.with_suffix(".png")) as im:
                        check(rows,rtl,copying,im.convert("RGB"))
                    stem = f"{name}-{scene}"
                    shutil.copyfile(path.with_suffix(".png"),output/(stem+".png"))
                    (output/(stem+".json")).write_text(json.dumps([r for r in rows if r.get("probe")]))
                    break
                else:
                    raise ValueError("no complete frame for "+name+" "+scene)
    require(before == sources() and digest == sha(binary), "inputs changed during capture")
    (output/"manifest.json").write_text(json.dumps(dict(locale=locale,binary=digest,qml=before,
        files={p.name:sha(p) for p in sorted(output.iterdir())}),indent=2)+"\n")
    verify(output, binary, locale)
    approved_comparison(output, locale)


def approved_comparison(output, locale, *, root=ROOT, selected=None):
    # Keep the direction evidence (including LTR controls) distinct from
    # the two PNGs that an independent reviewer may approve for this locale.
    comparison = output/"rtl-review"
    candidate = comparison/"candidate"
    for scene in ("list", "copy"):
        folder = candidate/scene
        folder.mkdir(parents=True, exist_ok=False)
        # Compare the real list and the two progress tracks. The temporary
        # home path and the free-space footer vary even on consecutive runs.
        # Full captures remain intact for geometry checks and manual review.
        with Image.open(output/f"rtl-{scene}.png") as frame:
            require(frame.size == (1100, 760), "unexpected RTL fixture size")
            area = (0, 110, 1100, 655) if scene == "list" else (196, 336, 904, 642)
            frame.crop(area).save(folder/"frame.png")
    result = decide("rtl-"+locale, candidate, comparison, selected=selected, root=root)
    require(not result["blockers"], str(result["blockers"]))
    print("PASS RTL comparison policy", locale, result["reference"])
    return result


def verify(output, binary, locale):
    manifest = read_evidence(output/"manifest.json")
    require(manifest["qml"] == sources() and manifest["binary"] == sha(binary)
            and manifest["locale"] == locale, "stale direction evidence")
    for name in ("ltr","rtl"):
        if locale == "ar":
            marker = output/(name+".locale")
            require(not marker.is_symlink() and manifest["files"][marker.name] == sha(marker)
                    and marker.read_text() == arabic_marker(name)+"\n", "Arabic runtime locale changed")
        for scene in ("list","copy"):
            stem = f"{name}-{scene}"
            for suffix in (".json",".png"):
                path = output/(stem+suffix)
                require(not path.is_symlink() and manifest["files"][path.name] == sha(path), "frame changed")
            with Image.open(output/(stem+".png")) as im:
                require(im.size == (1100, 760), "unexpected direction frame size")
                check(read_evidence(output/(stem+".json")),name=="rtl",scene=="copy",im.convert("RGB"))
    print("PASS mirrored headers, cells, controls and both progress tracks",locale)


def verify_approved_series(output, binary):
    """Recheck saved geometry and compare fresh crops, ignoring prior verdicts."""
    before = sources(), sha(binary)
    for locale in ("ru", "en", "ar"):
        folder = output / locale
        require(not folder.is_symlink() and folder.is_dir(), "invalid locale directory")
        with tempfile.TemporaryDirectory() as tmp:
            snapshot = Path(tmp)
            names = ["manifest.json"]
            for side in ("ltr", "rtl"):
                if locale == "ar":
                    names.append(side + ".locale")
                names.extend(f"{side}-{scene}.{ext}" for scene in ("list", "copy")
                             for ext in ("json", "png"))
            for name in names:
                path = folder / name
                require(not path.is_symlink() and path.is_file(), f"missing evidence {locale}/{name}")
                shutil.copyfile(path, snapshot / name)
            verify(snapshot, binary, locale)
            result = approved_comparison(snapshot, locale, selected="release")
            require(result["reference"] == "MATCH", f"{locale}: approved RTL comparison required")
    require(before == (sources(), sha(binary)), "inputs changed during RTL verification")
    print("PASS approved RTL geometry and screenshots ru en ar")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("binary",type=Path)
    parser.add_argument("output",type=Path)
    parser.add_argument("--locale",choices=("ru","en","ar"),default="ru")
    modes = parser.add_mutually_exclusive_group()
    modes.add_argument("--verify",action="store_true")
    modes.add_argument("--verify-approved-series", action="store_true",
                       help="Verify saved ru/en/ar evidence against trusted baselines without launching the app")
    args = parser.parse_args()
    if args.verify_approved_series:
        verify_approved_series(args.output.resolve(), args.binary.resolve(strict=True))
    elif args.verify:
        verify(args.output.resolve(),args.binary.resolve(strict=True),args.locale)
    else:
        capture(args.binary.resolve(strict=True),args.output.resolve(),args.locale)
