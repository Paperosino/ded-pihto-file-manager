"""Positive and adversarial checks for workspace and CI policies."""
import datetime as dt
import json
import os
from unittest.mock import patch
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
import tomllib

import commit_suite
from geiger_summary import risk
from supply_policy import branches, contracts, duplicates, ranges, replay, FILES


class Supply(unittest.TestCase):
    def test_trunk(self):
        day = dt.date(2026,12,23)
        branches({"main":day,"release/2.0":day,"fix/names":day},day)
        for refs in ({},{"main":day,"release/1":day},{"main":day,"feat/tree":day-dt.timedelta(days=8)}):
            with self.assertRaisesRegex(ValueError,"ENG-117"):
                branches(refs,day)
        print("PASS ENG-117")

    def test_commits(self):
        # No network or dependency downloads. All commits share the same old timestamp.
        with tempfile.TemporaryDirectory() as name:
            root = Path(name)
            with patch("commit_suite.ROOT", root), patch("review_policy.ROOT", root):
                self.replay_fixture(root)
        print("PASS ENG-122")

    def replay_fixture(self, root):
        def git(*args):
            return subprocess.check_output(["git", *args], cwd=root, env=env, text=True).strip()

        def commit(label):
            git("add", "hics-files")
            git("commit", "-qm", label, "--allow-empty")
            return git("rev-parse", "HEAD")

        env = dict(os.environ, GIT_AUTHOR_DATE="2001-01-01T00:00:00Z",
                   GIT_COMMITTER_DATE="2001-01-01T00:00:00Z")
        git("init", "-q")
        git("config", "user.name", "Fixture")
        git("config", "user.email", "fixture@example.invalid")
        git("config", "commit.gpgsign", "false")
        folder = root / "hics-files"
        folder.mkdir()
        (folder/"Cargo.toml").write_text('[workspace]\nmembers=["core","other"]\nresolver="2"\n')
        for package in ("core", "other"):
            crate = folder/package
            (crate/"src").mkdir(parents=True)
            (crate/"Cargo.toml").write_text(
                f'[package]\nname="replay-{package}"\nversion="0.1.0"\nedition="2021"\n')
            (crate/"src/lib.rs").write_text("#[test] fn probe() { assert_eq!(1, 1); }")
        subprocess.run(["cargo","generate-lockfile","--offline"], cwd=folder, check=True)
        base = commit("base")
        first = commit("green")
        probe = folder/"other/src/lib.rs"
        probe.write_text("#[test] fn probe() { assert_eq!(1, 2); }")
        bad = commit("broken outside core")
        probe.write_text("#[test] fn probe() { assert_eq!(1, 1); }")
        (root/"motion").mkdir()
        (root/"motion/CMakeLists.txt").write_text("project(Motion)")
        git("add", "motion")
        tip = commit("repaired")
        git("checkout", "-q", "--detach", base)
        target = commit("target advanced")
        revs = commit_suite.revisions(target, tip, pr=True)
        self.assertEqual(revs, [first,bad,tip])
        with self.assertRaisesRegex(ValueError, "ENG-122"):
            commit_suite.revisions(target, tip)
        with self.assertRaisesRegex(ValueError, "empty commit range"):
            commit_suite.run(commit_suite.revisions(tip,tip))
        calls = []
        def execute(args, **kw):
            self.assertIn("--workspace", args)
            self.assertIn("--locked", args)
            if args[1]=="check":
                self.assertIn("--all-targets", args)
            self.assertEqual((kw["cwd"].parent/"motion/CMakeLists.txt").is_file(), len(calls)>=4)
            calls.append(args[1])
            subprocess.run(args, **kw, capture_output=True, text=True)
        with self.assertRaises(subprocess.CalledProcessError) as failure:
            commit_suite.run(revs, execute, hosted=True)
        self.assertIn("probe ... FAILED", failure.exception.stdout)
        self.assertEqual(calls, ["check","test","check","test"])
        commit_suite.run([tip], execute, hosted=True)
        self.assertEqual(calls[-2:], ["check","test"])

    def test_lock(self):
        with tempfile.TemporaryDirectory() as name:
            folder = Path(name)
            lock = folder/"Cargo.lock"
            lock.write_bytes(b"target")
            def update(args,**kw):
                self.assertEqual(args,["cargo","update","-p","a","--precise","1.2.3"])
                self.assertEqual(lock.read_bytes(),b"previous")
                lock.write_bytes(b"target")
            cmd = "cargo update -p a --precise 1.2.3"
            replay(folder,b"previous",b"target",cmd,update)
            for body in (cmd+" ; echo unsafe","",cmd):
                with self.assertRaisesRegex(ValueError,"ENG-151"):
                    replay(folder,b"previous",b"target",body,lambda *a,**k:None)
                self.assertEqual(lock.read_bytes(),b"target")
        print("PASS ENG-151")

    def test_dependencies(self):
        contracts()
        lock = {"package":[dict(name="a",version=x) for x in ("1","2")]}
        bans = dict(skip=[],wildcards="deny")
        bans["multiple-versions"]="deny"
        with self.assertRaisesRegex(ValueError,"ENG-143"):
            duplicates(lock,bans)
        bans["skip"]=[dict(crate="a@1",reason="")]
        with self.assertRaisesRegex(ValueError,"ENG-143"):
            duplicates(lock,bans)
        print("PASS ENG-143")
        for value in ("*","0.*","=1.1.2",">=1",{}):
            with self.assertRaisesRegex(ValueError,"ENG-144"):
                ranges({"target":{"cfg(unix)":{"build-dependencies":{"a":value}}}})
        print("PASS ENG-144")

    def test_advisory_exclusions(self):
        contracts()
        loads = tomllib.loads
        for entry in ("RUSTSEC-2026-0495",
                      {"id": "RUSTSEC-2026-0724", "reason": "MSRV"}):
            def modified(text):
                data = loads(text)
                if "advisories" in data:
                    data["advisories"]["ignore"].append(entry)
                return data

            with self.subTest(entry=entry), patch("supply_policy.tomllib.loads", modified):
                with self.assertRaisesRegex(ValueError, "ENG-149"):
                    contracts()

    def test_trait(self):
        with tempfile.TemporaryDirectory() as name:
            def compile_trait(body):
                return subprocess.run(["rustc","--edition=2021","-Dasync_fn_in_trait","--crate-type=lib",
                                       "--emit=metadata","--out-dir",name,"-"],input=body,text=True,capture_output=True)
            self.assertEqual(compile_trait("pub trait T { fn read(&self); }").returncode,0)
            invalid=compile_trait("pub trait T { async fn read(&self); }")
            self.assertNotEqual(invalid.returncode,0)
            self.assertIn("async",invalid.stderr)
        print("PASS ENG-063")

    def test_ci(self):
        workflow=(FILES.parent/".github/workflows/files-supply.yml").read_text()
        self.assertIn("pull_request:",workflow)
        self.assertIn("cron: '35 2 * * *'",workflow)
        self.assertIn("fail-fast: false",workflow)
        self.assertIn("cargo +1.99.0 audit --json",workflow)
        self.assertIn("cargo +1.99.0 deny --locked --workspace --all-features --format json check advisories bans licenses sources",workflow)
        measured=json.loads((FILES/"docs/qa/dependencies-20261223.json").read_text())
        self.assertTrue(measured["advisories"])
        self.assertGreater(measured["geiger"]["with_unsafe"],0)
        with self.assertRaisesRegex(ValueError,"SEC-125"):
            risk({"packages":[]})
        for key in ("ENG-148","SEC-120","SEC-121","SEC-125"):
            print("PASS "+key)


if __name__=="__main__":
    for suite in ("test-supply-scan.py", "test-supply-duration.py",
                  "test-license-inventory.py"):
        subprocess.run([sys.executable, "-B", str(Path(__file__).with_name(suite))], check=True)
    unittest.main(verbosity=0)
