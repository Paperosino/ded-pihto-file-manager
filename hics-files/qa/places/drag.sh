#!/usr/bin/env bash
# REQ-SRC-902 source half. Pair with DROP_PLACE for a real destination mutation.
set -euo pipefail
binary=$(realpath "$1")
base=$(realpath -m "$2")
umask 077
mkdir "$base"
mkdir -p "$base"/{home,run,config,data,cache}
mkdir "$base/home/Docs #1" "$base/home/Downloads"
printf '%s\n' 'XDG_DOCUMENTS_DIR="$HOME/Docs #1"' >"$base/config/user-dirs.dirs"
python3 -B scripts/view_profile.py "$base/config"
python3 -B - "$base" <<'PY'
import json
from pathlib import Path
import sys
base = Path(sys.argv[1])
uri = (base / 'home/Downloads').as_uri()
(base / 'config/hics-fm/bookmarks.toml').write_text(
    'version = 1\n[[bookmark]]\nid = "alias"\nuri = ' + json.dumps(uri)
    + '\nlabel = "My alias"\nicon = "folder"\norder = 1\n')
PY
cp "$base/config/hics-fm/bookmarks.toml" "$base/before"
g++ -shared -fPIC -o "$base/probe.so" qa/places/drag.cpp $(pkg-config --cflags --libs Qt6Quick Qt6Test)
cd "$base/home"
timeout 30 env -i HOME="$PWD" XDG_CONFIG_HOME="$base/config" XDG_CACHE_HOME="$base/cache" \
 XDG_DATA_HOME="$base/data" XDG_RUNTIME_DIR="$base/run" TMPDIR="$base/run" PATH=/usr/bin LANG=ru_RU.UTF-8 \
 QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software LD_PRELOAD="$base/probe.so" "$binary"
cmp "$base/before" "$base/config/hics-fm/bookmarks.toml"
