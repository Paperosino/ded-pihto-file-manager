"""Offline regression fixtures, without recording or launching a benchmark."""
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import copy_profiles as profiles


class CopyProfiles(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        for executable in profiles.PROGRAMS.values():
            path = self.root / executable
            path.parent.mkdir()
            path.write_bytes(b"fixture")
        self.report = profiles.chapter_flames.load_report(profiles.chapter_ci.REPORT)
        self.sample = (profiles.ROOT / "docs/implementation/benchmarks/chapter-four/batch.json").read_bytes()
        self.sha = self.report["profile"]["sha"]
        self.frames = b"fixture;hics_fm_backend_local::copy::execute 5\n"

    def replay(self, command, **options):
        self.assertTrue(options["check"])
        log = options["stdout"]
        if command[:2] == ["perf", "record"]:
            self.assertIn("cpu-clock:u", command)
            self.assertNotIn("-a", command)
            target = command[command.index("--") + 1:]
            if target[-1] == "many-small":
                self.assertEqual(target, [self.root / "release/hics-fm-testkit", "verify", "many-small"])
                log.write(self.sample)
            else:
                self.assertEqual(target[-2], self.root / "debug/hics-fm-app")
                target[-1].mkdir()
                data = dict(environment=dict(sha=self.sha, dirty=False), case=profiles.copy_perf.CASE,
                            samples=[dict(wall_ms=30, snapshots=2, snapshot_ns=[1, 2000])] * 3)
                (target[-1] / "f01.json").write_text(json.dumps(data))
        elif command[:2] == ["perf", "script"]:
            log.write(b"fixture")
        elif command[0] == "stackcollapse-perf.pl":
            log.write(b"cp;unrelated 10\n" + self.frames)
        else:
            self.assertEqual(command[:2], ["flamegraph.pl", "--title"])
            self.assertEqual(command[-1].read_bytes(), self.frames)
            log.write(f'<svg xmlns="http://www.w3.org/2000/svg"><text id="title">{command[2]}</text>'
                      '<g id="frames"><g><title>work (5 samples, 100.0%)</title>'
                      '<rect width="100"/></g></g></svg>'.encode())

    def collect(self, route):
        with patch.object(profiles.chapter_ci, "environment", return_value=self.report["profile"]), \
                patch.object(profiles.subprocess, "run", side_effect=self.replay):
            return profiles.profile(self.report, route, self.root, self.root, self.root)

    def test_routes(self):
        for route in profiles.PROGRAMS:
            result = self.collect(route)
            self.assertEqual(result["sha256"], profiles.digest(self.root / result["file"]))
            with self.assertRaises(FileExistsError):
                self.collect(route)
        self.assertFalse(list(self.root.glob("copy-profile-*")))

    def test_failed_probe_keeps_no_profile(self):
        self.frames = b""
        with self.assertRaisesRegex(ValueError, "no resolved"):
            self.collect("f5")
        self.sha = "0" * 40
        with self.assertRaisesRegex(ValueError, "revision"):
            self.collect("f5")
        self.sample = b"{}"
        with self.assertRaises(KeyError):
            self.collect("many-small")
        self.assertFalse(list(self.root.glob("*.svg")))
        self.assertFalse(list(self.root.glob("copy-profile-*")))

    def test_wrong_host(self):
        with patch.object(profiles.chapter_ci, "environment", return_value={}):
            with self.assertRaisesRegex(ValueError, "environment"):
                profiles.candidate(self.report["profile"], self.root)


if __name__ == "__main__":
    unittest.main()
