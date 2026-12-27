"""REQ-ENG-146. Inspect Cargo's selected outputs, including native helpers."""
import json
from pathlib import Path
import re
import subprocess

ROOT = Path(__file__).resolve().parents[1]
HEAVY = re.compile(r"\[(?:lib(?:heif|raw|avcodec|avformat|avutil|swscale|unrar|archive|poppler-cpp))\.so")


def check():
    cargo = ["cargo", "build", "--locked", "--offline", "--workspace",
             "--no-default-features", "--message-format=json-render-diagnostics"]
    outputs = set()
    helper = None
    with subprocess.Popen(cargo, cwd=ROOT, stdout=subprocess.PIPE, text=True) as process:
        for line in process.stdout:
            event = json.loads(line)
            if event["reason"] == "compiler-artifact" and event["executable"]:
                outputs.add(Path(event["executable"]))
            if event["reason"] == "build-script-executed":
                out = Path(event["out_dir"])
                if out.parent.name.startswith("hics-fm-qt-"):
                    helper = out / "hics-fm-preview"
        if process.wait():
            raise SystemExit("minimal workspace build failed")
    if not helper or not helper.is_file() or helper.with_name("hics-fm-media").exists():
        raise SystemExit(f"unexpected minimal helper set in {helper}")
    if not {"hics-fm-app", "hics-fm-cli"} <= {path.name for path in outputs}:
        raise SystemExit(f"missing application or CLI in {outputs}")
    for path in sorted(outputs | {helper}):
        dynamic = subprocess.check_output(["readelf", "-d", path], text=True)
        for line in dynamic.splitlines():
            if "(NEEDED)" in line and HEAVY.search(line):
                raise SystemExit(f"{path}: forbidden native dependency {line}")
    print("PASS REQ-ENG-146 minimal workspace, preview only, no heavy ELF dependencies")


if __name__ == "__main__":
    check()
