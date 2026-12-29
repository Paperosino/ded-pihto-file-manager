#!/usr/bin/env python3
"""REQ-UX-003. One private disk profile per archive operation and motion mode."""
import hashlib
import io
import os
from pathlib import Path
import re
import stat
import subprocess
import sys
import tarfile
import zipfile

from PIL import Image

MODES = ("tar", "aes", "add-tar", "add-zip")


def fixtures(home, mode):
    (home / "a.txt").write_bytes(b"selected payload\n" * 100)
    previous = b"keep original bytes\n"
    if mode == "add-zip":
        with zipfile.ZipFile(home / "existing.zip", "x", zipfile.ZIP_DEFLATED) as archive:
            archive.writestr("kept.txt", previous)
    elif mode == "add-tar":
        with tarfile.open(home / "existing.tar", "x:", format=tarfile.USTAR_FORMAT) as archive:
            info = tarfile.TarInfo("kept.txt")
            info.size = len(previous)
            archive.addfile(info, io.BytesIO(previous))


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
    expected = f"PASS archive {mode} sync-held UI-stop status=3 unpublished part-removed"
    if log.splitlines().count(expected) != 1:
        raise ValueError(f"{root}: missing unique worker cancellation")
    for name in ("running", "stopping", "cancelled", "tarNotice", "tarNoticeClose"):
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
    fixtures(root / "home", mode)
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
                    "qa/archive-progress/probe.cpp", "-o", out / "probe.so", *flags, "-ldl"], check=True)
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
    print("PASS archive-progress 8/8 real-sync cancelled before publication")


if __name__ == "__main__":
    main()
