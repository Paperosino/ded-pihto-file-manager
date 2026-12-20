#!/usr/bin/env python3
"""Exercise the actual release CLI on a disposable disk-backed repository."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
A = "api::open"
B = "api::close"
WARNING = {"warning": "open is deprecated, use read", "report": "https://qa.invalid/run/1"}
NOTE = " — use read instead"


class Release(unittest.TestCase):
    def git(self, *args):
        return subprocess.check_output(["git", "-C", self.root, *args], text=True).strip()

    def setUp(self):
        tmp = tempfile.TemporaryDirectory(dir=os.environ.get("TMPDIR", "/var/tmp"))
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name) / "hics-files"
        self.root.mkdir()
        self.git("init", "--quiet")
        self.git("config", "user.email", "test@example.invalid")
        self.git("config", "user.name", "Release fixture")
        self.git("config", "commit.gpgsign", "false")
        self.git("config", "core.hooksPath", "/dev/null")
        for f in ("scripts/release_ticket.py", "scripts/check_deprecation.py", "docs/spec/22-testing-qa.md"):
            path = self.root / f
            path.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(ROOT / f, path)
        self.cmd = [sys.executable, "-B", str(self.root / "scripts/release_ticket.py")]
        self.body = subprocess.check_output(self.cmd + ["--template"], text=True).split("---\n")[-1]
        self.body = (self.body.replace("[ ]", "[x]").replace("→ URL", "→ https://qa.invalid/report")
                     .replace("=TODO", "=PASS"))
        self.log = "# Changelog\n"

    def snapshot(self, v, features, changes="", publish=True):
        self.log += f"## {v}\n{changes}\n"
        (self.root / "CHANGELOG.md").write_text(self.log)
        (self.root / "Cargo.toml").write_text(f'[workspace.package]\nversion="{v}"\n')
        (self.root / "docs/release-surface.json").write_text(json.dumps({"version": v, "features": features}))
        self.git("add", ".")
        self.git("commit", "-qm", v)
        if publish:
            self.git("tag", "v" + v)

    def verify(self, error=None):
        sha = self.git("rev-parse", "HEAD")
        p = subprocess.run(self.cmd + ["--commit", sha], input=self.body.replace("Коммит: SHA", "Коммит: " + sha),
                           text=True, capture_output=True, cwd=self.root)
        self.assertEqual(p.returncode, int(error is not None), p.stderr)
        if error:
            self.assertIn(error, p.stderr)
        else:
            self.assertIn("PASS release ticket", p.stdout)

    def warned(self, key=A, proof=WARNING):
        for v in ("1.0", "1.1"):
            self.snapshot(v, {A: None, B: None, key: proof}, f"### Deprecated\n- `{key}`{NOTE}")

    def test_first_release(self):
        self.snapshot("0.1.0", {A: None, B: None}, "", False)
        self.verify()

    def test_first_release_without_inventory(self):
        self.snapshot("0.1.0", {}, "", False)
        self.verify("missing feature inventory")

    def test_release(self):
        self.warned()
        self.snapshot("2.0", {B: None}, f"### Removed\n- {A}{NOTE}", False)
        self.verify()

    def test_unrecorded(self):
        self.warned()
        self.snapshot("2.0", {B: None}, "", False)
        self.verify("Removed inventory mismatch")

    def test_collision(self):
        self.warned(B)
        self.snapshot("2.0", {B: None}, f"### Removed\n- {A}{NOTE}", False)
        self.verify("after 0 warning releases")

    def test_false_warning(self):
        self.warned(proof=None)
        self.snapshot("2.0", {B: None}, f"### Removed\n- {A}{NOTE}", False)
        self.verify("Deprecated inventory mismatch")

    def test_missing_report(self):
        self.warned(proof={"warning": "deprecated"})
        self.snapshot("2.0", {B: None}, f"### Removed\n- {A}{NOTE}", False)
        self.verify("missing warning text or report")

    def test_history_rewritten(self):
        self.warned()
        self.log = self.log.replace("use read instead", "rewritten", 1)
        self.snapshot("2.0", {B: None}, f"### Removed\n- {A}{NOTE}", False)
        self.verify("was rewritten")

    def test_migration(self):
        self.warned()
        self.snapshot("2.0", {B: None}, f"### Removed\n- {A}", False)
        self.verify("missing migration note")

    def test_invented_release(self):
        self.warned()
        self.git("tag", "-d", "v1.1")
        self.snapshot("2.0", {B: None}, f"### Removed\n- {A}{NOTE}", False)
        self.verify("must equal published tags")


if __name__ == "__main__":
    result = unittest.main(exit=False).result
    if not result.wasSuccessful() or result.skipped or not result.testsRun:
        sys.exit(1)
    print("PASS REQ-API-126 release ticket: tagged inventory and warning history")
    print(f"SUMMARY deprecation: {result.testsRun} PASS, 0 FAIL/GAP; 1 ids covered")
