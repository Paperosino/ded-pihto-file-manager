"""Export deterministic HM-TST-010 pairs. Requires Pillow, ffmpeg and ffprobe."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile

from PIL import Image, ImageChops


def record(app, output, scene, actions, expected):
    spec = dict(schema=1, clock="manual", seed=42, scene=scene,
                events=[dict(ms=t, key="file-" + key, action=a) for t, key, a in actions],
                expect=dict(atMs=2000, activeChannels=0, **expected))
    source = output / f"{scene}.json"
    trace = output / f"{scene}-trace.json"
    source.write_text(json.dumps(spec))
    with tempfile.TemporaryDirectory(dir=output) as temp:
        frames = Path(temp) / "frames"
        subprocess.run([app, "--scenario", source, "--output", trace, "--film", frames],
                       check=True, timeout=60, env=dict(os.environ, QT_QPA_PLATFORM="offscreen",
                       QT_QUICK_BACKEND="software", QT_SCALE_FACTOR="1"))
        report = json.loads(trace.read_text())
        samples = report["frames"]
        if not report["passed"] or len(samples) != 120:
            raise ValueError(scene)
        previous = None
        changes = 0
        for i, frame in enumerate(samples):
            if (frame["point"], frame["ms"], frame["file"]) != ("film", round(i*1000/60), f"{i}.png"):
                raise ValueError(frame)
            with Image.open(frames / frame["file"]) as raw:
                image = raw.convert("RGB")
            if previous is not None:
                if image.size != previous.size:
                    raise ValueError("unstable viewport")
                if ImageChops.difference(image, previous).getbbox():
                    changes += 1
            previous = image
        if changes < 10:
            raise ValueError(f"{scene}: only {changes} changing frames")
        for rate in (60, 15):
            target = output / f"{scene}-{rate}.mp4"
            subprocess.run(["ffmpeg", "-nostdin", "-v", "error", "-n", "-framerate", str(rate),
                            "-i", frames / "%d.png", "-vf", "pad=ceil(iw/2)*2:ceil(ih/2)*2",
                            "-c:v", "libx264", "-threads", "2", "-crf", "12", "-pix_fmt", "yuv420p",
                            "-movflags", "+faststart", target], check=True, timeout=90)
            streams = json.loads(subprocess.check_output(["ffprobe", "-v", "error", "-count_frames",
                "-show_streams", "-of", "json", target], timeout=30))["streams"]
            video, = streams
            if (video["nb_read_frames"], video["avg_frame_rate"]) != ("120", f"{rate}/1"):
                raise ValueError(video)
        print(scene, changes, "changes, 120 frames at 60 and 15 fps")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("app", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    args.output.mkdir()
    record(args.app.resolve(), args.output, "reverse",
           [(200,"A","open"), (300,"A","close"), (400,"A","open")], dict(expanded=True))
    record(args.app.resolve(), args.output, "menu",
           [(200,"A","choose"), (550,"B","choose"), (900,"C","choose"), (1400,"C","enter")],
           dict(calls=1, result="C"))
    record(args.app.resolve(), args.output, "resize", [(200,"A","panel")], dict(width=820))
