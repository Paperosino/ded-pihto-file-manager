"""Gate the retry on actual host files while the sandboxed APP is still open."""
import re
import subprocess
import sys
import time
import tomllib
from pathlib import Path

from PIL import Image

root = Path(sys.argv[1])
mode = sys.argv[2]
config = root / "config/hics-fm/config.toml"


def require(condition, reason):
    if not condition:
        raise RuntimeError(f"{mode} {reason}")


def snapshot(path):
    st = path.lstat()
    require(path.is_file() and not path.is_symlink(), f"invalid file {path}")
    return st.st_dev, st.st_ino, st.st_ctime_ns, st.st_mtime_ns, path.read_bytes()


def files():
    return {p: snapshot(p) for d in ("home", "dest") for p in (root / d).iterdir()}


def load(path):
    with path.open("rb") as stream:
        return tomllib.load(stream)


before = files()
original = snapshot(config)
expected = load(config)
presets = expected["ops"]["rename_presets"]
if mode == "setting":
    expected["view"] = {"single_click_open": True}
elif mode == "remove":
    presets.clear()


def verify_stop():
    require(snapshot(config) == original, "published on cancellation")
    require(files() == before, "source or destination changed")
    require(not list(config.parent.glob(".hics-pending-*")), "stage left after stop")
    if mode != "compare":
        staged = load(root / "staged.toml")
        if mode == "save":
            entry = staged["ops"]["rename_presets"][-1]
            require(entry["name"] == "edited" and entry["spec"]["mode"] == "Pattern"
                    and entry["spec"]["pattern"] == "other-{nn}", "unexpected new preset")
            presets.append(entry)
        require(staged == expected, "wrong transaction at fsync")
    (root / "retry").touch(exist_ok=False)


log = root / "probe.log"
with log.open("xb") as stream, subprocess.Popen(sys.argv[3:], stdout=stream, stderr=subprocess.STDOUT) as proc:
    deadline = time.monotonic() + 40
    while not (root / "stopped").exists():
        require(proc.poll() is None and time.monotonic() < deadline, f"no stop, see {log}")
        time.sleep(0.02)
    verify_stop()
    require(proc.wait() == 0, f"probe failed, see {log}")

require(files() == before, "retry changed source or destination")
require(not list(config.parent.glob(".hics-pending-*")), "stage left after retry")
require(load(config) == expected, "retry did not publish exactly the expected configuration")
if mode == "compare":
    require(snapshot(config) == original, "comparison rewrote preferences")
with Image.open(root / "loading.png") as image:
    image.verify()
with Image.open(root / "progress.png") as image:
    require(image.convert("RGB").getcolors(1) is None, "blank status")
lines = log.read_text().splitlines()
held, = (line for line in lines if line.startswith("HELD settings "))
delay = re.fullmatch(rf"HELD settings {mode} duration_ns=([0-9]+)", held)
require(delay and int(delay[1]) > 200_000_000, "short hold")
event, = (line for line in lines if line.startswith("UX003 "))
match = re.fullmatch(rf"UX003 settings {mode} ready_ns=([0-9]+) frame_ns=([0-9]+)", event)
require(match and 0 < int(match[1]) <= int(match[2]) <= 200_000_000, "invalid frame")
passed = f"PASS settings {mode} cancel and retry"
require(lines.count(passed) == 1, "missing or duplicate result")
print(held)
print(event)
print(passed)
