"""Positive and adversarial checks for the future MAJOR profile migration gate."""
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
SCRIPT = ROOT / "scripts/config-migration.py"


def fake_app(path: Path, version: str, drop_bookmark: bool = False) -> None:
    path.write_text(
        "#!/usr/bin/env python3\n"
        "import json, os, sys, tomllib\n"
        "from pathlib import Path\n"
        f"VERSION = {version!r}; DROP = {drop_bookmark!r}\n"
        "if sys.argv[1:] == ['--diagnose']:\n"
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
        "            rows.append({'label': row['label'], 'uri': row['uri']})\n"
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
            fake_app(new, "2.0.0")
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
            # A future 2.0 release reads the 0.1 profile and preserves its files.
            ok = run("verify", "--snapshot", str(tmp / "snap"),
                     "--output", str(tmp / "out1"), "--app", str(new),
                     "--current-version", "2.0.0")
            self.assertEqual(ok.returncode, 0, ok.stderr)
            report = json.loads((tmp / "out1/report.json").read_text())
            self.assertEqual(report["previous_version"], "0.1.0")
            self.assertEqual(report["current_version"], "2.0.0")
            self.assertTrue(report["checks"]["files_unchanged_on_read"])
            self.assertEqual(report["checks"]["bookmarks"], 1)
            # Tampered snapshot file is rejected.
            (tmp / "snap/profile/views.json").write_text("{}\n")
            tampered = run("verify", "--snapshot", str(tmp / "snap"),
                           "--output", str(tmp / "out2"), "--app", str(new),
                           "--current-version", "2.0.0")
            self.assertNotEqual(tampered.returncode, 0)
            self.assertIn("snapshot file changed", tampered.stderr)
            # Same MAJOR snapshot is not a previous MAJOR release.
            (tmp / "snap/profile/views.json").write_text(
                '{"version":1,"_future":1.00,"views":{"file:///a":{"zoom":2}}}\n')
            fake_app(new, "2.0.0")
            snap2 = run("snapshot", "--profile", str(profile),
                        "--output", str(tmp / "snap2"), "--app", str(new))
            self.assertEqual(snap2.returncode, 0, snap2.stderr)
            same = run("verify", "--snapshot", str(tmp / "snap2"),
                       "--output", str(tmp / "out3"), "--app", str(new),
                       "--current-version", "2.0.0")
            self.assertNotEqual(same.returncode, 0)
            self.assertIn("previous MAJOR release is required", same.stderr)
            # A bookmark missing from the projection fails verification.
            fake_app(new, "2.0.0", drop_bookmark=True)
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
                          "--current-version", "2.0.0")
            self.assertNotEqual(missing.returncode, 0)
            self.assertIn("bookmarks missing from places projection", missing.stderr)


if __name__ == "__main__":
    unittest.main(verbosity=0)
