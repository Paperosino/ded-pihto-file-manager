#!/usr/bin/env python3
"""Exercise the CLI against private, generated ZIPs. Never extract into an existing tree."""
from fixture_checks import fixture_check
import binascii
import json
from fixture_checks import expect_equal
import os
from pathlib import Path
import pty
import signal
import stat
import struct
import subprocess
import sys
import tempfile
from urllib.parse import unquote_to_bytes
import warnings
import zipfile

CLI = Path(sys.argv[1]).resolve(strict=True)


def invoke(*args, expected=0, mask=0o022):
    result = subprocess.run([CLI, "--op", "extract", source, *args, "--json"],
                            env=env, stdin=subprocess.DEVNULL, capture_output=True, timeout=30, umask=mask)
    rows = [json.loads(row) for row in result.stdout.splitlines()]
    assert result.returncode == expected, (args, expected, result.returncode, rows[-2:], result.stderr)
    assert rows[-1]["event"] == {0: "complete", 1: "failed", 2: "usage", 3: "failed"}[expected], rows[-1]
    return rows


def path_of(uri):
    return Path(os.fsdecode(unquote_to_bytes(uri.removeprefix("file://"))))


def write(entries, method=zipfile.ZIP_STORED):
    with zipfile.ZipFile(source, "w", method) as archive:
        for name, data in entries:
            archive.writestr(name, data)


def refused(entries, reason, *args):
    write(entries)
    before = set(root.rglob("*"))
    journal_before = journal.read_bytes()
    rows = invoke(root / "unused", *args, expected=3)
    assert reason in rows[-1]["reason"], (reason, rows[-1])
    fixture_check(journal.read_bytes() == journal_before, invariant="rejected before writing but mutated history")
    fixture_check(set(root.rglob("*")) == before, invariant="preflight created output")


def special(name, mode):
    info = zipfile.ZipInfo(name)
    info.create_system = 3
    info.external_attr = mode << 16
    return info


def unicode_name(raw, name):
    item = zipfile.ZipInfo(raw)
    payload = struct.pack("<BI", 1, binascii.crc32(raw.encode())) + name.encode()
    item.extra = struct.pack("<HH", 0x7075, len(payload)) + payload
    return item


with tempfile.TemporaryDirectory(prefix="fm-extract-") as work:
    root = Path(work)
    env = dict(os.environ, HOME=work, XDG_STATE_HOME=str(root / "state"))
    env.pop("DISPLAY", None)
    env.pop("WAYLAND_DISPLAY", None)
    source = root / "example.zip"
    journal = root / "state/hics-fm/undo.jsonl"
    write([(special("dir/", stat.S_IFDIR | 0o7777), b""),
           (special("dir/item", stat.S_IFREG | 0o6755), b"exact"),
           ("empty/", b""), ("a\\b", b"normalized")])
    for n, mask in enumerate((0o022, 0o077), start=1):
        output = root / ("example" if n == 1 else "example (2)")
        rows = invoke("--beside", mask=mask)
        assert path_of(rows[-1]["output"]) == output and rows[0]["items"] == 5, rows
        expect_equal((output / "dir/item").read_bytes(), b"exact", case="(output / 'dir/item').read_bytes()")
        fixture_check((output / "empty").is_dir() and (output / "a/b").read_bytes() == b"normalized")
        for name, mode in (("dir", 0o755), ("empty", 0o755), ("dir/item", 0o644)):
            actual = stat.S_IMODE((output / name).stat().st_mode)
            assert actual == mode & ~mask, (name, mask, actual)
        history = [json.loads(line) for line in journal.read_text().splitlines()]
        for op in (rows[1]["op"], rows[-1]["op"]):
            phases = [row["k"] for row in history if row["op"] == op]
            assert phases[0] == "op.begin" and phases[-1] == "op.commit", (op, phases)
        fixture_check(not path_of(rows[1]["staging"]).exists())
    invoke(root / "example", expected=3)
    expect_equal((root / "example/dir/item").read_bytes(), b"exact", case="(root / 'example/dir/item').read_bytes()")
    print("PASS beside suffix, empty directories, umasks, no-clobber and durable journal")
    victim = root / "outside"
    victim.write_bytes(b"untouched")
    for mode in [stat.S_IFLNK, stat.S_IFIFO, stat.S_IFSOCK, stat.S_IFCHR, stat.S_IFBLK]:
        refused([(special("object", mode | 0o777), b"outside")], "special")
    fixture_check(victim.read_bytes() == b"untouched" and victim.stat().st_nlink == 1)
    refused([("x" * 256, b"x")], "255 bytes")
    refused([("p/" * 64 + "item", b"x")], "depth")
    refused([("file", b"12345")], "max_total_bytes", "--archive.max_total_bytes=4")
    for i in range(10):
        for name in (f"../outside-{i}", f"x/../../outside-{i}", f"{victim}-{i}", f"X:/item-{i}"):
            refused([(name, b"sentinel")], "unsafe archive entry")
    fixture_check(victim.read_bytes() == b"untouched", invariant="external sentinel changed")
    write(((str(i), b"") for i in range(100_001)))
    rows = invoke(root / "oversized", expected=3)
    assert "configured limit of 100000 entries" in rows[-1]["reason"] and not (root / "oversized").exists(), rows
    print("PASS links, special entries, depth, component length and size limits")
    with warnings.catch_warnings():
        warnings.filterwarnings("ignore", message="Duplicate name")
        write([("same.txt", b"one"), ("same.txt", b"two")])
    rows = invoke(root / "copies")
    expect_equal((root / "copies/same.txt").read_bytes(), b"one", case="(root / 'copies/same.txt').read_bytes()")
    expect_equal((root / "copies/same (2).txt").read_bytes(), b"two", case="(root / 'copies/same (2).txt').read_bytes()")
    expect_equal([r["renamed"] for r in rows if r["event"] == "created"], [False, True], case="[r['renamed'] for r in rows if r['event'] == 'created']")
    write([(unicode_name("aa", "имя.txt"), b"a"), (unicode_name("bb", "имя.txt"), b"b")])
    rows = invoke(root / "unicode")
    expect_equal((root / "unicode/имя.txt").read_bytes(), b"a", case="(root / 'unicode/имя.txt').read_bytes()")
    expect_equal((root / "unicode/имя (2).txt").read_bytes(), b"b", case="(root / 'unicode/имя (2).txt').read_bytes()")
    assert rows[-2]["renamed"], rows
    write([("XXXXXX", b"raw")])
    raw = "пример".encode("cp866")
    source.write_bytes(source.read_bytes().replace(b"XXXXXX", raw))
    invoke(root / "decoded", "--encoding=cp866")
    invoke(root / "original", "--raw-names")
    expect_equal((root / "decoded/пример").read_bytes(), b"raw", case="(root / 'decoded/пример').read_bytes()")
    expect_equal(os.listdir(os.fsencode(root / "original")), [raw], case="os.listdir(os.fsencode(root / 'original'))")
    print("PASS duplicate paths, transcoding collisions, CP866 and byte-exact extraction")
    write([("good", b"kept"), ("bad", b"wrong-crc")])
    source.write_bytes(source.read_bytes().replace(b"wrong-crc", b"wrong-CRC"))
    rows = invoke(root / "broken", expected=1)
    partial = path_of(rows[-1]["staging"])
    assert "CRC" in rows[-1]["reason"] and "member 2" in rows[-1]["reason"], rows
    fixture_check((partial / "good").read_bytes() == b"kept" and not (partial / "bad").exists())
    fixture_check(not (root / "broken").exists())
    print("PASS CRC refusal preserves verified prefix only in reported private staging")
    write([("data", bytes(2 << 20))], zipfile.ZIP_DEFLATED)
    fixture_check("1000:1", 'in', invoke(root / "ratio", "--confirm-ratio", expected=3)[-1]["reason"])
    write([("data", bytes(4096)), ("padding", bytes(range(256)))], zipfile.ZIP_DEFLATED)
    fixture_check("100:1", 'in', invoke(root / "warning", expected=3)[-1]["reason"])
    for answer, code in [(b"n\n", 3), (b"y\n", 0)]:
        master, slave = pty.openpty()
        try:
            os.write(master, answer)
            proc = subprocess.run([CLI, "--op", "extract", source, root / "prompt"],
                                  stdin=slave, stderr=slave, stdout=subprocess.PIPE,
                                  env=env, timeout=15)
            fixture_check(proc.returncode == code and (root / "prompt/data").exists() == (code == 0))
            fixture_check(b"100:1", 'in', os.read(master, 1024))
        finally:
            os.close(slave)
            os.close(master)
    rows = invoke(root / "warning", "--confirm-ratio")
    fixture_check(rows[0]["high_ratio"] and (root / "warning/data").stat().st_size == 4096)
    print("PASS explicit ratio confirmation and hard refusal")
    write(((str(i), b"complete") for i in range(1000)))
    with subprocess.Popen([CLI, "--op", "extract", source, root / "cancelled", "--json"],
                          env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE) as proc:
        try:
            rows = [json.loads(proc.stdout.readline()) for _ in range(3)]
            assert rows[-1]["event"] == "created", rows
            proc.send_signal(signal.SIGINT)
            rest, err = proc.communicate(timeout=10)
        finally:
            if proc.poll() is None:
                proc.kill()
    failure = json.loads(rest.splitlines()[-1])
    assert proc.returncode == 1 and failure["event"] == "failed", (failure, err)
    fixture_check(not (root / "cancelled").exists())
    expect_equal((path_of(failure["staging"]) / "0").read_bytes(), b"complete", case="(path_of(failure['staging']) / '0').read_bytes()")
    print("PASS interrupt after first verified file, explicit partial status, no published target")
