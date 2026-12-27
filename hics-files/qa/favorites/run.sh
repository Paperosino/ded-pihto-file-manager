#!/usr/bin/env bash
# REQ-SRC-102. Use a reserved, deliberately non-listening loopback port.
set -euo pipefail
binary=$(realpath "$1")
base=$(realpath -m "$2")
umask 077
mkdir "$base"
mkdir -p "$base"/{home,run,config,data,cache}
python3 -B scripts/view_profile.py "$base/config"
g++ -shared -fPIC -o "$base/probe.so" qa/favorites/probe.cpp $(pkg-config --cflags --libs Qt6Quick Qt6Test)
python3 -B - "$base" "$binary" <<'PY'
from pathlib import Path
import socket
import subprocess
import sys
import tomllib
import zipfile

base, binary = Path(sys.argv[1]), sys.argv[2]
home = base / "home"
archive = home / "Blue #1.zip"
with zipfile.ZipFile(archive, "x") as z:
    z.writestr("kept.txt", b"private fixture")
archive_uri = archive.as_uri().replace("file:", "archive:") + "!/"
with socket.socket() as reserved:
    reserved.bind(("127.0.0.1", 0))
    endpoint = "sftp://127.0.0.1:%s/docs" % reserved.getsockname()[1]
    env = dict(HOME=str(home), PATH="/usr/bin", LANG="ru_RU.UTF-8",
               XDG_CONFIG_HOME=str(base/"config"), XDG_CACHE_HOME=str(base/"cache"),
               XDG_RUNTIME_DIR=str(base/"run"), XDG_DATA_HOME=str(base/"data"),
               TMPDIR=str(base/"run"), QT_QPA_PLATFORM="offscreen", QT_QUICK_BACKEND="software",
               LD_PRELOAD=str(base/"probe.so"), FAVORITE_REMOTE=endpoint,
               FAVORITE_ARCHIVE=archive_uri)
    for phase in ("write", "read"):
        subprocess.run([binary], cwd=home, env=dict(env, FAVORITE_PHASE=phase),
                       check=True, timeout=36)
        rows = tomllib.loads((base/"config/hics-fm/bookmarks.toml").read_text())["bookmark"]
        if [r["uri"] for r in rows] != [home.as_uri(), archive_uri, endpoint]:
            raise SystemExit("favorite persisted a different destination")
        if not (base/(phase+".png")).is_file():
            raise SystemExit("missing favorite frame")
print("PASS Favorites: local archive SFTP restart and unavailable endpoint")
PY
