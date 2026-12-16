#!/usr/bin/env python3
"""Exercise the CLI against private real files and an isolated SQLite cache."""
import json
import os
from pathlib import Path
import random
import sqlite3
import subprocess
import sys
import tempfile

cli = Path(sys.argv[1]).resolve(strict=True)
with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    item = root / os.fsdecode(b"item-\xff")
    item.write_bytes(b"untouched")
    database = root / "cache/hics-fm/meta.sqlite"
    env = dict(os.environ, HOME=tmp, XDG_CACHE_HOME=str(root / "cache"))

    def call(*args, path=item, status=0, warning=False):
        result = subprocess.run([cli, "--meta", path, *args, "--json"], env=env,
                                capture_output=True, timeout=10)
        assert result.returncode == status, (args[:1], status, result.returncode, result.stdout[:300])
        if warning:
            assert b"clamped" in result.stderr, result.stderr
        return json.loads(result.stdout)

    def indexed():
        db = sqlite3.connect(database)
        try:
            return dict(db.execute("SELECT field,value FROM own_attr WHERE ino=?", (item.stat().st_ino,)))
        finally:
            db.close()

    assert call()["values"] == {}
    os.setxattr(item, b"user.\xff", b"private")
    os.setxattr(item, "user.xdg.tags", rb"One\,Two,three\\four")
    assert call("tag-add", "Работа")["values"]["tags"] == ["One,Two", "three\\four", "Работа"]
    call("tag-add", "РАБОТА")
    assert os.getxattr(item, "user.xdg.tags") == r"One\,Two,three\\four,Работа".encode()
    call("tag-add", "ё"*32)
    assert "ё"*32 in call()["values"]["tags"]
    call("tag-remove", "ё"*32)
    for bad in [" bad", "bad ", "a,b", "", "ё"*33, "\n", b"\xff"]:
        call("tag-add", bad, status=2 if isinstance(bad, bytes) else 3)
    call("tag-remove", "работа")
    assert os.getxattr(item, "user.xdg.tags") == rb"One\,Two,three\\four"
    assert os.getxattr(item, b"user.\xff") == b"private"
    for i in range(204):
        os.setxattr(item, f"user.zz-{i:03}", b"private")
    listing = call("names")
    assert len(listing["names"]) == 200 and listing["remaining"] == len(os.listxattr(item))-200
    print("PASS Unicode tags, escaped legacy names, bounded enumeration, unrelated raw xattr")
    for action, value, key in [
            ("rating", "4", "user.hics.rating"), ("xdg-rating", "7", "user.xdg.rating"),
            ("comment", "ю"*2048, "user.hics.comment"), ("xdg-comment", "abc", "user.xdg.comment"),
            ("color", "blue", "user.hics.color"), ("fields", '{"work.id":"23"}', "user.hics.fields")]:
        call(action, value)
        assert os.getxattr(item, key) == value.encode() and indexed()[key] == value, key
    for n in range(6):
        assert call("rating", str(n))["values"]["rating"] == n
        assert os.getxattr(item, "user.hics.rating") == str(n).encode()
    call("rating", "4")
    before = indexed()
    for action, value in [("fields", '{"k":"' + "x"*9216 + '"}'), ("fields", '{"X":"a"}'),
                          ("fields", '{"ok":1}'), ("comment", "x"*4097), ("xdg-comment", "a\nb"),
                          ("rating", "6"), ("xdg-rating", "-1"), ("color", "bogus")]:
        call(action, value, status=3)
    assert "64 KiB" in call("comment", "x"*65537, status=3)["reason"]
    assert before == indexed()
    assert database.stat().st_mode & 0o077 == 0
    previous = database.stat().st_mtime_ns
    call()
    assert database.stat().st_mtime_ns == previous, "unchanged reads should not rewrite SQLite"
    database.unlink()
    assert call()["values"]["fields"] == {"work.id": "23"} and indexed() == before
    rng = random.Random(971)
    for _ in range(32):
        raw = bytes(rng.randrange(128) for _ in range(rng.randrange(1, 200)))
        os.setxattr(item, "user.xdg.rating", raw)
        assert 0 <= call()["values"]["xdg-rating"] <= 10
        assert os.getxattr(item, "user.xdg.rating") == raw
    os.setxattr(item, "user.xdg.rating", b"998")
    assert call(warning=True)["values"]["xdg-rating"] == 10
    assert os.getxattr(item, "user.xdg.rating") == b"998"
    os.setxattr(item, "user.xdg.rating", b"5")
    os.setxattr(item, "user.hics.comment", b"changed externally")
    assert call()["values"]["comment"] == "changed externally"
    assert indexed()["user.hics.comment"] == "changed externally"
    os.removexattr(item, "user.hics.comment")
    report = call()
    assert report["detached"] == ["comment"] and not report["portable"]
    assert report["values"]["comment"] == "changed externally"
    assert "user.hics.comment" not in os.listxattr(item)
    print("PASS SQLite rebuild, two ratings, clamping, schema, external replacement and detached state")
    link = root / "link"
    link.symlink_to(item)
    call("comment", "do not follow", path=link, status=3)
    os.mkfifo(root / "pipe")
    call(path=root / "pipe", status=3)
    assert "user.hics.comment" not in os.listxattr(item)
    database.unlink()
    database.symlink_to(item)
    call("rating", "1", status=3)
    assert item.read_bytes() == b"untouched" and os.getxattr(item, "user.hics.rating") == b"4"
    print("PASS symlink, FIFO and substituted DB refused without touching target")
    rows = root / "rows"
    rows.mkdir()
    for i in range(100):
        (rows / f"row-{i:03}").write_bytes(b"x" * i)
    shim = root / "denied.so"
    subprocess.run(["cc", "-Wall", "-Wextra", "-Werror", "-fPIC", "-shared",
                    "tests/listing-denied.c", "-o", shim, "-ldl"], check=True)
    result = subprocess.run([cli, "list", rows, "--details", "--json"],
                            env=dict(env, LD_PRELOAD=str(shim), HICS_FM_DISABLE_IO_URING="1"), capture_output=True, timeout=10)
    assert result.returncode == 0, (result.returncode, result.stderr)
    report = json.loads(result.stdout)
    assert len(report) == 100
    for i, row in enumerate(report):
        assert row["name"] == f"row-{i:03}" and row["metadata_available"] == (i != 42), row
        assert row["size"] == (None if i == 42 else i), row
    print("PASS injected statx EACCES retained all 100 names and 99 exact sizes")
