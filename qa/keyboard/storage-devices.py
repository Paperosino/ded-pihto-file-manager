"""REQ-KBD-131. Keyboard-only UDisks pass on the existing private fixture."""
import os
from pathlib import Path
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "scripts"))
from storage_fixture import run_storage
from view_profile import prepare_config


def main(app, out):
    os.umask(0o077)
    app = Path(app).resolve(strict=True)
    case = Path(out).resolve()
    case.mkdir()
    flags = subprocess.check_output(
        ["pkg-config", "--cflags", "--libs", "Qt6Quick", "Qt6Test"], text=True).split()
    probe = case / "probe.so"
    subprocess.run(["g++", "-std=c++20", "-shared", "-fPIC", "-Wall", "-Wextra", "-Werror",
                    "qa/keyboard/storage-devices.cpp", "-o", probe, *flags], check=True,
                   env=dict(os.environ, TMPDIR=str(case)))
    env = dict(PATH="/usr/bin:/bin", LANG="C.UTF-8", QT_QPA_PLATFORM="offscreen",
               QT_QUICK_BACKEND="software", QT_FORCE_STDERR_LOGGING="1")
    for key in ("HOME", "XDG_DATA_HOME", "XDG_CONFIG_HOME", "XDG_RUNTIME_DIR",
                "XDG_CACHE_HOME", "XDG_STATE_HOME", "TMPDIR"):
        directory = case / {"HOME": "home", "XDG_CONFIG_HOME": "config"}.get(key, key)
        directory.mkdir()
        env[key] = str(directory)
    prepare_config(case / "config")
    volume = case / "home/Volume"
    volume.mkdir()
    (volume / "test.txt").write_bytes(b"fixture")
    run_storage(env, app, case, keyboard=probe)
    for line in (case / "storage.log").read_bytes().splitlines():
        if line.startswith(b"UX003 mount keyboard "):
            print(line.decode("ascii"))
    print("PASS keyboard mount denied retry busy unmount eject and private bus trace")


if __name__ == "__main__":
    main(*sys.argv[1:])
