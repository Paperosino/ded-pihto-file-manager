#!/usr/bin/env python3
"""Independent runtime QA for text/SVG thumbnails from hics-fm-preview.

The script launches the built helper with a regular fixture on descriptor 0,
clears the environment, and inspects the actual stdout protocol.  It checks a
plain UTF-8 text page, a safe coloured SVG, active/external SVG, a desktop
entry and NUL binary text.  It also feeds PNG fixtures with canonical,
percent-encoded screenshot-style names through the helper's raster path.

Scope limit: hics-fm-preview returns PNG and has no L2 storage or config
interface.  This script therefore cannot prove WebP/AVIF selection, the
default of thumbs.l2_codec, or that a canonical screenshot name selects a
lossless L2 entry.  Those requirement areas are printed as NOT VERIFIED and
are never reported as PASS.

Usage:
    python3 -B qa/thumbnail-l2/acceptance.py --helper PATH [--work DIR]

Exit: 0 helper assertions passed, 1 a helper/setup assertion failed, 2 bad args.
"""
from __future__ import annotations

import argparse
import binascii
import os
from pathlib import Path
import signal
import struct
import subprocess
import sys
import tempfile
import urllib.parse
import zlib

IDS = ("REQ-THM-016", "REQ-THM-024")
PNG_SIG = b"\x89PNG\r\n\x1a\n"
MAX_THUMB_REPLY = 512 * 1024


class QAError(RuntimeError):
    pass


class Report:
    def __init__(self) -> None:
        self.passes = 0
        self.failures = 0

    def check(self, rid: str, name: str, ok: bool, detail: str) -> bool:
        if ok:
            self.passes += 1
            status = "PASS"
        else:
            self.failures += 1
            status = "FAIL"
        print(f"{status} {rid} {name}: {detail}", flush=True)
        return ok

    def emit(self) -> int:
        print(
            f"SUMMARY thumbnail-l2 (helper-only): {self.passes} PASS, "
            f"{self.failures} FAIL; L2 storage/codec assertions NOT VERIFIED",
            flush=True,
        )
        print(
            "NOT VERIFIED REQ-THM-016 l2-storage: hics-fm-preview emits PNG; "
            "its reply contains neither the L2 WebP/AVIF bytes nor a lossless flag",
            flush=True,
        )
        print(
            "NOT VERIFIED REQ-THM-016 screenshot-l2-classification: descriptor 0 "
            "does not carry the source name; canonical screenshot names cannot select"
            " an L2 path through this helper",
            flush=True,
        )
        print(
            "NOT VERIFIED REQ-THM-024 l2-codec-config: the helper has no "
            "thumbs.l2_codec/default interface; run the product config/runtime tests "
            "separately",
            flush=True,
        )
        return 1 if self.failures else 0


class DecodedPng:
    __slots__ = ("width", "height", "color_type", "bpp", "stride", "rows")

    def __init__(self, width: int, height: int, color_type: int,
                 rows: bytearray) -> None:
        self.width = width
        self.height = height
        self.color_type = color_type
        self.bpp = 4 if color_type == 6 else 3
        self.stride = width * self.bpp
        self.rows = rows


def chunk(kind: bytes, data: bytes) -> bytes:
    crc = binascii.crc32(kind + data) & 0xFFFFFFFF
    return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", crc)


def make_rgba_png(width: int, height: int, rgba: tuple[int, int, int, int]) -> bytes:
    ihdr = struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)
    row = b"\x00" + bytes(rgba) * width
    raw = row * height
    return (PNG_SIG + chunk(b"IHDR", ihdr)
            + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b""))


def parse_png(png: bytes, max_side: int = 256) -> DecodedPng:
    if len(png) < 33 or not png.startswith(PNG_SIG):
        raise QAError("reply PNG has no valid 8-byte signature")
    pos = 8
    first = True
    ihdr = None
    idat = bytearray()
    saw_iend = False
    while pos < len(png):
        if len(png) - pos < 12:
            raise QAError(f"truncated PNG chunk header at offset {pos}")
        length = struct.unpack_from(">I", png, pos)[0]
        end = pos + 12 + length
        if end > len(png):
            raise QAError(f"PNG chunk length {length} at offset {pos} exceeds the reply")
        kind = png[pos + 4:pos + 8]
        data = png[pos + 8:pos + 8 + length]
        stored_crc = struct.unpack_from(">I", png, pos + 8 + length)[0]
        actual_crc = binascii.crc32(kind + data) & 0xFFFFFFFF
        if stored_crc != actual_crc:
            raise QAError(
                f"PNG chunk {kind!r} CRC mismatch: stored={stored_crc:#x} "
                f"actual={actual_crc:#x}")
        if first and kind != b"IHDR":
            raise QAError(f"first PNG chunk is {kind!r}, not IHDR")
        first = False
        if kind == b"IHDR":
            if ihdr is not None:
                raise QAError("PNG contains more than one IHDR")
            if length != 13:
                raise QAError(f"IHDR length is {length}, expected 13")
            ihdr = struct.unpack(">IIBBBBB", data)
        elif kind == b"IDAT":
            idat.extend(data)
        elif kind == b"IEND":
            if length != 0:
                raise QAError(f"IEND length is {length}, expected 0")
            saw_iend = True
            pos = end
            if pos != len(png):
                raise QAError(f"PNG has {len(png) - pos} trailing bytes after IEND")
            break
        pos = end
    if ihdr is None:
        raise QAError("PNG has no IHDR")
    if not saw_iend:
        raise QAError("PNG has no IEND")
    if not idat:
        raise QAError("PNG has no IDAT data")
    width, height, depth, color_type, compression, filtering, interlace = ihdr
    if not (1 <= width <= max_side and 1 <= height <= max_side):
        raise QAError(f"thumbnail PNG size {width}x{height} is outside 1..{max_side}")
    if depth != 8:
        raise QAError(f"PNG bit depth is {depth}, expected 8")
    if color_type not in (2, 6):
        raise QAError(f"PNG colour type is {color_type}, expected RGB(2) or RGBA(6)")
    if (compression, filtering, interlace) != (0, 0, 0):
        raise QAError(
            f"PNG uses unsupported compression/filter/interlace "
            f"{compression}/{filtering}/{interlace}")
    bpp = 4 if color_type == 6 else 3
    stride = width * bpp
    inflater = zlib.decompressobj()
    try:
        raw = inflater.decompress(bytes(idat)) + inflater.flush()
    except zlib.error as exc:
        raise QAError(f"invalid PNG IDAT zlib stream: {exc}") from exc
    if not inflater.eof or inflater.unused_data:
        raise QAError("PNG IDAT stream is incomplete or has trailing compressed data")
    expected = height * (stride + 1)
    if len(raw) != expected:
        raise QAError(f"PNG scanlines decode to {len(raw)} bytes, expected {expected}")
    rows = bytearray(height * stride)
    previous = bytearray(stride)
    offset = 0
    for y in range(height):
        filter_type = raw[offset]
        offset += 1
        row = bytearray(raw[offset:offset + stride])
        offset += stride
        if filter_type == 1:
            for x in range(stride):
                left = row[x - bpp] if x >= bpp else 0
                row[x] = (row[x] + left) & 0xFF
        elif filter_type == 2:
            for x in range(stride):
                row[x] = (row[x] + previous[x]) & 0xFF
        elif filter_type == 3:
            for x in range(stride):
                left = row[x - bpp] if x >= bpp else 0
                row[x] = (row[x] + ((left + previous[x]) >> 1)) & 0xFF
        elif filter_type == 4:
            for x in range(stride):
                left = row[x - bpp] if x >= bpp else 0
                up = previous[x]
                upper_left = previous[x - bpp] if x >= bpp else 0
                estimate = left + up - upper_left
                pa = abs(estimate - left)
                pb = abs(estimate - up)
                pc = abs(estimate - upper_left)
                predictor = left if pa <= pb and pa <= pc else (up if pb <= pc else upper_left)
                row[x] = (row[x] + predictor) & 0xFF
        elif filter_type != 0:
            raise QAError(f"row {y} uses invalid PNG filter {filter_type}")
        rows[y * stride:(y + 1) * stride] = row
        previous = row
    return DecodedPng(width, height, color_type, rows)


def rgba_at(png: DecodedPng, x: int, y: int) -> tuple[int, int, int, int]:
    offset = y * png.stride + x * png.bpp
    if png.bpp == 4:
        return (png.rows[offset], png.rows[offset + 1],
                png.rows[offset + 2], png.rows[offset + 3])
    return (png.rows[offset], png.rows[offset + 1], png.rows[offset + 2], 255)


def parse_isolation(raw: bytes) -> tuple[str, bytes]:
    if len(raw) > MAX_THUMB_REPLY:
        raise QAError(
            f"helper reply is {len(raw)} bytes, above the {MAX_THUMB_REPLY}-byte parent cap")
    end = raw.find(b"\n")
    if end < 0 or end > 64:
        raise QAError("helper reply has no bounded isolation header")
    if not raw.startswith(b"S:"):
        raise QAError("helper reply does not start with the S: isolation header")
    try:
        level = raw[2:end].decode("ascii")
    except UnicodeDecodeError as exc:
        raise QAError("helper isolation level is not ASCII") from exc
    if level != "seccomp+landlock":
        raise QAError(
            f"helper isolation level is {level!r}, expected 'seccomp+landlock' "
            "with a cleared environment")
    return level, raw[end + 1:]


def run_helper(helper: Path, fixture: Path, arguments: list[str]) -> tuple[int, bytes, bytes]:
    with fixture.open("rb") as source:
        process = subprocess.Popen(
            [str(helper), *arguments],
            stdin=source,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            env={},
            start_new_session=True,
        )
        try:
            stdout, stderr = process.communicate(timeout=10)
        except subprocess.TimeoutExpired:
            try:
                os.killpg(process.pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
            process.communicate()
            raise QAError("helper exceeded the 10-second QA timeout")
    return process.returncode, stdout, stderr


def short(data: bytes, limit: int = 100) -> str:
    text = data.decode("utf-8", "replace").replace("\n", "\\n")
    return text if len(text) <= limit else text[:limit] + "..."


def success_png(helper: Path, fixture: Path, expected: tuple[int, int]
                ) -> tuple[DecodedPng, int]:
    returncode, raw, stderr = run_helper(helper, fixture, ["--thumbnail-source"])
    if returncode != 0:
        raise QAError(
            f"helper exit={returncode}, expected 0; stderr={short(stderr)!r}")
    _level, payload = parse_isolation(raw)
    if payload.startswith(b"E:"):
        raise QAError(f"helper refused a positive fixture: {short(payload)!r}")
    header_end = payload.find(b"\n")
    if header_end < 0 or header_end > 32:
        raise QAError("source-thumbnail reply has no bounded D: dimensions header")
    header = payload[:header_end]
    parts = header.split(b":")
    if len(parts) != 3 or parts[0] != b"D" or not parts[1].isdigit() or not parts[2].isdigit():
        raise QAError(f"source-thumbnail dimensions header is invalid: {header!r}")
    width, height = int(parts[1]), int(parts[2])
    if (width, height) != expected:
        raise QAError(
            f"reply declares D:{width}:{height}, expected D:{expected[0]}:{expected[1]}")
    rest = payload[header_end + 1:]
    if not rest.startswith(b"P\n"):
        raise QAError(f"source-thumbnail payload does not start with P\\n: {short(rest)!r}")
    png = rest[2:]
    decoded = parse_png(png)
    if (decoded.width, decoded.height) != (width, height):
        raise QAError(
            f"PNG is {decoded.width}x{decoded.height}, but D header declared {width}x{height}")
    return decoded, len(raw)


def refusal(helper: Path, fixture: Path, expected_code: str) -> str:
    returncode, raw, stderr = run_helper(helper, fixture, ["--thumbnail-source"])
    if returncode != 1:
        raise QAError(
            f"helper exit={returncode}, expected 1 for refusal; stderr={short(stderr)!r}")
    _level, payload = parse_isolation(raw)
    expected = f"E:{expected_code}\n".encode("ascii")
    if payload != expected:
        raise QAError(
            f"reply payload is {short(payload)!r}, expected {expected.decode('ascii')!r}")
    return f"exit=1, S:seccomp+landlock, {expected_code}"


def check_text(helper: Path, fixture: Path, report: Report) -> None:
    try:
        png, reply_bytes = success_png(helper, fixture, (256, 256))
        if (png.width, png.height) != (256, 256):
            raise QAError(f"text PNG is {png.width}x{png.height}, expected 256x256")
        total = png.width * png.height
        opaque = white = ink = 0
        for y in range(png.height):
            for x in range(png.width):
                red, green, blue, alpha = rgba_at(png, x, y)
                if alpha == 255:
                    opaque += 1
                if red >= 245 and green >= 245 and blue >= 245:
                    white += 1
                if red <= 96 and green <= 96 and blue <= 96:
                    ink += 1
        if opaque != total:
            raise QAError(f"text page has {total - opaque} non-opaque pixels")
        if white * 100 < total * 80:
            raise QAError(f"text page white background is only {white}/{total} pixels")
        if ink < 100:
            raise QAError(f"text page has only {ink} dark glyph pixels; rendering is blank")
        detail = (
            f"exit=0, S:seccomp+landlock, D:256:256, P+PNG 256x256, "
            f"reply={reply_bytes}B, white_pixels={white}, glyph_pixels={ink}")
    except (QAError, OSError) as exc:
        report.check("REQ-THM-016", "helper-text-png", False, str(exc))
    else:
        report.check("REQ-THM-016", "helper-text-png", True, detail)


def check_svg(helper: Path, fixture: Path, report: Report) -> None:
    try:
        png, reply_bytes = success_png(helper, fixture, (256, 128))
        if (png.width, png.height) != (256, 128):
            raise QAError(f"SVG PNG is {png.width}x{png.height}, expected 256x128")
        target = (0x33, 0x66, 0x99)
        checked = 0
        for y in range(1, png.height - 1):
            for x in range(1, png.width - 1):
                pixel = rgba_at(png, x, y)
                if pixel[3] != 255 or any(
                        abs(pixel[index] - target[index]) > 4 for index in range(3)):
                    raise QAError(
                        f"safe SVG pixel ({x},{y}) is {pixel}, expected opaque {target}")
                checked += 1
        if checked == 0:
            raise QAError("safe SVG produced no interior pixels to verify")
        detail = (
            f"exit=0, S:seccomp+landlock, D:256:128, P+PNG 256x128, "
            f"interior_pixels={checked} all #336699, reply={reply_bytes}B")
    except (QAError, OSError) as exc:
        report.check("REQ-THM-016", "helper-safe-svg-render", False, str(exc))
    else:
        report.check("REQ-THM-016", "helper-safe-svg-render", True, detail)


def check_refusal(helper: Path, fixture: Path, name: str,
                  expected_code: str, report: Report) -> None:
    try:
        detail = refusal(helper, fixture, expected_code)
    except (QAError, OSError) as exc:
        report.check("REQ-THM-016", name, False, str(exc))
    else:
        report.check("REQ-THM-016", name, True, detail)


def check_canonical_screenshot(helper: Path, fixture: Path, report: Report) -> None:
    encoded_name = urllib.parse.quote(fixture.name, safe="")
    label = f"helper-canonical-screenshot {encoded_name}"
    try:
        uri = "file://" + urllib.parse.quote_from_bytes(os.fsencode(fixture), safe="/~")
        if "%20" not in uri:
            raise QAError("fixture filename did not produce a canonical percent-encoded space")
        png, reply_bytes = success_png(helper, fixture, (48, 48))
        if (png.width, png.height) != (48, 48):
            raise QAError(f"screenshot PNG is {png.width}x{png.height}, expected 48x48")
        target = (30, 60, 90)
        for y in range(png.height):
            for x in range(png.width):
                pixel = rgba_at(png, x, y)
                if pixel[3] != 255 or any(
                        abs(pixel[index] - target[index]) > 4 for index in range(3)):
                    raise QAError(
                        f"screenshot pixel ({x},{y}) is {pixel}, expected opaque {target}")
        detail = (
            f"canonical name {encoded_name!r} includes percent-encoded spaces; "
            f"helper exit=0, P+PNG 48x48, reply={reply_bytes}B; "
            "L2 lossless selection is outside the helper protocol")
    except (QAError, OSError) as exc:
        report.check("REQ-THM-016", label, False, str(exc))
    else:
        report.check("REQ-THM-016", label, True, detail)


def filesystem_type(path: Path) -> str:
    result = subprocess.run(
        ["findmnt", "-n", "-o", "FSTYPE", "-T", str(path)],
        check=False, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
    if result.returncode != 0 or not result.stdout.strip():
        raise QAError(
            "cannot determine the work-directory filesystem type with findmnt; "
            "refusing to use an unverified directory")
    return result.stdout.strip().splitlines()[0]


def ensure_disk_dir(path: Path) -> Path:
    probe = path
    while not probe.exists():
        if probe.parent == probe:
            break
        probe = probe.parent
    kind = filesystem_type(probe)
    if kind in {"tmpfs", "ramfs"}:
        raise QAError(f"refusing {kind} work directory {path}")
    path.mkdir(parents=True, exist_ok=True)
    if not path.is_dir():
        raise QAError(f"work path {path} is not a directory")
    kind = filesystem_type(path)
    if kind in {"tmpfs", "ramfs"}:
        raise QAError(f"refusing {kind} work directory {path}")
    return path


def run_checks(helper: Path, run_dir: Path, report: Report) -> None:
    text = run_dir / "notes.txt"
    text.write_bytes(
        b"HICS Files\nThumbnail QA 0123456789\nsecond bounded line\n")
    check_text(helper, text, report)

    svg = run_dir / "safe-icon.svg"
    svg.write_text(
        '<svg xmlns="http://www.w3.org/2000/svg" width="64" height="32">'
        '<rect width="64" height="32" fill="#336699"/></svg>',
        encoding="utf-8")
    check_svg(helper, svg, report)

    active = run_dir / "active-script.svg"
    active.write_text(
        '<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16">'
        '<script>alert(1)</script><rect width="16" height="16"/></svg>',
        encoding="utf-8")
    check_refusal(helper, active, "helper-active-svg-refused", "unsupported", report)

    external = run_dir / "external-image.svg"
    external.write_text(
        '<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16">'
        '<image href="file:///etc/passwd" width="16" height="16"/></svg>',
        encoding="utf-8")
    check_refusal(helper, external, "helper-external-svg-refused", "unsupported", report)

    desktop = run_dir / "launch.desktop"
    desktop.write_bytes(b"[Desktop Entry]\nType=Application\nExec=false\n")
    check_refusal(helper, desktop, "helper-desktop-entry-refused", "unsupported", report)

    binary = run_dir / "binary.txt"
    binary.write_bytes(b"text\x00with a control byte\n")
    check_refusal(helper, binary, "helper-binary-text-refused", "unsupported", report)

    screenshot_bytes = make_rgba_png(48, 48, (30, 60, 90, 255))
    for name in ("Screenshot 2026-12-22 at 10.00.png",
                 "Снимок экрана 2026-12-22.png"):
        shot = run_dir / name
        shot.write_bytes(screenshot_bytes)
        check_canonical_screenshot(helper, shot, report)


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--helper", type=Path, required=True,
                        help="path to the built hics-fm-preview executable")
    parser.add_argument("--work", type=Path,
                        default=Path("/var/tmp/hics-thumbnail-l2-qa"),
                        help="disk-backed parent for the temporary fixture directory")
    args = parser.parse_args(argv[1:])
    helper = args.helper.resolve()
    if not helper.is_file() or not os.access(helper, os.X_OK):
        print(f"FAIL setup: helper is not an executable regular file: {helper.name}",
              file=sys.stderr)
        return 1
    report = Report()
    try:
        work_parent = ensure_disk_dir(args.work.resolve())
        with tempfile.TemporaryDirectory(prefix="run-", dir=str(work_parent)) as temporary:
            run_checks(helper, Path(temporary), report)
    except (QAError, OSError) as exc:
        print(f"FAIL setup: {exc}", file=sys.stderr)
        return 1
    return report.emit()


if __name__ == "__main__":
    sys.exit(main(sys.argv))
