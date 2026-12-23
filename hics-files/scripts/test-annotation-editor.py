"""Pointer/keyboard edit in real Qt, with independent disk and journal checks."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

from fixture_checks import expect_equal, fixture_check

binary = Path(sys.argv[1]).resolve(strict=True)
out = Path(sys.argv[2]).resolve()
out.mkdir(parents=True, exist_ok=False)
tags = "user.xdg.tags"
fields = "user.hics.fields"
comment = "user.hics.comment"
xdg = "user.xdg.comment"
initial = '{"a":"old","b":"keep"}'
cases = [
    ("tag-add", 0, 0, "red", "", tags, "one,two", "one,two,red"),
    ("tag-remove", 0, 1, "one", "", tags, "one,two", "two"),
    ("tag-move", 0, 2, "one", "new", tags, "one,two", "new,two"),
    ("field-create", 1, 0, "year", "2026", fields, initial, '{"a":"old","b":"keep","year":"2026"}'),
    ("field-update", 1, 1, "a", "new", fields, initial, '{"a":"new","b":"keep"}'),
    ("field-rename", 1, 2, "a", "c", fields, initial, '{"b":"keep","c":"old"}'),
    ("field-remove", 1, 3, "a", "", fields, initial, '{"b":"keep"}'),
    ("rating", 2, 0, "4", "", "user.hics.rating", "1", "4"),
    ("xdg-rating", 2, 1, "10", "", "user.xdg.rating", "7", "10"),
    ("comment", 3, 0, "Текст", "", comment, "old", "Текст"),
    ("comment-append", 3, 1, " + new", "", comment, "old", "old + new"),
    ("xdg-comment", 3, 2, "new", "", xdg, "old", "new"),
    ("xdg-comment-append", 3, 3, "!", "", xdg, "old", "old!"),
]


def run(case, scenario, error=0):
    action, group, choice, first, second, attr, old, expected = case
    frame = out/(scenario+".png")
    with tempfile.TemporaryDirectory(prefix="hics-fm-smoke-") as tmp:
        base = Path(tmp)
        home = base/"home"
        home.mkdir()
        (home/"folder").mkdir()
        decoy = home/"file10.txt"
        decoy.write_bytes(b"first file")
        item = home/"file2.txt"
        item.write_bytes(b"second file")
        os.setxattr(item, attr, old.encode())
        os.setxattr(item, "user.other", b"private")
        env = dict(PATH="/usr/bin:/bin", TMPDIR=os.environ["TMPDIR"], HOME=str(home), LANG="ru_RU.UTF-8",
                   XDG_CACHE_HOME=str(base/"cache"), XDG_CONFIG_HOME=str(base/"config"),
                   XDG_STATE_HOME=str(base/"state"), XDG_DATA_HOME=str(base/"data"),
                   QT_QPA_PLATFORM="offscreen", QT_QUICK_BACKEND="software",
                   DBUS_SESSION_BUS_ADDRESS="unix:path="+str(base/"absent"),
                   HICS_FM_SMOKE_PROPERTIES="1", HICS_FM_SMOKE_OUTPUT=str(frame), HICS_FM_EXPECTED_ROWS="3",
                   HICS_FM_TEST_ANNOTATION=action, HICS_FM_TEST_GROUP=str(group), HICS_FM_TEST_CHOICE=str(choice),
                   HICS_FM_TEST_FIRST=first, HICS_FM_TEST_SECOND=second, HICS_FM_TEST_EXPECT_ERROR=str(error))
        if scenario == "cancel":
            env["HICS_FM_TEST_DISMISS"] = "1"
            expected = old
        if scenario in ("narrow", "duplicate"):
            env["HICS_FM_SMOKE_NARROW"] = "1"
        if scenario == "pseudo":
            env["HICS_FM_PSEUDOLOCALE"] = str(Path("i18n/hics-files_qps-ploc.qm").resolve(strict=True))
        if error == 4:
            env["HICS_FM_TEST_CONFLICT"] = "1"
        log = out/(scenario+".log")
        with log.open("wb") as stream, subprocess.Popen([binary, "--smoke-test"], env=env,
                                                        stdout=stream, stderr=subprocess.STDOUT) as child:
            try:
                if error == 4:
                    deadline = time.monotonic()+15
                    while child.poll() is None and not Path(str(frame)+".ready").exists():
                        if time.monotonic() > deadline:
                            raise TimeoutError("no pre-publication marker")
                        time.sleep(.025)
                    if scenario == "swap":
                        item.rename(base/"saved")
                        item.write_bytes(b"second file")
                        os.setxattr(item, "user.other", b"private")
                    expected = "external"
                    os.setxattr(item, attr, expected.encode())
                    Path(str(frame)+".changed").touch()
                status = child.wait(timeout=25)
            finally:
                if child.poll() is None:
                    child.kill()
        text = log.read_text(errors="replace")
        if status or f"PASS annotation UI {action}" not in text or "hics-fm-qml:" in text:
            raise RuntimeError(f"{scenario} rc={status} {text[-1600:]}")
        fixture_check(frame.is_file() and Path(str(frame)+".result.png").is_file(), invariant="missing captures")
        expect_equal(item.read_bytes(), b"second file", case=scenario)
        expect_equal(os.getxattr(item, attr), expected.encode(), case=scenario)
        expect_equal(os.getxattr(item, "user.other"), b"private", case=scenario)
        expect_equal(decoy.read_bytes(), b"first file", case=scenario)
        fixture_check(attr not in os.listxattr(decoy), invariant="modified previous selection")
        if scenario == "swap":
            expect_equal(os.getxattr(base/"saved", attr), old.encode(), case=scenario)
        journal = base/"state/hics-fm/undo.jsonl"
        events = [json.loads(row) for row in journal.read_bytes().splitlines()] if journal.exists() else []
        expect_equal([e["k"] for e in events], [] if error or scenario == "cancel" else ["op.begin", "step.done", "op.commit"], case=scenario)
        if events:
            expect_equal(len({e["op"] for e in events}), 1, case=scenario)
            expect_equal(events[0]["source"], item.as_uri(), case=scenario)
        print("PASS annotation editor", scenario, flush=True)


for test in cases:
    run(test, test[0])
run(cases[3], "narrow")
run(cases[12], "pseudo")
run(cases[10], "conflict", 4)
run(cases[10], "swap", 4)
run(("field-create", 1, 0, "a", "duplicate", fields, initial, initial), "duplicate", 3)
run(cases[3], "cancel")
