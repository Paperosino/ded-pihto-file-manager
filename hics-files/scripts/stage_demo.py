"""Release-only stage capture. Desktop recording requires an explicit local --record."""
import argparse
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import sys

from milestone_gate import CASES, ROOT, git, require


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def artifact(messages):
    apps = [m for m in messages if m["reason"] == "compiler-artifact" and m.get("executable")
            and m["target"]["name"] == "hics-fm-app" and m["target"]["kind"] == ["bin"]]
    require(len(apps) == 1, "TEST-164", "expected one app")
    profile = apps[0]["profile"]
    app = Path(apps[0]["executable"])
    require(app.parent.name == "release" and app.name == "hics-fm-app"
            and profile["debug_assertions"] is False and not profile["test"]
            and profile["opt_level"] in ("1", "2", "3", "s", "z"), "TEST-164", "non-release profile")
    return app


def preview(out):
    # A sampled release walkthrough, never a substitute for the manual screencast.
    from PIL import Image, ImageOps
    movie = out/"scenarios.mkv"
    with subprocess.Popen(["ffmpeg", "-v", "error", "-n", "-f", "rawvideo", "-pixel_format", "rgb24",
                           "-video_size", "1100x760", "-framerate", "3", "-i", "-", "-c:v",
                           "ffv1", "-threads", "2", movie], stdin=subprocess.PIPE) as encoder:
        with encoder.stdin:
            for case in CASES:
                frames = sorted((out/case/"frames").glob("*.png"), key=lambda f: f.stat().st_mtime_ns)
                for i in range(6):
                    with Image.open(frames[i*(len(frames)-1)//5]) as image:
                        encoder.stdin.write(ImageOps.pad(image.convert("RGB"), (1100, 760)).tobytes())
        require(encoder.wait() == 0, "TEST-164", "encoding failed")
    count = subprocess.check_output(["ffprobe", "-v", "error", "-count_frames", "-select_streams", "v:0",
                                     "-show_entries", "stream=nb_read_frames", "-of", "csv=p=0", movie])
    require(int(count) == len(CASES)*6, "TEST-164", "incomplete preview")
    return digest(movie)


def capture(out, record=None):
    revision = git("rev-parse", "HEAD").strip()
    log = subprocess.check_output(["cargo", "build", "--release", "--offline", "--locked",
                                   "--message-format=json", "-p", "hics-fm-app"], cwd=ROOT)
    app = artifact(map(json.loads, log.splitlines()))
    sha = digest(app)
    receipt = dict(commit=revision, profile="release", binary=sha)
    if record:
        out.mkdir(mode=0o700, parents=True, exist_ok=False)
        movie = out/"demo.mkv"
        with subprocess.Popen(["wf-recorder", "-D", "-r", "15", "-p", "threads=2", "-g", record, "-f", movie]) as recorder:
            try:
                subprocess.run([app], cwd=ROOT, check=True, timeout=360)
                require(recorder.poll() is None, "TEST-164", "recorder stopped early")
            finally:
                recorder.send_signal(2)
                try:
                    recorder.wait(timeout=15)
                except subprocess.TimeoutExpired:
                    recorder.kill()
                    raise
        subprocess.run(["ffmpeg", "-v", "error", "-xerror", "-i", movie, "-map", "0:v:0",
                        "-f", "null", "-"], check=True)
        receipt["video"] = digest(movie)
    else:
        # Synchronous geometry capture distorts SEARCH's one-second deadline.
        # Use the product probe's own screenshots for both cold and warm runs.
        visual = [name for name in CASES if name != "SEARCH"]
        subprocess.run([sys.executable, "-B", "scripts/visual/run.py", "--binary", app,
                        "--output", out, "--cases", *visual], cwd=ROOT, check=True)
        run = json.loads((out/"run.json").read_text())
        require(run["binary"] == sha and run["cases"] == dict.fromkeys(visual, 0),
                "PLAN-001", "missing release scenario")
        search = out/"SEARCH"
        subprocess.run([sys.executable, "-B", "scripts/batch-rename-smoke.py", "--binary", app,
                        "--output", search, "--flow", "search", "--locale", "ru"], cwd=ROOT, check=True)
        (search/"frames").mkdir()
        for name in ("frame.search", "frame.content", "warm.search", "warm.content", "warm.usage"):
            shutil.copy2(search/"case"/(name+".png"), search/"frames")
        receipt["frames"] = {}
        for case in CASES:
            frames = sorted((out/case/"frames").glob("*.png"))
            require(bool(frames), "PLAN-001", "no image "+case)
            receipt["frames"][case] = {p.name: digest(p) for p in frames}
        receipt["preview"] = preview(out)
    require(digest(app) == sha and git("rev-parse", "HEAD").strip() == revision,
            "TEST-164", "binary or commit changed")
    (out/"release.json").write_text(json.dumps(receipt, indent=2)+"\n")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--record", metavar="REGION", help="explicit Wayland region for wf-recorder")
    args = parser.parse_args()
    capture(args.output.resolve(), args.record)
