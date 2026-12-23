"""Drive View → property column on real local data and independently check labels."""
import binascii
import io
import os
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import zlib

from PIL import Image

from fixture_checks import expect_equal

binary = Path(sys.argv[1]).resolve(strict=True)
out = Path(sys.argv[2]).resolve()
out.mkdir(parents=True, exist_ok=False)


def chunk(kind, raw):
    return struct.pack(">I", len(raw)) + kind + raw + struct.pack(">I", binascii.crc32(kind+raw))


with tempfile.TemporaryDirectory(prefix="hics-fm-smoke-") as tmp:
    base = Path(tmp)
    home = base/"home"
    home.mkdir()
    (home/"folder").mkdir()
    file = home/"sample.png"
    pixels = (b"\x00"+b"\xff\0\0"*37)*13
    image = (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", 37, 13, 8, 2, 0, 0, 0))
             + chunk(b"IDAT", zlib.compress(pixels)) + chunk(b"IEND", b""))
    file.write_bytes(image)
    file.chmod(0o640)
    (home/"zzz.txt").write_bytes(b"untouched")
    env = dict(PATH="/usr/bin:/bin", TMPDIR=os.environ["TMPDIR"], HOME=str(home), LANG="ru_RU.UTF-8",
               XDG_CACHE_HOME=str(base/"cache"), XDG_CONFIG_HOME=str(base/"config"),
               XDG_STATE_HOME=str(base/"state"), XDG_DATA_HOME=str(base/"data"),
               QT_QPA_PLATFORM="offscreen", QT_QUICK_BACKEND="software",
               DBUS_SESSION_BUS_ADDRESS="unix:path="+str(base/"absent"))
    for action, value in (("fields", '{"year":"2026"}'), ("xdg-rating", "5"), ("rating", "4"),
                          ("comment", "Заметка"), ("xdg-comment", "External"),
                          ("tags-set", '["One","Two"]'), ("color", "blue")):
        subprocess.run([binary.with_name("hics-fm-cli"), "--meta", file, action, value],
                       stdout=subprocess.DEVNULL, env=env, check=True, timeout=10)
    os.setxattr(file, "user.project", b"<b>literal</b>\nend")
    os.setxattr(file, "user.hics.opened", b"31")
    attrs = {key: os.getxattr(file, key) for key in os.listxattr(file)}
    stat = file.stat()

    def probe(name, key, expected, reopen=False):
        frame = out/(name+".png")
        flags = dict(HICS_FM_SMOKE_HEADER_GEOMETRY="1", HICS_FM_SMOKE_OUTPUT=str(frame),
                     HICS_FM_EXPECTED_ROWS="3", HICS_FM_TEST_PROPERTY=key, HICS_FM_TEST_VALUE=str(expected))
        if reopen:
            flags["HICS_FM_TEST_REOPEN"] = "1"
        result = subprocess.run([binary, "--smoke-test"], env=dict(env, **flags),
                                capture_output=True, timeout=35)
        text = (result.stdout+result.stderr).decode(errors="replace")
        (out/(name+".log")).write_text(text)
        if (result.returncode or f"PASS visible property [{key}]" not in text or not frame.is_file()
                or "hics-fm-qml:" in text or "Binding loop" in text):
            raise RuntimeError(f"{name} rc={result.returncode} {text[-1600:]}")
        expect_equal(file.read_bytes(), image, case=name)
        expect_equal({k: os.getxattr(file, k) for k in os.listxattr(file)}, attrs, case=name)
        print("PASS list property", name, flush=True)

    probe("custom", "field:year", "2026")
    probe("restart", "field:year", "2026", True)
    for key, value in (("xdg-rating", 5), ("rating", 4), ("resolution", "37 × 13"),
                       ("tags", "One, Two"), ("color", "blue"), ("comment", "Заметка"),
                       ("xdg-comment", "External"), ("opened", 31), ("uid", stat.st_uid),
                       ("gid", stat.st_gid), ("mode", "0640"), ("links", stat.st_nlink),
                       ("inode", stat.st_ino), ("user.project", "<b>literal</b>�end")):
        probe(key, key, value)
    probe("absent", "user.notset", "—")
    # Keep the misleading .png suffix throughout. Pillow independently decodes
    # every generated image, including our uncompressed three-channel PSD.
    for index, kind in enumerate(("JPEG", "BMP", "WEBP", "PSD", "QOI", "DDS", "ICO", "PCX", "PPM", "TIFF")):
        w, h = (32, 32) if kind == "ICO" else (41 + index, 17 + index)
        buf = io.BytesIO()
        if kind == "PSD":
            buf.write(struct.pack(">4sH6xHIIHH12xH", b"8BPS", 1, 3, h, w, 8, 3, 0))
            buf.write(bytes(w*h*3))
        else:
            Image.new("RGB", (w, h), "red").save(buf, format=kind, **({"sizes": [(w,h)]} if kind=="ICO" else {}))
        image = buf.getvalue()
        with Image.open(io.BytesIO(image)) as decoded:
            decoded.load()
            expect_equal(decoded.size, (w,h), case=kind)
        file.write_bytes(image)
        probe(kind, "resolution", f"{w} × {h}", reopen=index>0)
    image = b"\xff\xd8\xff\xe1\xff\xff"
    file.write_bytes(image)
    probe("broken", "resolution", "—", reopen=True)
    probe("hide", "", "")
    probe("hidden-restart", "", "", True)
