#!/usr/bin/env python3
"""Positive and adversarial examples for repository review checks."""
import datetime as dt
import unittest

from review_policy import (quarantine, PREFIX, ROOT, SECTIONS, SPEC, commit, diff_stats,
                           requirement_changes, review, sections)

MONDAY = dt.date(2026, 12, 14)
BODY = "\n".join(f"## {key}\nverified" for key in SECTIONS)
APP = PREFIX + "crates/hics-fm-qt/src/lib.rs"
FIX = "fix(qt): preserve progress"
PROFILES = "\nflame-before: https://example.org/a\nflame-after: https://example.org/b"
NUMBERS = "\nrunner: ref-1\nmedian: 12 -> 9 ms\np95: 25 -> 20 ms"


def validate(**edit):
    args = dict(branch="test/sample", messages=["test(qt): check labels"], paths={APP},
                lines=400, body=BODY, first_day=MONDAY, today=MONDAY)
    review(**(args | edit))


class Policy(unittest.TestCase):
    def reject(self, rule, **fields):
        with self.assertRaisesRegex(ValueError, rule):
            validate(**fields)

    def test_quarantine_deadlines(self):
        row = dict(owner="qa", ticket=125, priority="P0", created=MONDAY,
                   expires=MONDAY + dt.timedelta(days=3))
        quarantine({"sample.rs"}, {"sample.rs": row}, MONDAY)
        for records in ({}, {"sample.rs":row | {"owner":""}},
                        {"sample.rs":row | {"expires":MONDAY + dt.timedelta(days=4)}},
                        {"sample.rs":row | {"expires":None}}):
            with self.assertRaisesRegex(ValueError, "TEST-142"):
                quarantine({"sample.rs"}, records, MONDAY)
        with self.assertRaisesRegex(ValueError, "TEST-142"):
            quarantine({"sample.rs"}, {"sample.rs":row}, MONDAY+dt.timedelta(days=4))

    def test_branch_dates(self):
        validate(today=MONDAY + dt.timedelta(days=3))
        validate(first_day=MONDAY - dt.timedelta(days=3))
        self.reject("118", today=MONDAY + dt.timedelta(days=4))
        self.reject("119", branch="bad/example")
        self.reject("119", branch="feat/")

    def test_commit_header_and_migration(self):
        for text in ("unscoped", "test(unknown): try", "fix(ops): " + "x"*73):
            self.reject("121", messages=[FIX, text])
        breaking = "fix(ops)!: change schema"
        footer = "\n\nBREAKING CHANGE: migrate history"
        self.assertEqual(commit(breaking + footer), "fix")
        for text in (breaking, FIX + footer):
            self.reject("124", messages=[text])

    def test_size_counts_removals_and_preserves_odd_paths(self):
        paths, size = diff_stats("200\t201\tfile\nname\x0010\t30\ta.ts\x0099\t99\tx/Cargo.lock\x00")
        self.assertEqual(size, 401)
        self.assertIn("file\nname", paths)
        self.reject("126", lines=size)

    def test_empty_template_and_each_missing_section(self):
        with self.assertRaisesRegex(ValueError, "127"):
            sections((ROOT/".github/pull_request_template.md").read_text())
        for heading in SECTIONS:
            self.reject("127", body=BODY.replace(f"## {heading}\nverified", f"## {heading}\n<!-- empty -->"))

    def test_behavior_and_ownership(self):
        self.reject("129", messages=[FIX, "refactor(qt): move helper"])
        self.reject("137", messages=[FIX])
        validate(messages=[FIX], paths={APP, SPEC+"07-file-operations.md"},
                 body=BODY+"\n07-file-operations.md")
        row = "| REQ-OPS-999 | new |"
        owners = "| `OPS` | [07](07.md) | `998`–`999` | 2 |"
        requirement_changes("", row, owners, True)
        for registry, touched in [("",True),(owners,False),(owners+"\n"+owners,True)]:
            with self.assertRaisesRegex(ValueError,"138"):
                requirement_changes("", row, registry, touched)
        with self.assertRaisesRegex(ValueError,"139"):
            requirement_changes(row, "~~REQ-OPS-999~~", owners, False)
        requirement_changes(row, "~~REQ-OPS-999~~ см. §4", owners, False)

    def test_performance_evidence(self):
        perf = ["perf(qt): cache rows"]
        self.reject("133", messages=perf)
        impact = BODY.replace("## Влияние на бюджеты", "## Влияние на бюджеты"+NUMBERS)
        self.reject("134", messages=perf, body=impact)
        profiled = impact.replace(NUMBERS, NUMBERS+PROFILES)
        self.reject("135", messages=perf, body=profiled)
        validate(messages=perf, body=profiled.replace("## Как проверено", "## Как проверено\nbench: rows"))

    def test_separate_changes_and_withdrawal(self):
        for rule, file in [("150","Cargo.lock"), ("190","perf-allowlist.toml"),
                           ("TEST-084","qa/golden/item.png"),("TEST-135",".gitlab-ci.yml")]:
            self.reject(rule, paths={APP,PREFIX+file})
        withdrawal=BODY+"\n- [x] Отзыв релиза"
        self.reject("188", body=withdrawal)
        validate(body=withdrawal, paths={PREFIX+"CHANGELOG.md", PREFIX+"data/org.hics.Files.metainfo.xml"})


if __name__ == "__main__":
    unittest.main()
