#!/usr/bin/env python3
"""Real CLI, isolated state, no compositor or session bus."""
from fixture_checks import fixture_check
import datetime
import fcntl
import shutil
import time
import tomllib
import json
from fixture_checks import expect_equal
import os
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import zipfile

cli = Path(sys.argv[1]).resolve(strict=True)


def call(*args, expected=0, zone="UTC"):
    run = subprocess.run([cli, *args, "--json"], env=dict(env, TZ=zone),
                         stdin=subprocess.DEVNULL, capture_output=True, timeout=30)
    assert run.returncode == expected, (args, expected, run.returncode, run.stdout[-800:], run.stderr)
    return [json.loads(line) for line in run.stdout.splitlines()]


with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    env = {"HOME": tmp, "TMPDIR": tmp, "PATH": os.defpath, "LANG": "C.UTF-8"}
    for sub in ("STATE", "CONFIG", "DATA", "CACHE"):
        env["XDG_" + sub + "_HOME"] = str(root / sub)
    src, dst = root / "src", root / "dst"
    src.mkdir()
    dst.mkdir()
    first, second = src / "needle file", src / "second"
    first.write_bytes(b"one")
    second.write_bytes(b"two")
    journal = root / "STATE/hics-fm/undo.jsonl"
    call("--op", "copy", first, second, dst, "--dry-run")
    duplicate = call("--op", "copy", first, first, dst, "--dry-run", expected=1)
    expect_equal(duplicate[1]["target"], (dst / first.name).as_uri(), case="duplicate[1]['target']")
    call("--op", "move", src, src / "loop", "--dry-run", expected=3)
    call("--op", "move", first, dst / "missing/sub", "--dry-run", expected=3)
    fixture_check(not list(dst.iterdir()) and not journal.exists())
    call("--op", "rename", first, "../escape", expected=2)
    call("--op", "delete", second, expected=2)
    call("--op", "copy", first, "relative", expected=2)
    blocker = dst / second.name
    blocker.symlink_to(first)
    batch = call("--op", "copy", first, second, dst, expected=1)
    assert batch[-1]["successful"] == batch[-1]["incomplete"] == 1, batch
    expect_equal([r["index"] for r in batch if r["event"] == "progress"], [1, 2], case="[r['index'] for r in batch if r['event'] == 'progress']")
    fixture_check(blocker.is_symlink() and first.read_bytes() == b"one")
    copy = dst / first.name
    fixture_check(copy.read_bytes() == first.read_bytes() and first.stat().st_ino != copy.stat().st_ino)
    call("--op", "copy", first, copy, expected=3)
    renamed = dst / os.fsdecode(b"raw-\xff")
    rename = call("--op", "rename", copy, renamed.name)
    fixture_check(renamed.read_bytes() == b"one" and not copy.exists())
    move = call("--op", "move", renamed, src)
    moved = src / renamed.name
    fixture_check(moved.read_bytes() == b"one" and not renamed.exists())
    trash = call("--op", "delete", moved, "--trash")
    fixture_check(not moved.exists() and (root / "DATA/Trash/files" / moved.name).read_bytes() == b"one")
    history = [json.loads(row) for row in journal.read_text().splitlines()]
    before = journal.read_bytes()
    exported, = call("--journal")
    by_id = {row["op_id"]: row for row in exported["operations"]}
    expect_equal(journal.read_bytes(), before, case="read-only export")
    expect_equal(set(by_id), {r["op"] for r in history}, case="journal operation coverage")
    for rows in (batch, rename, move, trash):
        op, = [r["op"] for r in rows if r["event"] == "committed"]
        phases = [row["k"] for row in history if row["op"] == op]
        expect_equal(by_id[op]["events"], len(phases), case="event count")
        expect_equal(by_id[op]["state"], "committed", case="completed operation")
        assert len(op) == 26 and phases[0] == "op.begin" and phases[-1] == "op.commit", phases
    partial_dir = root / "partial"
    partial_dir.mkdir()
    inputs = [partial_dir / f"item-{i}" for i in range(10)]
    for i, source in enumerate(inputs):
        if i != 4:
            source.write_bytes(bytes([i]))
    mixed = call("--op", "copy", *inputs, dst, expected=1)
    failure, = [r for r in mixed if r["event"] == "refused"]
    expect_equal((failure["index"], failure["source"], failure["code"]),
                 (5, inputs[4].as_uri(), "vfs.not_found"), case="missing source identity")
    expect_equal((mixed[-1]["successful"], mixed[-1]["incomplete"]), (9, 1), case="partial counts")
    for row in (r for r in mixed if r["event"] == "committed"):
        i = row["index"] - 1
        expect_equal(row["source"], inputs[i].as_uri(), case="receipt source")
        expect_equal((dst / inputs[i].name).read_bytes(), bytes([i]), case="destination bytes")
    fixture_check(not (dst / inputs[4].name).exists())
    print("PASS journal export matches independent disk records")
    print("PASS dry-run, all four exit codes, partial batch, symlink, raw bytes and shared journal")
    for args, code in [((), 0), (("--walk",), 1)]:
        result, = call("--search", "needle", "--path", src, *args, expected=code)
        assert [r["uri"] for r in result["rows"]] == [first.as_uri()], result
        assert result["partial"] == bool(code), result
    print("PASS headless indexed and walk search")
    sample = root / "times.zip"
    with zipfile.ZipFile(sample, "w") as archive:
        stamp = (2024, 1, 10, 4, 6, 8)
        entry = zipfile.ZipInfo("utc", stamp)
        entry.extra = struct.pack("<HHBi", 0x5455, 5, 1, -60)
        archive.writestr(entry, b"a")
        archive.writestr(zipfile.ZipInfo("local", stamp), b"b")
        archive.writestr("implicit/child", b"c")
    for zone, hours in [("UTC", 0), ("Asia/Tokyo", 9)]:
        base = "archive://" + str(sample) + "!/"
        rows, = call("list", base, zone=zone)
        times = {row["name"]: row for row in rows}
        expected = int(datetime.datetime(*stamp, tzinfo=datetime.timezone.utc).timestamp()) - hours*3600
        fixture_check(times["implicit"]["mtime_display"] == "—" and times["implicit"]["mtime"] is None)
        assert times["utc"]["mtime"] == -60 and times["local"]["mtime"] == expected, rows
        expect_equal(times["utc"]["mtime_display"], "1969-12-31T23:59:00+00:00",
                     case="negative Unix timestamp has a stable UTC label")
        output = root / str(hours)
        call("--op", "extract", sample, output, zone=zone)
        expect_equal((output / "local").stat().st_mtime, expected, case="(output / 'local').stat().st_mtime")
        expect_equal((output / "utc").stat().st_mtime, -60, case="(output / 'utc').stat().st_mtime")
    transitions = root / "transitions.zip"
    with zipfile.ZipFile(transitions, "w") as archive:
        for name, local in [("before", (2024, 3, 10, 1, 30, 0)),
                            ("gap", (2024, 3, 10, 2, 30, 0)),
                            ("after", (2024, 3, 10, 3, 30, 0)),
                            ("fold", (2024, 11, 3, 1, 30, 0))]:
            archive.writestr(zipfile.ZipInfo(name, local), b"a")
        precise = zipfile.ZipInfo("explicit", (2024, 11, 3, 1, 30, 0))
        precise.extra = struct.pack("<HHBi", 0x5455, 5, 1, -1)
        archive.writestr(precise, b"b")
    entries, = call("list", "archive://" + str(transitions) + "!/", zone="America/New_York")
    expect_equal({r["name"]: r["mtime"] for r in entries},
                 {"before": 1710052200, "gap": None, "after": 1710055800,
                  "fold": None, "explicit": -1}, case="DOS fold, gap and UTC extra precedence")
    for item in entries:
        if item["name"] in ("gap", "fold"):
            expect_equal(item["mtime_display"], "—", case="non-unique wall time")
    samples = call("--bench", "archive", sample, "--iterations", "3")
    fixture_check([r["iteration"] for r in samples] == [1, 2, 3] and all(r["entries"] == 3 for r in samples))
    print("PASS ZIP mtime, unknown timestamps, two zones, extraction and benchmark")
    index = root / "CACHE/hics-fm/index"
    config = root / "CONFIG/hics-fm"
    before = index.stat().st_mtime_ns
    added, = call("--saved", "add", "find1", "Документы", "needle", src)
    stored = config / "searches.toml"
    original = stored.read_bytes()
    expect_equal(tomllib.loads(original.decode())["search"], [added], case="tomllib.loads(original.decode())['search']")
    expect_equal(stored.stat().st_mode & 0o077, 0, case='stored.stat().st_mode & 63')
    call("--saved", "add", "find1", "Duplicate", "other", dst, expected=3)
    expect_equal(original, stored.read_bytes(), case='original')
    portable = root / "needle.hicsquery"
    portable.write_bytes(subprocess.check_output([cli, "--saved", "export", "find1"], env=env))
    call("--saved", "remove", "find1")
    expect_equal(call("--saved", "list"), [[]], case="call('--saved', 'list')")
    expect_equal(call("--saved", "import", portable), [added], case="call('--saved', 'import', portable)")
    fixture_check(call("--saved", "list") == [[added]] and index.stat().st_mtime_ns == before)
    for op, arg in [("file", portable), ("open", "find1")]:
        result, = call("--saved", op, arg)
        hit, = result["rows"]
        expect_equal(hit["uri"], first.as_uri(), case="hit['uri']")
    call("--op", "copy", hit["uri"], root / "from-query")
    expect_equal((root / "from-query").read_bytes(), b"one", case="(root / 'from-query').read_bytes()")
    portable.write_bytes(b"[[search]]\npassword = 'do-not-echo'")
    fixture_check("do-not-echo", 'not in', str(call("--saved", "import", portable, expected=3)))
    expect_equal(call("--saved", "list"), [[added]], case="call('--saved', 'list')")
    print("PASS saved search round-trip, explicit open, real URI copy and malformed import")

    (src / "broken.pdf").write_bytes(b"%PDF-1.7\nfindable\n%%EOF")
    with zipfile.ZipFile(src / "real.odt", "w") as archive:
        archive.writestr("content.xml", "<text:p>findable</text:p>")
    text, = call("--search", "content:findable", "--path", src)
    assert [row["name"] for row in text["rows"]] == ["real.odt"], text
    print("PASS document helper with corrupt PDF beside valid ODT")
    fd = os.open(index, os.O_DIRECTORY)
    try:
        fcntl.flock(fd, fcntl.LOCK_EX)
        shutil.rmtree(index / "catalog-v3")
        start = time.monotonic()
        result, = call("--saved", "open", "find1", expected=1)
        elapsed = time.monotonic() - start
        fixture_check(result["indexUnavailable"] and result["partial"] and not result["indexed"])
        assert result["rows"][0]["uri"] == first.as_uri() and elapsed < .2, (result, elapsed)
    finally:
        os.close(fd)
    restored, = call("--saved", "open", "find1")
    fixture_check(restored["indexed"] and not restored["partial"])
    private = src / "private"
    private.mkdir()
    (private / ".hics-noindex").touch()
    (private / "needle").touch()
    result, = call("--saved", "open", "find1")
    assert [r["uri"] for r in result["rows"]] == [first.as_uri()], result
    fixture_check((index / "catalog-v3").exists() and (index / "text-v3").exists())
    (config / "config.toml").write_text("version = 1\n[search.index]\nenabled = false\n")
    result, = call("--saved", "open", "find1", expected=1)
    assert result["partial"] and not list(index.iterdir()), result
    print("PASS locked rebuild, automatic recovery, directory opt-out and global purge")
