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
from unittest.mock import patch

import agent_work as work

KEY = "REQ-OPS-001"
LINE = f"| {KEY} | preserve contents | MUST |"
PATH = f"{work.MATRIX}/{KEY}.json"
ROW = dict(id=KEY, status="met", source="docs/spec/ops.md", line=1,
           implementation_evidence=["copy.rs publication"], verification_evidence=[PATH])
PASS = dict(condition="published file", expected="original bytes", route="copy job",
            check="compare files", observed="identical bytes", verdict="PASS", probes=["rust:hics-fm-ops:copy_test"])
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
        excluded = item | {"basis": "REQ-OPS-002 excludes this backend"}
        for change in ({"basis": "not applicable"}, {"reason": "нет доступа к стенду"},
                       {"check": "harness cannot inject clicks"}, {"condition": "Ввод мышью"},
                       {"route": "keyboard"}, {"condition": "text overflow"}):
            with self.subTest(change=change), self.assertRaises(ValueError):
                work.validate(KEY, ROW, M | {"criteria": [PASS, excluded | change]}, LINE)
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
            shutil.copyfile(work.ROOT/"scripts/work_guard.py", root/"scripts/work_guard.py")
            shutil.copyfile(work.__file__, root / "scripts/agent_work.py")
            shutil.copyfile(work.ROOT/"scripts/acceptance_contract.py", root/"scripts/acceptance_contract.py")
            write(ROW["source"], LINE)
            write(work.REG, {"requirements": [ROW | {"status": "partial"}]})
            write(f"{work.SESSIONS}/TEMPLATE.md", "Статус — в работе")
            git("init", "-q")
            git("add", ".")
            git("commit", "-qm", "base")
            run("start", KEY, error="plan 20+")
            session = Path(run("next").strip()).name
            self.assertIn(session, run("status"))
            run("start", KEY, error="unfinished session")
            run("check", "--reviewed", KEY, error="explicit review")
            run("matrix", KEY)
            run("matrix", KEY, error="File exists")
            write(work.REG, {"requirements": [ROW]})
            run("check", error="missing independent review")
            git("add", f"hics-files/{work.REG}")
            write(PATH, M)
            run("check",error="acceptance.py")
            # Deliberately fabricated fixture only tests the data gate. CI separately reruns commands.
            subprocess.run([sys.executable,"-B","-c", """
import json,sys
sys.path.insert(0,"scripts")
import agent_work as w
import acceptance_contract as c
s=w.Snapshot()
key="REQ-OPS-001"
m=s.load(c.MATRIX+"/"+key+".json")
stages=c.plan(key,m,[])["stages"]
d=dict(c.identity(s,key,w.ROOT),status="PASS",mode="development",base=w.revision("HEAD"),
       binary="1"*64,cli="3"*64,environment="4"*64,steps={n:dict(status="PASS",exit=0,log="2"*64) for n in stages},frames={})
w.create(c.RECEIPTS+"/"+key+".json",json.dumps(d))
"""],cwd=root,env=env,check=True,capture_output=True)
            run("check")
            write("src.rs","changed")
            run("check",error="stale acceptance receipt")
            (root/"src.rs").unlink()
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
            write(ROW["source"],LINE)
            journal=root/work.SESSIONS/session
            journal.write_text(journal.read_text().replace("в работе","завершён"))
            run("next",error="commit previous work")
            git("add",".")
            run("check","--staged")
            git("commit","-qm","seal")
            run("audit-history","--base","HEAD~2")
            write("new-source.rs","later independent source")
            git("add",".")
            git("commit","-qm","next source")
            self.assertIn("ARCHIVED",run("check","--base","HEAD~3"))
            # A receipt is verified at the introducing commit, not a later journal edit.
            self.assertIn("ARCHIVED "+KEY,run("check","--base","HEAD~3"))
            receipt=root/"docs/implementation/acceptance"/(KEY+".json")
            original=receipt.read_text()
            receipt.write_text(original+" ")
            run("check","--base","HEAD~3",error="stale acceptance receipt")
            receipt.write_text(original)
            write("new-source.rs","uncommitted source")
            run("check","--base","HEAD~3",error="stale acceptance receipt")
            write("new-source.rs","later independent source")
            changed=copy.deepcopy(M)
            changed["review"]="different review in later session"
            write(PATH,changed)
            run("check","--base","HEAD~3",error="stale acceptance receipt")
            write(PATH,M)
            later="20991231T235959Z.md"
            write(f"{work.SESSIONS}/{later}", "Статус — в работе. "+KEY+"\nПлан — 1 partial из очереди")
            reason="One synthetic ID to exercise session normalization"
            preview=run("repair",later,"--small-reason",reason)
            self.assertIn("План — "+KEY,preview)
            self.assertIn("1 partial",(root/work.SESSIONS/later).read_text())
            run("repair",later,"--small-reason",reason,"--apply")
            git("add",".")
            run("check","--staged")
            git("commit","-qm","second session")
            run("audit-history","--base","HEAD~4")
            # A second simultaneous journal must fail even when only in Git's index.
            write(f"{work.SESSIONS}/20991231T235959Z.md",preview)
            write(f"{work.SESSIONS}/21000101T010000Z.md",preview)
            git("add",".")
            run("check","--staged",error="previous session must be closed")


class HistoricalBase(unittest.TestCase):
    def test_publication_map_requires_same_tree_and_ancestor(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            run = lambda *a, **k: subprocess.run(["git", *a], cwd=root, check=True, capture_output=True, text=True, **k).stdout.strip()
            run("init", "-q")
            run("config", "user.email", "fixture@example.invalid")
            run("config", "user.name", "Fixture")
            (root / "x").write_text("one")
            run("add", "x")
            run("commit", "-qm", "old")
            old = run("rev-parse", "HEAD")
            run("checkout", "-q", "--orphan", "published")
            (root / "x").write_text("one")
            run("add", "x")
            run("commit", "-qm", "published base")
            base = run("rev-parse", "HEAD")
            run("commit", "-q", "--allow-empty", "-m", "tip")
            tip = run("rev-parse", "HEAD")
            mapping = root / ".git/publication/main-map.tsv"
            mapping.parent.mkdir(parents=True)
            mapping.write_text(f"{old}\t{base}\n")
            with patch.object(work, "ROOT", root):
                self.assertEqual(work.historical_ref(old, tip), base)
                (root / "x").write_text("different tree")
                run("add", "x")
                run("commit", "-qm", "tree changed")
                tip2 = run("rev-parse", "HEAD")
                mapping.write_text(f"{old}\t{tip2}\n")
                with self.assertRaises(ValueError):
                    work.historical_ref(old, tip2)
                mapping.write_text("")
                with self.assertRaises(ValueError):
                    work.historical_ref(old, tip2)


if __name__ == "__main__":
    unittest.main()
