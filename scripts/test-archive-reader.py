#!/usr/bin/env python3
"""Check direct ZIP listing and reading through the shipped CLI on a private disk tree."""
from fixture_checks import fixture_check
import binascii
import io
import json
from fixture_checks import expect_equal
import os
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
from urllib.parse import quote, quote_from_bytes
import zipfile

CLI = Path(sys.argv[1]).resolve(strict=True)
PAYLOAD = b"exact\x00bytes\xff"


def member(raw, flags=0, method=0, extra=b"", descriptor=False):
    """Single stored record with independently selectable raw header fields."""
    crc = binascii.crc32(PAYLOAD)
    n = len(PAYLOAD)
    fields = (crc, n, n)
    if descriptor:
        flags |= 8
    local = struct.pack("<4s5H3I2H", b"PK\x03\x04", 20, flags, method, 0, 0,
                        *((0, 0, 0) if descriptor else fields), len(raw), 0)
    body = local + raw + PAYLOAD
    if descriptor:
        body += struct.pack("<3I", *fields)
    central = struct.pack("<4s6H3I5H2I", b"PK\x01\x02", 20, 20, flags, method, 0, 0,
                          *fields, len(raw), len(extra), 0, 0, 0, 0, 0) + raw + extra
    end = struct.pack("<4s4H2IH", b"PK\x05\x06", 0, 0, 1, 1, len(central), len(body), 0)
    return body + central + end


def archive(entries, comment=b""):
    stream = io.BytesIO()
    with zipfile.ZipFile(stream, "w", zipfile.ZIP_DEFLATED) as writer:
        for name, content in entries:
            writer.writestr(name, content)
        writer.comment = comment
    return stream.getvalue()


def invoke(*args, fail=None):
    result = subprocess.run([CLI, *args], env=dict(os.environ, TMPDIR=str(root / "absent")),
                            capture_output=True, timeout=30)
    if fail:
        assert result.returncode and not result.stdout and fail in result.stderr, (
            args, fail, result.returncode, result.stdout[:80], result.stderr[:200])
    else:
        assert not result.returncode, (args, result.stderr[:200])
    return result.stdout


def listing(uri):
    return json.loads(invoke("list", uri, "--json"))


def encoding_matrix():
    names = ("отчёт", "письмо", "работа", "книга", "план", "смета", "Заявление", "Новости",
             "Лето", "архив", "проект", "памятка", "файл", "документ", "зима", "папка",
             "таблица", "фотографии", "договор", "текст")
    for codec in ("cp866", "cp1251", "utf-8"):
        correct = 0
        for word in names:
            name = word + ".txt"
            raw = name.encode(codec)
            path.write_bytes(member(raw, flags=2048 if codec != "cp866" else 0))
            row, = listing(base)
            assert bytes(row["original_bytes"]) == raw, (codec, word, row)
            assert invoke("read", row["uri"]) == PAYLOAD, (codec, word)
            correct += row["name"] == name
        assert correct >= 18, (codec, correct, names)
        print(f"PASS {codec} {correct}/20")
    raw = b"old.txt"
    for mismatch in (0, 1):
        field = struct.pack("<BI", 1, binascii.crc32(raw) ^ mismatch) + "имя.txt".encode()
        path.write_bytes(member(raw, flags=2048, extra=struct.pack("<HH", 0x7075, len(field)) + field))
        row, = listing(base)
        assert row["name"] == ("old.txt" if mismatch else "имя.txt"), (mismatch, row)


with tempfile.TemporaryDirectory(prefix="fm-archives-") as temp:
    root = Path(temp)
    path = root / "папка !%.bin"
    base = "archive://" + quote(str(path)) + "!/"
    for name in (b"../outside", b"a/../../outside", b"a\\..\\outside", b"/outside", b"C:/outside"):
        path.write_bytes(member(name))
        invoke("list", base, fail=b"unsafe archive entry name")
        invoke("read", base + "outside", fail=b"unsafe archive entry name")
    path.write_bytes(member(b"outside"))
    for ref in ("../outside", "%2e%2e/outside", "x%5c..%5coutside"):
        invoke("read", base + ref, fail=b"unsafe archive entry name" if "%5c" in ref else b"invalid entry URI")
    print("PASS archive reader rejects traversal in member names and decoded URIs")
    before = Path("/proc/self/mountinfo").read_bytes()
    path.write_bytes(archive([]))
    fixture_check(listing(base) == [], invariant="empty ZIP")
    path.write_bytes(archive(((f"n{i}", PAYLOAD) for i in range(10_000)),
                             b"x" * 65000 + b"PK\x05\x06" + b"y" * 531))
    rows = listing(base)
    assert len(rows) == 10_000 and len(set(row["uri"] for row in rows)) == 10_000, len(rows)
    fixture_check(Path("/proc/self/mountinfo").read_bytes() == before and list(root.iterdir()) == [path])
    expect_equal(invoke("read", rows[0]["uri"]), PAYLOAD, case="invoke('read', rows[0]['uri'])")
    path.write_bytes(path.read_bytes()[:-1])
    invoke("list", base, fail=b"directory")
    photo = root / "photo.zip"
    photo.write_bytes(b"\xff\xd8\xff" + bytes(60))
    invoke("list", "archive://" + quote(str(photo)) + "!/", fail=b"not a ZIP")
    nested = "archive://archive%3A%2F%2F" + quote(str(path), safe="") + "!/inner.zip!/x"
    path.write_bytes(archive([("inner.zip", archive([("x", PAYLOAD)]))]))
    expect_equal(invoke("read", nested), PAYLOAD, case="invoke('read', nested)")
    invoke("read", nested, "--archive.max_chain_depth=1", fail=b"archive.max_chain_depth")
    for method in (9, 98):
        path.write_bytes(member(b"data", method=method))
        row, = listing(base)
        assert row["method"] == method, row
        invoke("read", row["uri"], fail=f"compression method {method}".encode())
    raw = b"folder\\file!\xff"
    contents = member(raw, descriptor=True)
    path.write_bytes(contents)
    folder, = listing(base)
    entry, = listing(folder["uri"])
    assert entry["uri"] == base + quote_from_bytes(raw.replace(b"\\", b"/")), entry
    assert bytes(entry["original_bytes"]) == raw, entry
    expect_equal(invoke("read", entry["uri"]), PAYLOAD, case="invoke('read', entry['uri'])")
    path.write_bytes(contents.replace(PAYLOAD, b"X" * len(PAYLOAD)))
    invoke("read", entry["uri"], fail=b"CRC")
    encoding_matrix()
    with zipfile.ZipFile(path, "w", allowZip64=True) as writer:
        for i in range(65_536):
            writer.writestr(str(i), b"")
    fixture_check(len(invoke("list", base).splitlines()) == 65_536, invariant="ZIP64 count")
    with path.open("wb") as disk, zipfile.ZipFile(disk, "w", allowZip64=True) as writer:
        writer.writestr("first", b"")
        writer.start_dir = (1 << 32) + 32
        writer.writestr("last", PAYLOAD)
    assert path.stat().st_size > 1 << 32, path.stat()
    expect_equal(invoke("read", base + "last"), PAYLOAD, case="invoke('read', base + 'last')")
    print("PASS ZIP64 offsets and count, central CRC, nesting, unsupported methods and direct listing")
    # Short legacy names must share the choice for the whole archive.
    names = [f"ф{i:03}" for i in range(200)]
    data = archive(((f"X{i:03}", b"") for i in range(200)))
    for i, word in enumerate(names):
        data = data.replace(f"X{i:03}".encode(), word.encode("cp866"))
    path.write_bytes(data)
    listed = listing(base)
    assert sorted(row["name"] for row in listed) == sorted(names), listed[:3]
    assert len({row["encoding"] for row in listed}) == 1, listed[:3]
    fixture_check(all(row["encoding_uncertain"] for row in listed))
    alternate = json.loads(invoke("list", base, "--json", "--encoding=cp1251"))
    expect_equal([r["uri"] for r in alternate], [r["uri"] for r in listed], case="[r['uri'] for r in alternate]")
    fixture_check(alternate[0]["name"] == "д000" and not alternate[0]["encoding_uncertain"])
    mixed = [f"{'абвгдеёжзийклмнопрстуфхцчшщъыьэюя'[i % 33]}{i:03}" for i in range(200)]
    for codec in ("cp866", "cp1251"):
        data = archive(((f"X{i:03}", b"") for i in range(200)))
        for i, word in enumerate(mixed):
            data = data.replace(f"X{i:03}".encode(), word.encode(codec))
        path.write_bytes(data)
        actual = listing(base)
        assert sorted(row["name"] for row in actual) == sorted(mixed), (codec, actual[:2])
    path.write_bytes(archive([("same/a", b"one"), ("same\\a", b"two")]))
    invoke("list", base, fail=b"duplicate normalized")
    path.write_bytes(archive([("file", b"one"), ("file/child", b"two")]))
    invoke("list", base, fail=b"shadows")
    payload = bytes(range(256)) * 5000
    path.write_bytes(archive([("large", payload), ("empty", b"")]))
    expect_equal(invoke("read", base + "empty"), b"", case="invoke('read', base + 'empty')")
    for chunk in (4096, 262144, 1048576):
        assert invoke("read", base + "large", f"--archive.io_chunk_bytes={chunk}") == payload, chunk
    invoke("read", base + "large", "--archive.io_chunk_bytes=0", fail=b"io_chunk_bytes")
    print("PASS 200 short legacy names, normalized collisions and three input block sizes")
    path.write_bytes(archive([("a/.dot", PAYLOAD), ("b/", b""), ("a/plain", b"x")]))
    expect_equal(len(listing(base + "a/")), 1, case="len(listing(base + 'a/'))")
    fixture_check(len(json.loads(invoke("list", base + "a/", "--hidden", "--json"))), '==', 2)
    expect_equal(json.loads(invoke("stat", base, "--json")), {"directory": True, "children": 2}, case="json.loads(invoke('stat', base, '--json'))")
    fixture_check(json.loads(invoke("stat", base + "a/.dot", "--json"))["size"], '==', len(PAYLOAD))
    expect_equal(listing(base + "b/"), [], case="listing(base + 'b/')")
    invoke("list", base + "missing", "--json", fail=b"not found")
    invoke("stat", base + "missing", "--json", fail=b"not found")
    print("PASS root, hidden entries, empty subdirectory, stat and no partial JSON on failure")
