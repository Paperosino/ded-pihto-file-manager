#!/usr/bin/env bash
# Rebuild catalogs from Qt's extractor. --check compares without touching tracked files.
set -euo pipefail
cd "$(dirname "$0")/.."
case "${1:---check}" in
    --write|--check) mode=${1:---check} ;;
    *) echo "usage: $0 [--check|--write]" >&2; exit 2 ;;
esac
export TMPDIR="${TMPDIR:-/var/tmp/dpfm/tmp}"
mkdir -p "$TMPDIR"
case "$(findmnt -n -o FSTYPE -T "$TMPDIR")" in tmpfs|ramfs) echo "disk-backed TMPDIR required" >&2; exit 1 ;; esac
work=$(mktemp -d "$TMPDIR/catalogs.XXXXXXXX")
trap 'rm -rf -- "$work"' EXIT
qt=${QT_BIN_DIR:-/usr/lib/qt6/bin}
cp i18n/hics-files_{en,ru}.ts "$work/"
LC_ALL=C "$qt/lupdate" qml/Hics/Files crates/hics-fm-qt/cpp/*.cpp -no-sort -locations none -no-obsolete \
    -ts "$work"/hics-files_{en,ru}.ts 2>&1 | tee "$work/extraction.log"
# Qt may exit zero after skipping an entire malformed component.
if grep -Eq '(^|: )error:|Discarding unconsumed meta data' "$work/extraction.log"; then
    echo "incomplete translation extraction" >&2
    exit 1
fi
# Keep the project's XML indentation stable across Qt releases.
python3 -B - "$work"/hics-files_{en,ru}.ts <<'PY'
import sys
import xml.etree.ElementTree as ET
for path in sys.argv[1:]:
    tree = ET.parse(path)
    ET.indent(tree, space="    ")
    tree.write(path, encoding="utf-8", xml_declaration=True)
PY
python3 -B scripts/make-pseudolocale.py "$work/hics-files_ru.ts" "$work/hics-files_qps-ploc.ts"
for ts in "$work"/*.ts; do
    "$qt/lrelease" "$ts" -qm "${ts%.ts}.qm"
done
if [[ $mode == --write ]]; then
    cp "$work"/*.{ts,qm} i18n/
else
    for ts in "$work"/*.ts; do
        diff -u "i18n/${ts##*/}" "$ts"
        compiled=${ts%.ts}.qm
        cmp "i18n/${compiled##*/}" "$compiled"
    done
    python3 -B scripts/check-translations.py
fi
