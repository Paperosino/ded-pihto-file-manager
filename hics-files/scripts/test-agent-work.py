#!/usr/bin/env python3
"""Exercise the acceptance gate against a private, nested Git index."""
import copy
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

import agent_work as work

KEY = "REQ-OPS-001"
LINE = f"| {KEY} | preserve contents | MUST |"
PATH = f"{work.MATRIX}/{KEY}.json"
ROW = dict(id=KEY, status="met", source="docs/spec/ops.md", line=1,
           implementation_evidence=["copy.rs publication"], verification_evidence=[PATH])
PASS = dict(condition="published file", expected="original bytes", route="copy job",
            check="compare files", observed="identical bytes", verdict="PASS")
M = dict(id=KEY, version=1, spec=LINE, build="fixture 1", review="truncated file rejected",
         criteria=[PASS])


class Gate(unittest.TestCase):
    def test_bad_rows(self):
        for change in ({"criteria": []}, {"id": "REQ-OPS-002"}, {"spec": "old"},
                       {"review": ""}, {"build": ""}, {"criteria": [PASS, PASS]}):
            with self.subTest(change=change), self.assertRaises(ValueError):
                work.validate(KEY, ROW, M | change, LINE)

    def test_atomic_verdicts(self):
        for verdict in ("FAIL", "BLOCKED", "NOT RUN", "unknown", "N/A"):
            item = dict(condition="broken copy", reason="unsupported", verdict=verdict)
            with self.subTest(verdict=verdict), self.assertRaises(ValueError):
                work.validate(KEY, ROW, M | {"criteria": [PASS, item]}, LINE)
        excluded = item | {"basis": "spec excludes case"}
        work.validate(KEY, ROW, M | {"criteria": [PASS, excluded]}, LINE)
        with self.assertRaises(ValueError):
            work.validate(KEY, ROW, M | {"criteria": [excluded]}, LINE)

    def test_evidence(self):
        for field in ("observed", "expected", "route", "check", "condition"):
            with self.subTest(field=field), self.assertRaises(ValueError):
                work.validate(KEY, ROW, M | {"criteria": [PASS | {field: "TODO"}]}, LINE)
        for change in ({"remaining": "unverified"}, {"implementation_evidence": []},
                       {"verification_evidence": ["no link"]}):
            with self.subTest(change=change), self.assertRaises(ValueError):
                work.validate(KEY, ROW | change, M, LINE)
        with self.assertRaises(ValueError):
            json.loads('{"id": 1, "id": 2}', object_pairs_hook=work.unique)

    def test_git_snapshots(self):
        tmp = Path(os.environ.get("TMPDIR", "/var/tmp"))
        fs = subprocess.check_output(["findmnt", "-T", tmp, "-no", "FSTYPE"], text=True).strip()
        self.assertNotIn(fs, ("tmpfs", "ramfs"))
        with tempfile.TemporaryDirectory(dir=tmp) as scratch:
            root = Path(scratch) / "hics-files"
            root.mkdir()
            env = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}
            def git(*args):
                subprocess.run(["git", "-c", "user.name=fixture", "-c", "user.email=test@example.invalid",
                                "-c", "commit.gpgsign=false", "-c", "core.hooksPath=/dev/null", *args],
                               cwd=scratch, check=True, env=env)
            def run(*args, error=None):
                out = subprocess.run([sys.executable, "-B", "scripts/agent_work.py", *args],
                                     cwd=root, env=env, capture_output=True, text=True, timeout=15)
                if error:
                    self.assertNotEqual(out.returncode, 0, args)
                    self.assertIn(error, out.stderr)
                else:
                    self.assertEqual(out.returncode, 0, out.stderr)
                return out.stdout
            def write(path, value):
                file = root / path
                file.parent.mkdir(parents=True, exist_ok=True)
                file.write_text(value if isinstance(value, str) else json.dumps(value))
            (root / "scripts").mkdir()
            shutil.copyfile(work.__file__, root / "scripts/agent_work.py")
            write(ROW["source"], LINE)
            write(work.REG, {"requirements": [ROW | {"status": "partial"}]})
            write(f"{work.SESSIONS}/TEMPLATE.md", "Статус — в работе")
            git("init", "-q")
            git("add", ".")
            git("commit", "-qm", "base")
            session = Path(run("start", KEY).strip()).name
            self.assertIn(session, run("status"))
            run("start", KEY, error="unfinished session")
            run("check", "--reviewed", KEY, error="explicit review")
            run("matrix", KEY)
            run("matrix", KEY, error="File exists")
            write(work.REG, {"requirements": [ROW]})
            run("check", error="missing independent review")
            git("add", f"hics-files/{work.REG}")
            write(PATH, M)
            run("check")
            run("check", "--staged", error="needs")
            git("add", ".")
            write(PATH, "{")
            run("check", "--staged")
            git("commit", "-qm", "accepted")
            self.assertIn("Net met: 1", run("summary", session))
            write(PATH, M)
            run("check", "--base", "HEAD^", "--reviewed", KEY)
            (root / PATH).unlink()
            run("check", error="removed matrix")
            changed = copy.deepcopy(M)
            changed["criteria"][0]["condition"] = "different"
            write(PATH, changed)
            run("check", error="criteria_change")
            write(PATH, M)
            write(ROW["source"], LINE + " new")
            run("check", error="specification changed")


if __name__ == "__main__":
    unittest.main()
