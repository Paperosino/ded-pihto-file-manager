#!/usr/bin/env python3
"""REQ-UX-003. Cancel a real archive extraction after the second private link, then undo."""
import hashlib
import os
from pathlib import Path
import re
import stat
import subprocess
import sys
import zipfile

from PIL import Image

MODES = ("extract",)
# STORE members larger than 16 KiB bypass the small-file sync window.
MEMBERS = {f"member-{i}": bytes([i]) * (32768 + i) for i in range(1, 4)}


def fixtures(home):
    with zipfile.ZipFile(home / "bundle.zip", "x", zipfile.ZIP_STORED) as archive:
        for name, data in MEMBERS.items():
            archive.writestr(name, data)


def snapshot(home):
    files = {}
    for path in home.iterdir():
        entry = path.lstat()
        if not stat.S_ISREG(entry.st_mode) or entry.st_nlink != 1:
            raise ValueError(f"unexpected archive home entry {path}")
        files[path.name] = (entry.st_dev, entry.st_ino, entry.st_ctime_ns, path.read_bytes())
    return files


def verify(root, mode, reduced, before):
    if snapshot(root / "home") != before:
        raise ValueError(f"{root}: source changed, archive published or staging file left")
    trash = root / "data/Trash"
    stage, = (trash / "files").iterdir()
    if not stat.S_ISDIR(stage.lstat().st_mode) or not re.fullmatch(r"\.hics-extract-[a-f0-9]{32}\.partial", stage.name):
        raise ValueError(f"{root}: wrong extraction stage")
    if not (trash / "info" / (stage.name + ".trashinfo")).is_file():
        raise ValueError(f"{root}: no undo metadata")
    contents = {name: details[-1] for name, details in snapshot(stage).items()}
    if contents != {name: MEMBERS[name] for name in ("member-1", "member-2")}:
        raise ValueError(f"{root}: expected exactly two complete members after undo")
    log = (root / "probe.log").read_text()
    if re.search(r"hics-fm-qml:|Ambiguous shortcut|QSignalSpy:|QML .*Error", log):
        raise ValueError(f"{root}: runtime warning")
    timing, = (line for line in log.splitlines() if line.startswith("UX003 "))
    match = re.fullmatch(rf"UX003 archive {mode} ready_ns=(\d+) frame_ns=(\d+)", timing)
    if not match or not 0 < int(match[1]) <= int(match[2]) <= 200_000_000:
        raise ValueError(f"{root}: invalid progress frame {timing}")
    hold, = (line for line in log.splitlines() if line.startswith("HOLD "))
    held = re.fullmatch(rf"HOLD archive {mode} after_sync_ns=(\d+) reduced={int(reduced)}", hold)
    if not held or int(held[1]) <= 200_000_000:
        raise ValueError(f"{root}: insufficient staging hold {hold}")
    expected = f"PASS archive {mode} sync-held UI-stop unpublished undo-bytes"
    if log.splitlines().count(expected) != 1:
        raise ValueError(f"{root}: missing unique worker cancellation")
    for name in ("running", "cancelled", "extractStatus", "extractStop"):
        with Image.open(root / f"{name}.png") as image:
            if image.convert("RGB").getcolors(1) is not None:
                raise ValueError(f"{root}: blank {name}")
    print(root.name, timing, flush=True)
    print(root.name, hold, flush=True)
    print(root.name, expected, flush=True)


def trial(app, out, mode, reduced):
    root = out / (mode + ("-reduced" if reduced else "-normal"))
    root.mkdir()
    for name in ("home", "run", "config", "cache", "data", "state", "storage"):
        (root / name).mkdir()
    (root / "storage").chmod(0o1777)
    subprocess.run([sys.executable, "-B", "scripts/view_profile.py", root / "config"], check=True)
    fixtures(root / "home")
    before = snapshot(root / "home")
    command = [
        "timeout", "-k", "3", "45", "bwrap", "--die-with-parent", "--unshare-all",
        "--new-session", "--cap-drop", "ALL", "--ro-bind", "/usr", "/usr",
        "--ro-bind-try", "/var/cache/fontconfig", "/var/cache/fontconfig",
        "--symlink", "usr/lib", "/lib", "--symlink", "usr/lib", "/lib64",
        "--ro-bind", "/etc", "/etc", "--proc", "/proc", "--dev", "/dev",
        "--ro-bind", app, "/app", "--ro-bind", out / "probe.so", "/probe.so",
        "--bind", root, "/work", "--bind", root / "storage", "/tmp",
        "--bind", root / "storage", "/var/tmp", "--chdir", "/work/home",
        "/usr/bin/env", "-i", "HOME=/work/home", f"MODE={mode}", "PATH=/usr/bin",
        f"HICS_FM_REDUCED_MOTION={int(reduced)}", "HICS_FM_UI_LANGUAGE=en",
        "XDG_STATE_HOME=/work/state", "XDG_CACHE_HOME=/work/cache", "XDG_CONFIG_HOME=/work/config",
        "XDG_DATA_HOME=/work/data", "XDG_RUNTIME_DIR=/work/run", "TMPDIR=/work/run",
        "LANG=en_US.UTF-8", "QT_SCALE_FACTOR=1", "QT_FORCE_STDERR_LOGGING=1",
        "QT_QPA_PLATFORM=offscreen", "QT_QUICK_BACKEND=software", "LD_PRELOAD=/probe.so", "/app",
    ]
    with (root / "probe.log").open("xb") as log:
        proc = subprocess.run(command, stdout=log, stderr=subprocess.STDOUT)
    if proc.returncode:
        raise ValueError(f"{root}/probe.log: exit {proc.returncode}")
    verify(root, mode, reduced, before)


def main():
    app = Path(sys.argv[1]).resolve(strict=True)
    out = Path(sys.argv[2]).resolve()
    fs = subprocess.check_output(["findmnt", "-no", "FSTYPE", "-T", out.parent], text=True).strip()
    if fs in ("", "tmpfs", "ramfs"):
        raise ValueError("archive progress requires disk-backed output")
    os.umask(0o077)
    out.mkdir()
    os.environ["TMPDIR"] = str(out)
    flags = subprocess.check_output(["pkg-config", "--cflags", "--libs", "Qt6Quick", "Qt6Test"],
                                    text=True).split()
    subprocess.run(["g++", "-std=c++20", "-shared", "-fPIC", "-Wall", "-Wextra", "-Werror",
                    Path(__file__).with_name("probe.cpp"), "-Iqa", "-o", out / "probe.so", *flags, "-ldl"], check=True)
    with (out / "inputs.sha256").open("x") as hashes:
        for path in (app, out / "probe.so"):
            with path.open("rb") as stream:
                print(hashlib.file_digest(stream, "sha256").hexdigest(), "", path, file=hashes)
    errors = []
    for mode in MODES:
        for reduced in (False, True):
            try:
                trial(app, out, mode, reduced)
            except (OSError, ValueError) as error:
                errors.append(str(error))
    if errors:
        raise SystemExit("\n".join(errors))
    print("PASS extract-progress 2/2 real-sync cancelled before publication")


if __name__ == "__main__":
    main()
