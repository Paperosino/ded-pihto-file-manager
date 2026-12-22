"""Real CLI, direct xattr and journal oracle, isolated XDG profile."""
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
import tempfile
from urllib.parse import unquote_to_bytes

from fixture_checks import expect_equal

binary = Path(sys.argv[1]).resolve(strict=True)
key = "user.xdg.tags"
old = "Café"
new = "Срочно"
tmp = Path(os.environ["TMPDIR"]).resolve(strict=True)
if not tmp.is_relative_to("/var/tmp/dpfm") or subprocess.check_output(
        ["findmnt", "-n", "-o", "FSTYPE", "-T", tmp], text=True).strip() in ("tmpfs", "ramfs"):
    raise SystemExit("disk fixture required")

with tempfile.TemporaryDirectory(dir=tmp) as scratch:
    root = Path(scratch)
    tree = root / "tree"
    child = tree / ".hidden"
    child.mkdir(parents=True)
    env = dict(PATH=os.defpath, LANG="C.UTF-8", HOME=scratch, TMPDIR=scratch,
               XDG_CACHE_HOME=str(root / "cache"), XDG_STATE_HOME=str(root / "state"))
    journal = root / "state/hics-fm/undo.jsonl"
    db = root / "cache/hics-fm/meta.sqlite"

    def run(*args, expected=0, folder=tree):
        result = subprocess.run([binary, "--meta", folder, "tag-rename", *args, "--json"],
                                env=env, capture_output=True, timeout=60, stdin=subprocess.DEVNULL)
        expect_equal(result.returncode, expected, case=str(result.stdout[-350:]))
        return [json.loads(line) for line in result.stdout.splitlines()]

    raw = os.fsencode(child) + b"/raw-\xff"
    with open(raw, "wb") as f:
        f.write(b"payload")
    os.link(raw, child / "alias")
    outside = root / "outside"
    outside.write_bytes(b"untouched")
    os.symlink(outside, tree / "external")
    os.symlink(tree, tree / "loop")
    os.mkfifo(tree / "pipe")
    os.setxattr(outside, key, old.encode())
    os.setxattr(raw, key, "Cafe\u0301,keep\\me,Other".encode())
    os.setxattr(child, key, "First,CAFÉ,срочно,Last".encode())
    run(old, new, expected=2)
    for invalid in ("", "x,y", " space", "я"*33, old):
        run(old, invalid, "--apply", expected=3)
    records = run(old, new, "--dry-run")
    expect_equal(records[-1]["committed"], 0, case="preview commits")
    expect_equal(records[-1]["total"], 2, case="one item per inode")
    expect_equal(records[1]["excluded"], 3, case="symlinks and FIFO")
    expect_equal((db.exists(), journal.exists()), (False, False), case="read-only preview")
    expect_equal(os.getxattr(raw, key), "Cafe\u0301,keep\\me,Other".encode(), case="preview bytes")
    print("PASS read-only plan, input validation, aliases and exclusions")
    records = run(old, new, "--apply")
    receipts = [row for row in records if row["event"] == "progress"]
    expect_equal([r["committed"] for r in receipts], [1, 2], case="progress")
    expect_equal(records[-1]["event"], "done", case="terminal report")
    expect_equal(os.getxattr(raw, key), "Срочно,keep\\me,Other".encode(), case="unicode and backslash")
    expect_equal(os.getxattr(child, key), "First,Срочно,Last".encode(), case="merge")
    expect_equal(os.getxattr(outside, key), old.encode(), case="external symlink")
    expect_equal(Path(os.fsdecode(raw)).read_bytes(), b"payload", case="no data edits")
    lines = [json.loads(line) for line in journal.read_bytes().splitlines()]
    expect_equal({r["op"] for r in lines}, {r["op_id"] for r in receipts}, case="journal ids")
    expect_equal(len(lines), 6, case="two committed transactions")
    expect_equal(new in journal.read_text(), False, case="no tag in history")
    with sqlite3.connect(db.as_uri() + "?mode=ro", uri=True) as conn:
        for record in receipts:
            name = unquote_to_bytes(record["uri"].removeprefix("file://"))
            row = conn.execute("select value,portable from own_attr where ino=? and field=?",
                               (os.stat(name).st_ino, key)).fetchone()
            expect_equal(row, (os.getxattr(name, key).decode(), 1), case="index matches xattr")
    print("PASS recursive rename, normalized merge, progress, journal and SQLite")
    saved = journal.read_bytes()
    expect_equal(run(old, new, "--apply")[-1]["total"], 0, case="idempotent repeat")
    expect_equal(journal.read_bytes(), saved, case="no empty receipt")
    os.unlink(child / "alias")
    records = run(new, "СРОЧНО", "--apply")
    expect_equal(any("%FF" in r.get("uri", "").upper() for r in records), True, case="raw byte URI")
    expect_equal(os.getxattr(raw,key), "СРОЧНО,keep\\me,Other".encode(), case="case-only")
    os.setxattr(child,key,b"\xff")
    run("СРОЧНО", "next", "--apply", expected=3)
    expect_equal(os.getxattr(raw,key),"СРОЧНО,keep\\me,Other".encode(),case="malformed input preflight")
    print("PASS no-op replay, byte paths, case-only and malformed input")

    # A small pipe prevents the worker from finishing the entire batch before
    # the parent can inject a signal or a write after an observed real commit.
    import signal
    import selectors
    for scenario in ("interrupt", "conflict"):
        scope = root / scenario
        scope.mkdir()
        entries = [scope / f"item-{number:03d}" for number in range(96)]
        for path in entries:
            path.write_bytes(b"fixture")
            os.setxattr(path, key, b"before")
        with subprocess.Popen([binary, "--meta", scope, "tag-rename", "before", "after",
                               "--apply", "--json"], env=env, stdout=subprocess.PIPE,
                              pipesize=4096, bufsize=0) as proc:
            try:
                received = []
                with selectors.DefaultSelector() as selector:
                    selector.register(proc.stdout, selectors.EVENT_READ)
                    for _ in range(3):
                        if not selector.select(15):
                            raise TimeoutError("missing first progress")
                        received.append(json.loads(proc.stdout.readline()))
                expect_equal(received[-1]["event"], "progress", case="first durable progress")
                if scenario == "interrupt":
                    proc.send_signal(signal.SIGINT)
                else:
                    os.setxattr(entries[-1], key, b"other-writer")
                rest, _ = proc.communicate(timeout=30)
                received.extend(json.loads(line) for line in rest.splitlines())
            finally:
                if proc.poll() is None:
                    proc.kill()
        count = received[-1]["committed"]
        expect_equal(0 < count < len(entries), True, case="partial execution")
        expect_equal(count, sum(row["event"] == "progress" for row in received), case="receipt count")
        expect_equal(proc.returncode, 130 if scenario == "interrupt" else 1, case="partial exit")
        expect_equal(received[-1]["event"], "cancelled" if scenario == "interrupt" else "partial",
                     case="partial terminal state")
        expected_values = [b"after"] * count + [b"before"] * (len(entries) - count)
        if scenario == "conflict":
            expected_values[-1] = b"other-writer"
        expect_equal([os.getxattr(p, key) for p in entries], expected_values, case="exact completed prefix")
        retry = run("before", "after", "--apply", folder=scope)
        expect_equal(retry[-1]["committed"], expected_values.count(b"before"), case="resume pending matches")
    print("PASS SIGINT and concurrent edit preserve committed prefix and retry")
