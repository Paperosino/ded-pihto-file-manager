"""Positive and adversarial checks for the future MAJOR profile migration gate."""
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
SCRIPT = ROOT / "scripts/config-migration.py"


def fake_app(path: Path, version: str, drop_bookmark: bool = False,
             fail_corrupt: bool = False) -> None:
    path.write_text(
        "#!/usr/bin/env python3\n"
        "import json, os, sys, tomllib\n"
        "from pathlib import Path\n"
        f"VERSION = {version!r}; DROP = {drop_bookmark!r}; FAIL_CORRUPT = {fail_corrupt!r}\n"
        "def corrupt():\n"
        "    if not FAIL_CORRUPT:\n"
        "        return False\n"
        "    config = Path(os.environ['XDG_CONFIG_HOME']) / 'hics-fm'\n"
        "    for name in ('views.json', 'config.toml', 'bookmarks.toml'):\n"
        "        path = config / name\n"
        "        if not path.is_file():\n"
        "            continue\n"
        "        try:\n"
        "            if name.endswith('.json'):\n"
        "                json.loads(path.read_text())\n"
        "            else:\n"
        "                tomllib.loads(path.read_text())\n"
        "        except Exception:\n"
        "            return True\n"
        "    return False\n"
        "if sys.argv[1:] == ['--diagnose']:\n"
        "    if corrupt():\n"
        "        print('invalid configuration', file=sys.stderr)\n"
        "        sys.exit(1)\n"
        "    print('HICS Files diagnostic')\n"
        "    print('version: ' + VERSION)\n"
        "elif sys.argv[1:] == ['--places', '--json']:\n"
        "    config = Path(os.environ['XDG_CONFIG_HOME']) / 'hics-fm/bookmarks.toml'\n"
        "    rows = []\n"
        "    if config.is_file():\n"
        "        doc = tomllib.loads(config.read_text())\n"
        "        for row in doc.get('bookmark', []):\n"
        "            if DROP and row['label'] == 'Drop me':\n"
        "                continue\n"
        "            rows.append({'label': row['label'], 'uri': row['uri'], 'bookmarkId': row['id'], 'bookmarkIndex': len(rows)})\n"
        "    print(json.dumps(rows))\n"
        "else:\n"
        "    sys.exit(2)\n", encoding="utf-8")
    path.chmod(0o755)


def run(*args):
    return subprocess.run([sys.executable, "-B", str(SCRIPT), *args],
                          text=True, capture_output=True)


class Migration(unittest.TestCase):
    def test_snapshot_provenance_and_future_read(self):
        with tempfile.TemporaryDirectory() as name:
            tmp = Path(name)
            profile = tmp / "hics-fm"
            profile.mkdir()
            (profile / "views.json").write_text(
                '{"version":1,"_future":1.00,"views":{"file:///a":{"zoom":2}}}\n')
            (profile / "config.toml").write_text(
                "version = 1\n[future]\nkey = 'kept'\n[view]\nzoom = 48\n")
            (profile / "bookmarks.toml").write_text(
                "version = 1\n[[bookmark]]\nid = 'one'\nuri = 'file:///a'\n"
                "label = 'Alpha'\norder = 1\n")
            old = tmp / "old-app"
            new = tmp / "new-app"
            fake_app(old, "0.1.0")
            fake_app(new, "1.0.0")
            result = run("snapshot", "--profile", str(profile),
                         "--output", str(tmp / "snap"), "--app", str(old))
            self.assertEqual(result.returncode, 0, result.stderr)
            manifest = json.loads((tmp / "snap/manifest.json").read_text())
            self.assertEqual(manifest["application_version"], "0.1.0")
            self.assertIn("views.json", manifest["files"])
            # Current 0.x release must refuse before any previous MAJOR exists.
            refused = run("verify", "--snapshot", str(tmp / "snap"),
                          "--output", str(tmp / "out0"), "--app", str(new))
            self.assertNotEqual(refused.returncode, 0)
            self.assertIn("previous MAJOR release is required", refused.stderr)
            # The existing test double exercises adjacent MAJOR numbers only.
            ok = run("verify", "--snapshot", str(tmp / "snap"),
                     "--output", str(tmp / "out1"), "--app", str(new),
                     "--current-version", "1.0.0")
            self.assertEqual(ok.returncode, 0, ok.stderr)
            report = json.loads((tmp / "out1/report.json").read_text())
            self.assertEqual(report["previous_version"], "0.1.0")
            self.assertEqual(report["current_version"], "1.0.0")
            self.assertTrue(report["checks"]["files_unchanged_on_read"])
            self.assertTrue(report["version_override"])
            self.assertEqual(report["previous_application_sha256"], hashlib.sha256(old.read_bytes()).hexdigest())
            self.assertEqual(report["current_application_sha256"], hashlib.sha256(new.read_bytes()).hexdigest())
            self.assertEqual(report["checks"]["bookmarks"], 1)
            # Tampered snapshot file is rejected.
            (tmp / "snap/profile/views.json").write_text("{}\n")
            tampered = run("verify", "--snapshot", str(tmp / "snap"),
                           "--output", str(tmp / "out2"), "--app", str(new),
                           "--current-version", "1.0.0")
            self.assertNotEqual(tampered.returncode, 0)
            self.assertIn("snapshot file changed", tampered.stderr)
            # Same MAJOR snapshot is not a previous MAJOR release.
            (tmp / "snap/profile/views.json").write_text(
                '{"version":1,"_future":1.00,"views":{"file:///a":{"zoom":2}}}\n')
            fake_app(new, "1.0.0")
            snap2 = run("snapshot", "--profile", str(profile),
                        "--output", str(tmp / "snap2"), "--app", str(new))
            self.assertEqual(snap2.returncode, 0, snap2.stderr)
            same = run("verify", "--snapshot", str(tmp / "snap2"),
                       "--output", str(tmp / "out3"), "--app", str(new),
                       "--current-version", "1.0.0")
            self.assertNotEqual(same.returncode, 0)
            self.assertIn("previous MAJOR release is required", same.stderr)
            # A bookmark missing from the projection fails verification.
            fake_app(new, "1.0.0", drop_bookmark=True)
            profile_bookmarks = profile / "bookmarks.toml"
            profile_bookmarks.write_text(
                "version = 1\n[[bookmark]]\nid = 'one'\nuri = 'file:///a'\n"
                "label = 'Alpha'\norder = 1\n[[bookmark]]\nid = 'two'\nuri = 'file:///b'\n"
                "label = 'Drop me'\norder = 2\n")
            snap3 = run("snapshot", "--profile", str(profile),
                        "--output", str(tmp / "snap3"), "--app", str(old))
            self.assertEqual(snap3.returncode, 0, snap3.stderr)
            missing = run("verify", "--snapshot", str(tmp / "snap3"),
                          "--output", str(tmp / "out4"), "--app", str(new),
                          "--current-version", "1.0.0")
            self.assertNotEqual(missing.returncode, 0)
            self.assertIn("bookmarks missing from places projection", missing.stderr)


    def test_corrupt_configuration_rejected_without_touching_snapshot(self):
        with tempfile.TemporaryDirectory() as name:
            tmp = Path(name)
            profile = tmp / "hics-fm"
            profile.mkdir()
            (profile / "views.json").write_text("{not valid json\n")
            (profile / "config.toml").write_text("version = 1\n")
            old = tmp / "old-app"
            new = tmp / "new-app"
            fake_app(old, "0.1.0")
            fake_app(new, "1.0.0", fail_corrupt=True)
            snap = run("snapshot", "--profile", str(profile),
                       "--output", str(tmp / "snap"), "--app", str(old))
            self.assertEqual(snap.returncode, 0, snap.stderr)
            source = tmp / "snap/profile"
            before = {path.name: path.read_bytes() for path in source.iterdir()}
            bad = run("verify", "--snapshot", str(tmp / "snap"),
                      "--output", str(tmp / "out"), "--app", str(new),
                      "--current-version", "1.0.0")
            self.assertNotEqual(bad.returncode, 0)
            self.assertIn("current release failed --diagnose", bad.stderr)
            after = {path.name: path.read_bytes() for path in source.iterdir()}
            self.assertEqual(before, after, "snapshot source changed after a failed read")
            self.assertFalse((tmp / "out/report.json").exists())

    def test_verification_is_repeatable_and_keeps_unknown_values(self):
        with tempfile.TemporaryDirectory() as name:
            tmp = Path(name)
            profile = tmp / "hics-fm"
            profile.mkdir()
            views = '{"version":1,"_future":1.00,"views":{"file:///a":{"zoom":2}}}\n'
            config = "version = 1\n[future]\nkey = 'kept'\n[view]\nzoom = 48\n"
            (profile / "views.json").write_text(views)
            (profile / "config.toml").write_text(config)
            (profile / "bookmarks.toml").write_text(
                "version = 1\n[[bookmark]]\nid = 'one'\nuri = 'file:///a'\n"
                "label = 'Alpha'\norder = 1\n")
            old = tmp / "old-app"
            new = tmp / "new-app"
            fake_app(old, "0.1.0")
            fake_app(new, "1.0.0")
            snap = run("snapshot", "--profile", str(profile),
                       "--output", str(tmp / "snap"), "--app", str(old))
            self.assertEqual(snap.returncode, 0, snap.stderr)
            before = {path.name: path.read_bytes()
                      for path in (tmp / "snap/profile").iterdir()}
            first = run("verify", "--snapshot", str(tmp / "snap"),
                        "--output", str(tmp / "out1"), "--app", str(new),
                        "--current-version", "1.0.0")
            second = run("verify", "--snapshot", str(tmp / "snap"),
                         "--output", str(tmp / "out2"), "--app", str(new),
                         "--current-version", "1.0.0")
            self.assertEqual(first.returncode, 0, first.stderr)
            self.assertEqual(second.returncode, 0, second.stderr)
            report1 = json.loads((tmp / "out1/report.json").read_text())
            report2 = json.loads((tmp / "out2/report.json").read_text())
            self.assertEqual(report1, report2)
            self.assertEqual(report1["changed"], [])
            for name in ("views.json", "config.toml", "bookmarks.toml"):
                self.assertEqual(
                    (tmp / "out1/home/config/hics-fm" / name).read_text(),
                    before[name].decode(), "user value changed or dropped")
            after = {path.name: path.read_bytes()
                     for path in (tmp / "snap/profile").iterdir()}
            self.assertEqual(before, after)

    def test_invalid_and_future_manifest_versions_are_rejected(self):
        with tempfile.TemporaryDirectory() as name:
            tmp = Path(name)
            profile = tmp / "hics-fm"
            profile.mkdir()
            (profile / "views.json").write_text('{"version":1}\n')
            old = tmp / "old-app"
            fake_app(old, "0.1.0")
            snap = run("snapshot", "--profile", str(profile),
                       "--output", str(tmp / "snap"), "--app", str(old))
            self.assertEqual(snap.returncode, 0, snap.stderr)
            manifest = tmp / "snap/manifest.json"
            original = manifest.read_text()
            manifest.write_text(original.replace('"0.1.0"', '"not-a-version"'))
            invalid = run("verify", "--snapshot", str(tmp / "snap"),
                          "--output", str(tmp / "invalid"), "--app", str(old),
                          "--current-version", "2.0.0")
            self.assertNotEqual(invalid.returncode, 0)
            self.assertIn("invalid version", invalid.stderr)
            manifest.write_text(original.replace('"0.1.0"', '"2.0.0"'))
            future = run("verify", "--snapshot", str(tmp / "snap"),
                         "--output", str(tmp / "future"), "--app", str(old),
                         "--current-version", "1.0.0")
            self.assertNotEqual(future.returncode, 0)
            self.assertIn("previous MAJOR release is required", future.stderr)

    def test_migrate_from_previous_major_rejects_false_positives(self):
        with tempfile.TemporaryDirectory() as name:
            tmp = Path(name)
            profile = tmp / "hics-fm"
            profile.mkdir()
            (profile / "bookmarks.toml").write_text(
                "version = 1\n[[bookmark]]\nid='a'\nlabel='Same'\nuri='file:///a'\norder=1\n"
                "[[bookmark]]\nid='b'\nlabel='Same'\nuri='file:///b'\norder=2\n")
            app = tmp / "app"
            fake_app(app, "0.1.0")
            snap = tmp / "snap"
            result = run("snapshot", "--profile", str(profile), "--output", str(snap),
                         "--app", str(app))
            self.assertEqual(result.returncode, 0, result.stderr)
            manifest = snap / "manifest.json"
            original = manifest.read_bytes()
            fake_app(app, "1.0.0")
            body = app.read_text()

            def reject(case, reason, target="1.0.0"):
                out = tmp / case
                result = run("verify", "--snapshot", str(snap), "--app", str(app),
                             "--output", str(out), "--current-version", target)
                self.assertNotEqual(result.returncode, 0, case)
                self.assertIn(reason, result.stderr)
                self.assertNotIn("PASS", result.stdout)
                self.assertFalse((out / "report.json").exists())

            reject("skipped", "previous MAJOR release is required", "2.0.0")
            for case, edit in [
                ("empty", {}),
                ("outside", {"../outside": {}}),
                ("size", {"bookmarks.toml": {"size": 0, "sha256":
                          json.loads(original)["files"]["bookmarks.toml"]["sha256"]}}),
            ]:
                manifest.write_text(json.dumps(json.loads(original) | {"files": edit}))
                reject(case, "snapshot")
            manifest.write_bytes(original)
            for case, statement in [
                ("lost", "rows.pop()"),
                ("redirected", "rows[0]['uri'] = 'file:///other'"),
                ("identity", "rows[0]['bookmarkId'] = 'another'"),
                ("order", "rows[0]['bookmarkIndex'] = 1"),
                ("deleted", "config.unlink()"),
                ("rewritten", "config.write_text('')"),
            ]:
                app.write_text(body.replace("print(json.dumps(rows))",
                                            statement + "\n    print(json.dumps(rows))"))
                reject(case, "changed" if case in ("deleted", "rewritten") else "bookmarks")
            app.write_text(body.replace("    if corrupt():",
                "    (Path(os.environ['XDG_CONFIG_HOME']) / 'hics-fm/bookmarks.toml').unlink()\n"
                "    if corrupt():"))
            reject("diagnose-deleted", "configuration file changed on read")
            app.write_text(body.replace(" + VERSION)", " + VERSION + '-preview')"))
            reject("suffix", "current release failed --diagnose")
            self.assertEqual(manifest.read_bytes(), original)
            self.assertEqual((snap / "profile/bookmarks.toml").read_bytes(),
                             (profile / "bookmarks.toml").read_bytes())

    def test_snapshot_requires_at_least_one_configuration_file(self):
        with tempfile.TemporaryDirectory() as name:
            tmp = Path(name)
            profile = tmp / "hics-fm"
            profile.mkdir()
            (profile / "unrelated.txt").write_text("[]\n")
            old = tmp / "old-app"
            fake_app(old, "0.1.0")
            snap = run("snapshot", "--profile", str(profile),
                       "--output", str(tmp / "snap"), "--app", str(old))
            self.assertNotEqual(snap.returncode, 0)
            self.assertIn("expected configuration files", snap.stderr)
            (profile / "views.json").write_text("{}")
            (profile / "config.toml").symlink_to(profile / "unrelated.txt")
            linked = run("snapshot", "--profile", str(profile),
                         "--output", str(tmp / "linked"), "--app", str(old))
            self.assertNotEqual(linked.returncode, 0)
            self.assertIn("unsupported profile entry", linked.stderr)


if __name__ == "__main__":
    unittest.main(verbosity=0)
