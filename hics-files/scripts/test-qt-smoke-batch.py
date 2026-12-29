"""Disk-only fixtures. No Cargo, GUI or global lock."""
import fcntl
import json
import os
from pathlib import Path
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

import qt_smoke_batch as batch
import test_level


class Batch(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory(prefix="target-fixture-", dir=os.environ.get("HICS_QA_TARGET_ROOT", "/var/tmp/dpfm"))
        self.addCleanup(tmp.cleanup)
        self.target = Path(tmp.name)
        self.root = self.target / "repo"
        self.root.mkdir()
        self.lock = self.target / "fixture.lock"
        self.enterContext(patch.object(batch, "LOCK", self.lock))
        self.tip = self.enterContext(patch.object(batch, "revision", return_value=b"tip"))
        self.app = self.target / "debug/hics-fm-app"
        self.app.parent.mkdir()
        self.app.write_bytes(b"fixture")
        self.app.chmod(0o700)
        crate = self.root / "crates/hics-fm-app"
        self.record = dict(reason="compiler-artifact", executable=str(self.app),
                           filenames=[str(self.app)], profile={"test": False},
                           features=["default", "archive-rar", "native-sftp", "gvfs", "media-preview"],
                           manifest_path=str(crate / "Cargo.toml"),
                           target=dict(kind=["bin"], name=self.app.name,
                                       src_path=str(crate / "src/main.rs")))
        self.end = dict(reason="build-finished", success=True)
        self.calls = []

    def build(self, argv, **kwargs):
        self.assertIn("--locked", argv)
        self.assertIn("--offline", argv)
        self.assertIn("--message-format=json-render-diagnostics", argv)
        self.assert_locked()
        self.calls.append("build")
        return SimpleNamespace(returncode=0, stdout=json.dumps(self.record)+"\n"+json.dumps(self.end))

    def assert_locked(self):
        with self.lock.open("a") as other, self.assertRaises(BlockingIOError):
            fcntl.flock(other, fcntl.LOCK_EX | fcntl.LOCK_NB)

    def invoke(self, consume):
        batch.dispatch((5, 6), self.root, self.target, self.target, self.build, consume)

    def test_private_target_requires_exact_owner_only_parent(self):
        target = self.root / "target-check"
        self.root.chmod(0o700)
        with patch.dict(os.environ, {"HICS_QA_TARGET_ROOT": str(self.root)}):
            batch.smoke_plan((5, 6), target)
            with self.assertRaises(ValueError):
                batch.smoke_plan((5, 6), self.root / "child/target-check")
            target.symlink_to(self.target)
            with self.assertRaises(ValueError):
                batch.smoke_plan((5, 6), target)
            target.unlink()
            self.root.chmod(0o750)
            with self.assertRaises(ValueError):
                batch.smoke_plan((5, 6), target)

    def test_dispatcher(self):
        def fake(argv, **kwargs):
            if argv[0] == "cargo":
                return self.build(argv, **kwargs)
            self.assert_locked()
            self.assertIn(str(self.app), argv)
            self.assertTrue(kwargs["pass_fds"])
            self.calls.append(Path(argv[-1]).parent.name)
        self.addCleanup(os.chdir, Path.cwd())
        with (patch.object(test_level, "ROOT", self.root), patch.object(test_level, "run", fake),
              patch.object(test_level, "TOTAL", test_level.collections.Counter()),
              patch.dict(os.environ, TMPDIR=str(self.target), CARGO_TARGET_DIR=str(self.target)),
              patch("sys.argv", ["test_level.py", "6", "5"])):
            self.assertEqual(test_level.main(), 0)
        self.assertEqual(self.calls, ["build"] + ["T6"]*7 + ["T5"]*6)
        with self.lock.open("a") as released:
            fcntl.flock(released, fcntl.LOCK_EX | fcntl.LOCK_NB)

    def test_contended(self):
        with self.lock.open("a") as held:
            fcntl.flock(held, fcntl.LOCK_EX)
            with self.assertRaises(BlockingIOError):
                self.invoke(None)
        self.assertFalse(self.calls)

    def test_previous_success_cannot_authorize_another_invocation(self):
        def consume(n, folder, app, verify, inherited):
            verify()
            self.calls.append(n)

        self.record["fresh"] = True
        self.invoke(consume)
        previous = batch.identity(self.app)
        second = self.target / "second"
        second.mkdir()
        self.tip.return_value = b"other-tip"
        self.record["features"] = ["gvfs"]
        with patch.dict(os.environ, RUSTFLAGS="-Copt-level=1"), self.assertRaises(ValueError):
            batch.dispatch((5, 6), self.root, self.target, second, self.build, consume)
        self.assertEqual(self.calls, ["build", 5, 6, "build"])
        self.assertEqual(batch.identity(self.app), previous)

    def test_dirty_before_build(self):
        self.tip.side_effect = ValueError("dirty")
        with self.assertRaises(ValueError):
            self.invoke(None)
        self.assertEqual(self.calls, [])

    def test_failed_build_with_stale_file(self):
        def failure(*args, **kwargs):
            result = self.build(*args, **kwargs)
            result.returncode = 101
            return result
        with self.assertRaises(ValueError):
            batch.dispatch((5, 6), self.root, self.target, self.target, failure, None)

    def test_single_level_unchanged(self):
        with patch.object(test_level, "run") as build, patch.object(test_level, "scenario") as probe:
            test_level.level(5, self.target)
        build.assert_called_once_with(["cargo", "build", "--locked", "--offline", "-p", "hics-fm-app"])
        self.assertEqual(probe.call_count, 6)

    def test_bad_evidence(self):
        for delta in (dict(features=["default", "archive-rar", "native-sftp", "gvfs"]),
                      dict(features=["default"]), dict(profile={"test": True}),
                      dict(manifest_path="/other"), dict(filenames=[]),
                      dict(executable="/stale"), dict(target=self.record["target"] | {"kind": ["lib"]})):
            with self.subTest(delta=delta), self.assertRaises(ValueError):
                batch.artifact(json.dumps(self.record | delta)+"\n"+json.dumps(self.end),
                               self.root, self.target)
        for entries in ([self.record], [self.end], [self.record]*2+[self.end],
                        [self.record, self.end, self.end], [self.record, self.end | {"success": False}]):
            with self.assertRaises(ValueError):
                batch.artifact("\n".join(map(json.dumps, entries)), self.root, self.target)

    def test_replaced_during_checks(self):
        def replace(*args, **kwargs):
            self.calls.append("probe")
            self.app.write_bytes(b"changed")
        with patch.object(test_level, "scenario", replace), self.assertRaises(ValueError):
            self.invoke(test_level.smoke)
        self.assertEqual(self.calls, ["build", "probe"])

    def test_bad_binary(self):
        self.app.chmod(0o600)
        with self.assertRaises(ValueError):
            batch.identity(self.app)
        other = self.app.rename(self.target / "other")
        other.chmod(0o700)
        self.app.symlink_to(other)
        with self.assertRaises(ValueError):
            batch.identity(self.app)

    def test_revision_changed(self):
        self.tip.side_effect = [b"a", b"b"]
        with self.assertRaises(ValueError):
            self.invoke(None)
        self.assertEqual(self.calls, ["build"])


if __name__ == "__main__":
    unittest.main()
