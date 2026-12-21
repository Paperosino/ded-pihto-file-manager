#!/usr/bin/env bash
# Qt's public accessibility tree, independently of any running desktop AT service.
set -euo pipefail
app=${1:?pass hics-fm-app}
out=${2:?pass a fresh output directory}
mkdir -p "$out"
for lang in en ru; do
    log="$out/$lang.log"
    QT_ACCESSIBILITY=1 HICS_FM_SMOKE_A11Y=1 HICS_FM_UI_LANGUAGE="$lang" \
        python3 -B scripts/gui-smoke.py --binary "$app" --output "$out/$lang.png" >"$log" 2>&1 || {
        cat "$log" >&2
        exit 1
    }
    python3 -B - "$lang" "$log" <<'PY'
from pathlib import Path
import re
import sys

lang, path = sys.argv[1:]
log = Path(path).read_text().replace("\u2068", "").replace("\u2069", "")
for marker in ("PASS accessible filter excludes hidden rows", "a11y probe: PASS", "real paste start/end"):
    if marker not in log:
        raise SystemExit(f"{lang}: missing {marker} in {path}")
if "QObject::connect:" in log:
    raise SystemExit(f"{lang}: invalid signal in {path}")
ranges = re.findall(r"^AT_RANGE ([024]) ([-0-9]+) ([-0-9]+) (\d+)$",log,re.M)
if ranges[:5] != [('2','0','2','3'), ('4','2','2','2'), ('4','0','0','1'),
                 ('2','0','0','2'), ('2','2','2','3')]:
    raise SystemExit(f"{lang}: wrong accessibility changes during filter: {ranges}")
rows = re.findall(r"^a11y: row name=(.+?) description=(.+?) focused=([01]) selected=([01])$",log,re.M)
if len(rows) != 3 or {r[0] for r in rows} != {"folder", "file2.txt", "file10.txt"}:
    raise SystemExit(f"{lang}: expected three distinct names after clearing filter, got {rows!r}")
if sum(int(r[2]) for r in rows) != 1:
    raise SystemExit(f"{lang}: expected exactly one focus, got {rows!r}")
folder, modified, size = ("Папка", "изменён", "1,23 МБ") if lang == "ru" else ("Folder", "modified", "1.23 MB")
for name, desc, _, _ in rows:
    kind = desc.split(",",1)[0]
    if "/" in kind or not kind or modified not in desc or ". " in desc:
        raise SystemExit(f"{lang}: expected one localized description for {name}, got {desc!r}")
    if name == "folder" and kind != folder:
        raise SystemExit(f"{lang}: expected {folder}, got {kind!r}")
    if name == "file10.txt" and (size not in " ".join(desc.split()) or "1234567" in re.sub(r"\D","",desc)):
        raise SystemExit(f"{lang}: expected rounded {size} for 1234567 bytes, got {desc!r}")
print(f"PASS {lang} accessible rows, toolbar roles, focus, filter, rounded metadata and paste announcements")
PY
done
for lang in en ru; do
    log="$out/speech-$lang.log"
    QT_ACCESSIBILITY=1 HICS_FM_SMOKE_SPEECH=1 HICS_FM_UI_LANGUAGE="$lang" \
        python3 -B scripts/gui-smoke.py --binary "$app" --output "$out/speech-$lang.png" >"$log" 2>&1 || {
        cat "$log" >&2
        exit 1
    }
    python3 -B - "$lang" "$log" <<'PY'
from pathlib import Path
import sys
lang, path = sys.argv[1:]
lines = [line for line in Path(path).read_text().splitlines() if "PASS one folder and one settled cursor" in line]
assert len(lines) == 1, (lang, lines)
spoken = " ".join(lines[0].split())
tokens = ("1,23 МБ", "3 из 3", "Выбрано") if lang == "ru" else ("1.23 MB", "3 of 3", "Selected")
assert all(token in spoken for token in (*tokens, "file10.txt")), (lang, spoken)
assert "file2.txt" not in spoken and "text/plain" not in spoken, spoken
print("PASS", lang, "coalesced cursor and folder speech")
PY
done
