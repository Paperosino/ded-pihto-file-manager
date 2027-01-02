#!/usr/bin/env bash
# REQ-ARCV-017. Input is synthetic. Nothing passed on the command line.
set -euo pipefail
set +x
umask 077
binary=$(realpath "$1")
base=$(realpath -m "$2")
mkdir "$base"
mkdir "$base/tmp"
export TMPDIR="$base/tmp"
g++ -shared -fPIC -o "$base/probe.so" qa/archive-aes/probe.cpp $(pkg-config --cflags --libs Qt6Quick Qt6Test)

# libarchive emits AE-1 with a CRC for this size. Check the actual version
# below so a library policy change cannot silently turn this into two AE-2 tests.
g++ -x c++ - -o "$base/ae1" -larchive <<'CPP'
#include <archive.h>
#include <archive_entry.h>
#include <iostream>
#include <string>

int main() {
  std::string fixture;
  if (!std::getline(std::cin, fixture) || fixture.empty())
    return 1;
  struct archive *a = archive_write_new();
  if (!a || archive_write_set_format_zip(a) ||
      archive_write_set_options(a, "zip:encryption=aes256") ||
      archive_write_set_passphrase(a, fixture.c_str()) ||
      archive_write_open_filename(a, "bundle.zip"))
    return 2;
  struct archive_entry *e = archive_entry_new();
  if (!e)
    return 3;
  std::string payload(1024, 'x');
  archive_entry_set_pathname(e, "content");
  archive_entry_set_filetype(e, AE_IFREG);
  archive_entry_set_perm(e, 0600);
  archive_entry_set_size(e, payload.size());
  if (archive_write_header(a, e) ||
      archive_write_data(a, payload.data(), payload.size()) != 1024)
    return 4;
  archive_entry_free(e);
  return archive_write_free(a) != ARCHIVE_OK;
}
CPP

gui() {
    local d="$base/$1"
    mkdir "$d"/{run,config,data,state,storage}
    chmod 1777 "$d/storage"
    python3 -B scripts/view_profile.py "$d/config"
    timeout 45 bwrap --die-with-parent --unshare-all --new-session --ro-bind /usr /usr \
        --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev --dir /tmp \
        --ro-bind "$binary" /app --ro-bind "$base/probe.so" /probe.so --bind "$d" /work \
        --bind "$d/storage" /var/tmp --chdir /work/home \
        /usr/bin/env -i HOME=/work/home CASE="$1" D=/work XDG_STATE_HOME=/work/state \
        XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run \
        PATH=/usr/bin LANG=ru_RU.UTF-8 QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software LD_PRELOAD=/probe.so /app \
        >"$d/application.log" 2>&1
    python3 -B - "$d" <<'PY'
from pathlib import Path
import sys
for path in Path(sys.argv[1]).rglob("*"):
    if path.is_symlink() or not path.is_file():
        continue
    data = path.read_bytes()
    if any(secret.encode(enc) in data for secret in ("btxwzfykqevh", "jxvrcmpkvswf")
           for enc in ("utf8", "utf-16le", "utf-16be")):
        sys.exit("password retained in application output")
PY
}

headers() {
    python3 -B - "$@" <<'PY'
from pathlib import Path
import struct
import sys
import zipfile
import zlib

path, expected, version = Path(sys.argv[1]), Path(sys.argv[2]), int(sys.argv[3])
raw = path.read_bytes()

def check(condition, message):
    if not condition:
        sys.exit(message)

def aes(extra):
    fields = []
    while extra:
        kind, length = struct.unpack_from("<HH", extra)
        check(len(extra) >= 4 + length, "truncated extra field")
        if kind == 0x9901:
            fields.append(extra[4:4+length])
        extra = extra[4+length:]
    check(len(fields) == 1, "expected exactly one WinZip AES extra field")
    revision, vendor, strength, method = struct.unpack("<H2sBH", fields[0])
    check((revision, vendor, strength) == (version, b"AE", 3), "wrong AES variant")
    check(method in (0, 8), "unexpected inner compression")
    return fields[0]

with zipfile.ZipFile(path) as archive:
    check(sorted(archive.namelist()) == sorted(p.name for p in expected.iterdir()), "unexpected members")
    for entry in archive.infolist():
        payload = (expected / entry.filename).read_bytes()
        crc = zlib.crc32(payload) if version == 1 else 0
        check(entry.flag_bits & 1 and entry.compress_type == 99 and entry.CRC == crc,
              "wrong central flags, method or CRC")
        offset = entry.header_offset
        sig, _, flags, method, _, _, local_crc, _, _, n, m = struct.unpack_from("<4s5H3I2H", raw, offset)
        check(sig == b"PK\x03\x04" and flags & 1 and method == 99, "wrong local header")
        check(local_crc == crc or (flags & 8 and local_crc == 0), "wrong local CRC")
        start = offset + 30 + n
        check(aes(raw[start:start+m]) == aes(entry.extra), "local and central AES disagree")
PY
}

mkdir -p "$base"/{create,read1,read2}/home "$base"/{expected1,expected2}
printf 'small' > "$base/expected2/a.txt"
python3 -B - "$base" <<'PY'
from pathlib import Path
import sys
root = Path(sys.argv[1])
(root / "expected2/b.txt").write_bytes(bytes(range(256)) * 129)
(root / "expected1/content").write_bytes(b"x" * 1024)
PY
(cd "$base/read1/home" && printf 'jxvrcmpkvswf\n' | "$base/ae1")
headers "$base/read1/home/bundle.zip" "$base/expected1" 1
cp "$base/expected2/"* "$base/create/home/"
gui create
test -s "$base/create/create.png"
test -s "$base/create/mismatch.png"
for name in a.txt b.txt; do
    cmp "$base/expected2/$name" "$base/create/home/$name"
done
test "$(find "$base/create/home" -name '*.part' -print -quit)" = ""
zip="$base/create/home/a.txt.zip"
headers "$zip" "$base/expected2" 2
printf 'jxvrcmpkvswf\n' | 7z x -y "-o$base/decoded" "$zip" >/dev/null
diff -r "$base/expected2" "$base/decoded"
echo "PASS GUI ZIP AES256 AE2 headers and 7z interoperability"
cp "$zip" "$base/read2/home/bundle.zip"
for version in 1 2; do
    gui "read$version"
    for frame in challenge retry masked done; do
        test -s "$base/read$version/$frame.png"
    done
    diff -r "$base/expected$version" "$base/read$version/home/bundle"
    test "$(find "$base/read$version/home" -name '*.part' -print -quit)" = ""
    echo "PASS GUI ZIP AES retry and extraction AE-$version"
done
