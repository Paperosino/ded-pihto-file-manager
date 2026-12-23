"""Positive and adversarial checks for workspace and CI policies."""
import datetime as dt
import json
from pathlib import Path
import subprocess
import tempfile
import unittest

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
        calls = []
        def check(args,**kw):
            self.assertTrue((kw["cwd"]/"Cargo.toml").is_file())
            calls.append(args[1])
            if len(calls)==2:
                raise subprocess.CalledProcessError(1,args)
        with self.assertRaises(subprocess.CalledProcessError):
            commit_suite.run(["HEAD","HEAD"],check)
        self.assertEqual(calls,["check","test"])
        print("PASS ENG-122")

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
        self.assertIn("cargo +1.99.0 deny --locked check advisories bans licenses sources",workflow)
        measured=json.loads((FILES/"docs/qa/dependencies-20261223.json").read_text())
        self.assertTrue(measured["advisories"])
        self.assertGreater(measured["geiger"]["with_unsafe"],0)
        with self.assertRaisesRegex(ValueError,"SEC-125"):
            risk({"packages":[]})
        for key in ("ENG-148","SEC-120","SEC-121","SEC-125"):
            print("PASS "+key)


if __name__=="__main__":
    unittest.main(verbosity=0)
