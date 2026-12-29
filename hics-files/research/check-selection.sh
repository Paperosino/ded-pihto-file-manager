#!/usr/bin/env bash
# Run from hics-files. Small source-only checks, without the workspace build.
set -euo pipefail
case $(findmnt -n -o FSTYPE -T "${TMPDIR:?use a disk-backed TMPDIR}") in
    ""|tmpfs|ramfs) exit 2 ;;
esac
d=$(mktemp -d "$TMPDIR/selection.XXXXXXXX")
trap 'rm -rf -- "$d"' EXIT
src=crates/hics-fm-core/src
cp "$src/selection.rs" "$d/"
{
    sed -n '/^\/\/\/ Stable identity within one directory generation/,/^pub struct EntryIndex(/ {
        /^mod /!p
    }' "$src/lib.rs"
    echo 'mod selection; pub use selection::Selection;'
} > "$d/lib.rs"
grep -q '^pub struct EntryIndex(' "$d/lib.rs"
rustc --edition 2024 --crate-name hics_fm_core --crate-type rlib "$d/lib.rs" --out-dir "$d"
rustdoc --edition 2024 --crate-name hics_fm_core --test "$d/lib.rs" \
    --extern hics_fm_core="$d/libhics_fm_core.rlib" --test-args=--test-threads=1 | tee "$d/rustdoc.log"
python3 -B - "$d" <<'PYTHON'
from pathlib import Path
import re
import sys
base = Path(sys.argv[1])
methods = set(re.findall(r"^    pub fn (\w+)", (base / "selection.rs").read_text(), re.M))
passed = set(re.findall(r"selection::Selection::(\w+) \(line \d+\) \.\.\. ok$",
                        (base / "rustdoc.log").read_text(), re.M))
if not methods or methods - passed:
    raise SystemExit(f"missing passing Selection examples: {sorted(methods - passed)}")
print(f"Selection methods covered: {len(methods)}")
PYTHON
rustc --edition 2024 --test "$d/lib.rs" -o "$d/selection"
"$d/selection" --test-threads=1
rustc --edition 2024 --test "$src/keymap.rs" -o "$d/keymap"
"$d/keymap" --test-threads=1
python3 -B scripts/test-virtual-keys.py
python3 -B scripts/test-atspi-coverage.py
