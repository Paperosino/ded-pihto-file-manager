"""Black-box, byte-path CLI edits checked against native attributes, SQLite and the journal."""
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
import tempfile

from fixture_checks import expect_equal, fixture_check

cli = Path(sys.argv[1]).resolve(strict=True)
with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    item = root / os.fsdecode(b"subject-\xff")
    item.write_bytes(b"untouched")
    os.setxattr(item, b"user.\xfe", b"private")
    journal = root / "state/hics-fm/undo.jsonl"
    database = root / "cache/hics-fm/meta.sqlite"
    env = dict(os.environ, HOME=tmp, XDG_STATE_HOME=str(root / "state"), XDG_CACHE_HOME=str(root / "cache"))

    def native():
        return {key: os.getxattr(item, key) for key in os.listxattr(item)}

    def cache():
        if not database.exists():
            return {}
        db = sqlite3.connect(database)
        try:
            return dict(db.execute("SELECT field,value FROM own_attr WHERE ino=?", (item.stat().st_ino,)))
        finally:
            db.close()

    def check(action, value, attr=None, expected=None):
        attrs = native()
        cached = cache()
        history = journal.read_bytes() if journal.exists() else b""
        raw = value if isinstance(value, str) else json.dumps(value, ensure_ascii=False)
        result = subprocess.run([cli, "--meta", item, action, raw, "--json"], env=env,
                                capture_output=True, timeout=10)
        expect_equal(item.read_bytes(), b"untouched", case=action)
        if not attr:
            fixture_check(result.returncode != 0, invariant=f"{action} accepted invalid input")
            expect_equal(journal.read_bytes(), history, case=action)
            expect_equal(cache(), cached, case=action)
        else:
            expect_equal(result.returncode, 0, case=action)
            report = json.loads(result.stdout)
            events = [json.loads(row) for row in journal.read_bytes()[len(history):].splitlines()]
            expect_equal([e["k"] for e in events], ["op.begin", "step.done", "op.commit"], case=action)
            expect_equal({e["op"] for e in events}, {report["op_id"]}, case=action)
            attrs[attr] = expected.encode()
            expect_equal(cache()[attr], expected, case=action)
        expect_equal(native(), attrs, case=action)
        if attr:
            print("PASS metadata", action)

    tags = "user.xdg.tags"
    fields = "user.hics.fields"
    check("tags-set", ["one", "Два"], tags, "one,Два")
    check("tags-add", ["Three", r"a\b"], tags, r"one,Два,Three,a\b")
    check("tags-add", ["ok", "bad,tag"])
    check("tags-set", ["é", "e\u0301"])
    check("tag-move", ["One", "Three"])
    check("tag-move", ["ДВА", "new"], tags, r"one,new,Three,a\b")
    check("tags-remove", ["ONE", "three"], tags, r"new,a\b")
    check("field-create", ["work.id", "1"], fields, '{"work.id":"1"}')
    check("field-create", ["work.id", "2"])
    check("field-update", ["missing", "2"])
    check("field-update", ["work.id", "2"], fields, '{"work.id":"2"}')
    check("fields-merge", {"new": "3", "work.id": "conflict"})
    check("fields-merge", {"a": "3", "b": "4"}, fields, '{"a":"3","b":"4","work.id":"2"}')
    check("field-rename", ["b", "a"])
    check("field-rename", ["b", "year"], fields, '{"a":"3","work.id":"2","year":"4"}')
    check("field-remove", "a", fields, '{"work.id":"2","year":"4"}')
    check("field-remove", "a")
    check("fields", r'{"a":"1","\u0061":"2"}')
    check("fields", {"a": "x"*9216})
    check("field-create", ["x", "a"*8180])
    check("rating-adjust", "+5", "user.hics.rating", "5")
    check("rating-adjust", "+1")
    os.setxattr(item, "user.xdg.rating", b"10")
    check("xdg-rating-adjust", "-3", "user.xdg.rating", "7")
    check("xdg-rating-adjust", "-8")
    os.setxattr(item, "user.hics.comment", b"old")
    check("comment-append", " + текст", "user.hics.comment", "old + текст")
    check("xdg-comment-append", "public", "user.xdg.comment", "public")
    check("xdg-comment-append", "x"*4096)
    os.setxattr(item, tags, b"One,one")
    check("tags-add", ["another"])
    os.removexattr(item, fields)
    check("field-update", ["year", "9"])
    os.setxattr(item, fields, b'{"a":"1","a":"2"}')
    check("field-create", ["new", "value"])
    fixture_check("текст".encode() not in journal.read_bytes(), invariant="comment leaked into journal")
    print("PASS metadata rejected edits preserve file, xattrs, cache and journal")
