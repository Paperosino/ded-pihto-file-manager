#!/usr/bin/env python3
"""Exercise the CLI against private real files and an isolated SQLite cache."""
from fixture_checks import fixture_check
import fcntl
import json
from fixture_checks import expect_equal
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
    journal = root / "state/hics-fm/undo.jsonl"
    env = dict(os.environ, HOME=tmp, XDG_STATE_HOME=str(root / "state"), XDG_CACHE_HOME=str(root / "cache"))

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

    expect_equal(call()["values"], {}, case="call()['values']")
    os.setxattr(item, b"user.\xff", b"private")
    os.setxattr(item, "user.xdg.tags", rb"One\,Two,three\\four")
    fixture_check(not journal.exists(), invariant="read-only metadata request created history")
    first = call("tag-add", "Работа")
    expect_equal(first["values"]["tags"], ["One,Two", "three\\four", "Работа"], case="first['values']['tags']")
    fixture_check(journal.is_file(), invariant="CLI mutation has no journal")
    records = [json.loads(row) for row in journal.read_bytes().splitlines()]
    assert [r["k"] for r in records] == ["op.begin", "step.done", "op.commit"], records
    expect_equal({r["op"] for r in records}, {first["op_id"]}, case="{r['op'] for r in records}")
    begin, step, commit = records
    fixture_check(begin["kind"] == "user_metadata" and begin["source"] == begin["target"] == item.as_uri())
    fixture_check(begin["observed"] == step["observed"] and step["observed"]["inode"] == item.stat().st_ino)
    fixture_check(step["created"] is None and commit["items"] == 1)
    fixture_check("Работа".encode(), 'not in', journal.read_bytes())
    for case, forged in {
            "missing-step": [begin, commit],
            "wrong-inode": [begin, dict(step, observed=dict(step["observed"], inode=0)), commit],
            "foreign-target": [begin, dict(step, created=item.as_uri()), commit],
            "double-count": [begin, step, dict(commit, items=2)],
            "temporary": [begin, dict(step, tmp=item.as_uri()), commit],
            "unsafe": [begin, dict(step, unsafe_direct=True), commit]}.items():
        copy = journal.with_name(case + ".jsonl")
        copy.touch(mode=0o600)
        copy.write_text("".join(json.dumps(row) + "\n" for row in forged))
        rejected = subprocess.run([cli, "journal", copy, "--json"], env=env, capture_output=True, timeout=10)
        assert rejected.returncode != 0, (case, rejected.stdout)
    snapshot = journal.read_bytes()
    with journal.open("rb") as held:
        fcntl.flock(held, fcntl.LOCK_EX | fcntl.LOCK_NB)
        call("tag-add", "denied", status=3)
    fixture_check(journal.read_bytes() == snapshot and b"denied" not in os.getxattr(item, "user.xdg.tags"))
    fixture_check(call()["values"] == first["values"] and journal.read_bytes() == snapshot)
    print("PASS journal admission, raw identity, no value leakage and no mutation under contention")
    call("tag-add", "РАБОТА")
    expect_equal(os.getxattr(item, "user.xdg.tags"), r"One\,Two,three\\four,Работа".encode(), case="os.getxattr(item, 'user.xdg.tags')")
    call("tag-add", "ё"*32)
    fixture_check("ё"*32, 'in', call()["values"]["tags"])
    call("tag-remove", "ё"*32)
    for bad in [" bad", "bad ", "a,b", "", "ё"*33, "\n", b"\xff"]:
        call("tag-add", bad, status=2 if isinstance(bad, bytes) else 3)
    call("tag-remove", "работа")
    expect_equal(os.getxattr(item, "user.xdg.tags"), rb"One\,Two,three\\four", case="os.getxattr(item, 'user.xdg.tags')")
    expect_equal(os.getxattr(item, b"user.\xff"), b"private", case="os.getxattr(item, b'user.\\xff')")
    for i in range(204):
        os.setxattr(item, f"user.zz-{i:03}", b"private")
    listing = call("names")
    fixture_check(len(listing["names"]) == 200 and listing["remaining"] == len(os.listxattr(item))-200)
    print("PASS Unicode tags, escaped legacy names, bounded enumeration, unrelated raw xattr")
    for action, value, key in [
            ("rating", "4", "user.hics.rating"), ("xdg-rating", "7", "user.xdg.rating"),
            ("comment", "ю"*2048, "user.hics.comment"), ("xdg-comment", "abc", "user.xdg.comment"),
            ("color", "blue", "user.hics.color"), ("fields", '{"work.id":"23"}', "user.hics.fields")]:
        call(action, value)
        assert os.getxattr(item, key) == value.encode() and indexed()[key] == value, key
    for n in range(6):
        expect_equal(call("rating", str(n))["values"]["rating"], n, case="call('rating', str(n))['values']['rating']")
        expect_equal(os.getxattr(item, "user.hics.rating"), str(n).encode(), case="os.getxattr(item, 'user.hics.rating')")
    call("rating", "4")
    before = indexed()
    for action, value in [("fields", '{"k":"' + "x"*9216 + '"}'), ("fields", '{"X":"a"}'),
                          ("fields", '{"ok":1}'), ("comment", "x"*4097), ("xdg-comment", "a\nb"),
                          ("rating", "6"), ("xdg-rating", "-1"), ("color", "bogus")]:
        call(action, value, status=3)
    fixture_check("64 KiB", 'in', call("comment", "x"*65537, status=3)["reason"])
    expect_equal(before, indexed(), case='before')
    expect_equal(database.stat().st_mode & 0o077, 0, case='database.stat().st_mode & 63')
    previous = database.stat().st_mtime_ns
    call()
    fixture_check(database.stat().st_mtime_ns == previous, invariant="unchanged reads should not rewrite SQLite")
    database.unlink()
    fixture_check(call()["values"]["fields"] == {"work.id": "23"} and indexed() == before)
    rng = random.Random(971)
    for _ in range(32):
        raw = bytes(rng.randrange(128) for _ in range(rng.randrange(1, 200)))
        os.setxattr(item, "user.xdg.rating", raw)
        fixture_check(0 <= call()["values"]["xdg-rating"] <= 10)
        expect_equal(os.getxattr(item, "user.xdg.rating"), raw, case="os.getxattr(item, 'user.xdg.rating')")
    os.setxattr(item, "user.xdg.rating", b"998")
    expect_equal(call(warning=True)["values"]["xdg-rating"], 10, case="call(warning=True)['values']['xdg-rating']")
    expect_equal(os.getxattr(item, "user.xdg.rating"), b"998", case="os.getxattr(item, 'user.xdg.rating')")
    os.setxattr(item, "user.xdg.rating", b"5")
    os.setxattr(item, "user.hics.comment", b"changed externally")
    expect_equal(call()["values"]["comment"], "changed externally", case="call()['values']['comment']")
    expect_equal(indexed()["user.hics.comment"], "changed externally", case="indexed()['user.hics.comment']")
    os.removexattr(item, "user.hics.comment")
    report = call()
    fixture_check(report["detached"] == ["comment"] and not report["portable"])
    expect_equal(report["values"]["comment"], "changed externally", case="report['values']['comment']")
    fixture_check("user.hics.comment", 'not in', os.listxattr(item))
    print("PASS SQLite rebuild, two ratings, clamping, schema, external replacement and detached state")
    # Exercise the actual CLI with descriptor-level failure injection. Only the child
    # sees the error. A later uninstrumented process must read the same local value.
    def injected(path, error, *args, status=0):
        log = root / "syscalls"
        proc = subprocess.run(["strace", "-qq", "-e", "trace=fsetxattr,fgetxattr,flistxattr",
                               "-e", "inject=fsetxattr:error=" + error, "-o", log, cli,
                               "--meta", path, *args, "--json"], env=env, capture_output=True, timeout=15)
        assert proc.returncode == status and "INJECTED" in log.read_text(), (error, proc.returncode, proc.stderr, proc.stdout[:300])
        return json.loads(proc.stdout)

    for failure, code in (("EACCES", "permission_denied"), ("EOPNOTSUPP", "unsupported")):
        mixed = root / failure
        mixed.write_bytes(b"fixture")
        os.setxattr(mixed, "user.hics.comment", b"native")
        local = injected(mixed, failure, "tag-add", "local-one")
        assert local["portable"] is False and local["local_fields"] == ["tags"], local
        reread = call(path=mixed)
        assert reread["storage"] == "mixed" and reread["portable"] is False, reread
        assert reread["values"] == {"comment": "native", "tags": ["local-one"]}, reread
        with sqlite3.connect(database) as db:
            flags = dict(db.execute("SELECT field,portable FROM own_attr WHERE ino=?", (mixed.stat().st_ino,)))
        assert flags == {"user.hics.comment": 1, "user.xdg.tags": 0}, flags
        failed = injected(mixed, failure, "comment", "not-published", status=3)
        terminal = json.loads(journal.read_bytes().splitlines()[-1])
        assert terminal["k"] == "op.abort" and terminal["op"] == failed["op_id"], terminal
        assert terminal["reason"] == "metadata." + code, (failure, terminal)
        fixture_check(b"not-published" not in journal.read_bytes(), invariant="refusal leaked annotation")
        expect_equal(os.getxattr(mixed, "user.hics.comment"), b"native", case="os.getxattr(mixed, 'user.hics.comment')")
        fixture_check("user.xdg.tags", 'not in', os.listxattr(mixed))
        os.setxattr(mixed, "user.xdg.tags", b"external")
        expect_equal(call(path=mixed)["values"]["tags"], ["external"], case="call(path=mixed)['values']['tags']")
        os.removexattr(mixed, "user.xdg.tags")
        expect_equal(call(path=mixed)["detached"], ["tags"], case="call(path=mixed)['detached']")
        fixture_check("user.xdg.tags", 'not in', os.listxattr(mixed))
    print("PASS EACCES and ENOTSUP fallback, per-field portability and external xattr precedence")

    for failure, code in (("ENODATA", "conflict"), ("ENOSPC", "no_space"), ("EROFS", "read_only"), ("EIO", "io")):
        failed = injected(mixed, failure, "comment", "not-published", status=3)
        pair = [json.loads(row) for row in journal.read_bytes().splitlines()[-2:]]
        assert [row["k"] for row in pair] == ["op.begin", "op.abort"], (failure, pair)
        assert {row["op"] for row in pair} == {failed["op_id"]}, (failure, pair)
        assert pair[1]["reason"] == "metadata." + code, (failure, pair[1])
        assert os.getxattr(mixed, "user.hics.comment") == b"native", failure
    print("PASS six pre-publication errors retain their category and operation ID")

    legacy = root / "legacy"
    legacy.touch()
    os.setxattr(legacy, "user.xdg.tags", rb"One\,Two,three\\four,One,Two")
    report = call("tag-remove", "One,Two", path=legacy)
    assert report["values"]["tags"] == [r"three\four", "One", "Two"], report
    assert os.getxattr(legacy, "user.xdg.tags") == rb"three\\four,One,Two", report

    # Force the index transaction to fail after fsetxattr. The next process
    # must surface the unresolved intent, not replay or silently roll it back.
    review = root / "review"
    review.write_bytes(b"untouched")
    with sqlite3.connect(database) as db:
        db.execute("CREATE TRIGGER reject_update BEFORE INSERT ON own_attr "
                   "BEGIN SELECT RAISE(ABORT, 'fixture index failure'); END")
    partial = call("comment", "review-private-value", path=review, status=1)
    assert os.getxattr(review, "user.hics.comment") == b"review-private-value", partial
    fixture_check(b"review-private-value", 'not in', journal.read_bytes())
    with sqlite3.connect(database) as db:
        db.execute("DROP TRIGGER reject_update")
    def history(*options):
        return json.loads(subprocess.check_output([cli, "journal", journal, "--json", *options],
                                                  env=env, timeout=10))
    pending, = history()["pending"]
    assert pending["op"] == partial["op_id"] and pending["kind"] == "user_metadata", pending
    assert pending["target"] == review.as_uri(), pending
    call("comment", "blocked", path=review, status=3)
    fixture_check(not history("--ack-reviewed", pending["op"])["pending"])
    expect_equal(call(path=review)["values"]["comment"], "review-private-value", case="call(path=review)['values']['comment']")
    expect_equal(review.read_bytes(), b"untouched", case='review.read_bytes()')
    print("PASS failed SQLite commit after xattr publication: restart, admission block, review without replay")

    link = root / "link"
    link.symlink_to(item)
    call("comment", "do not follow", path=link, status=3)
    os.mkfifo(root / "pipe")
    call(path=root / "pipe", status=3)
    fixture_check("user.hics.comment", 'not in', os.listxattr(item))
    database.unlink()
    database.symlink_to(item)
    call("rating", "1", status=3)
    fixture_check(item.read_bytes() == b"untouched" and os.getxattr(item, "user.hics.rating") == b"4")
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
    expect_equal(len(report), 100, case='len(report)')
    for i, row in enumerate(report):
        assert row["name"] == f"row-{i:03}" and row["metadata_available"] == (i != 42), row
        assert row["size"] == (None if i == 42 else i), row
    print("PASS injected statx EACCES retained all 100 names and 99 exact sizes")
