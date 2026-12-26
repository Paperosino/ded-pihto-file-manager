"""Offline controls. No SSH, build, display, or fixture files required."""

from io import BytesIO
import os
from pathlib import Path
import subprocess
import unittest
from unittest.mock import Mock, patch
import xml.etree.ElementTree as ET

from nightly import ROWS, SPEC_ROWS, execute, shard, verify
from nightly_guest import check_profile, validate_scale, main
from nightly_targets import targets
from nightly_launch import command


class Compatibility(unittest.TestCase):
    def test_table(self):
        spec = Path(__file__).resolve().parents[1] / "docs/spec/22-testing-qa.md"
        section = spec.read_text().split("## 13. Матрица совместимости")[1].split("## 14. CI")[0]
        rows = [line.split("|") for line in section.splitlines()
                if line.startswith("| ") and line.split("|")[1].strip().isdigit()]
        self.assertEqual(len(rows), 24)
        profiles = ("hics hics hics hyprland hics hics hics fedora fedora ubuntu-lts "
                    "ubuntu-new sway debian trixie arch opensuse-tumbleweed gnome gnome "
                    "kde kde btrfs xfs arm flatpak").split()
        for number, row in enumerate(rows, 1):
            self.assertEqual(int(row[1]), number)
            self.assertEqual(row[4].strip(), "Wayland")
            self.assertEqual(ROWS[number - 1].split(),
                             [profiles[number - 1], "6.18", row[5].strip(), row[6].strip()])
            self.assertEqual(SPEC_ROWS[number - 1].split(),
                             [profiles[number - 1], row[3].strip(), row[5].strip(), row[6].strip()])

    def test_distribution(self):
        calls = []
        for agent in range(1, 5):
            report = Mock(spec=Path)
            self.assertEqual(execute(agent, report, calls.append), 0)
            self.assertEqual(len(ET.fromstring(report.write_bytes.call_args.args[0])), 6)
        self.assertEqual(sorted(calls), list(range(1, 25)))
        for invalid in (0, 5):
            with self.assertRaises(ValueError):
                shard(invalid)

    def test_failures_do_not_hide_later_rows(self):
        def fake(number):
            if number == 1:
                raise subprocess.TimeoutExpired("ssh", 1)
            return {5: 77, 9: 255}.get(number, 0)
        report = Mock(spec=Path)
        self.assertEqual(execute(1, report, fake), 1)
        suite = ET.fromstring(report.write_bytes.call_args.args[0])
        self.assertEqual(len(suite), 6)
        self.assertEqual(len(suite.findall("testcase/failure")), 2)
        self.assertEqual(len(suite.findall("testcase/skipped")), 1)

    def test_skip_is_incomplete(self):
        report = Mock(spec=Path)
        self.assertEqual(execute(4, report, lambda n: 77 if n == 24 else 0), 1)
        suite = ET.fromstring(report.write_bytes.call_args.args[0])
        self.assertEqual(suite.get("skipped"), "1")
        self.assertEqual(suite.get("failures"), "0")

    def test_evidence(self):
        reports = []
        for agent in range(1, 5):
            report = Mock(spec=Path)
            with patch.dict(os.environ, RUNNER_NAME=str(agent), GITHUB_RUN_ID="12",
                            GITHUB_RUN_ATTEMPT="1", GITHUB_SHA="candidate"):
                self.assertEqual(execute(agent, report, lambda n: 0), 0)
            reports.append(ET.fromstring(report.write_bytes.call_args.args[0]))

        def check(suites, github_context=False):
            verify((BytesIO(ET.tostring(s)) for s in suites), github_context=github_context)

        check(reports)
        with patch.dict(os.environ, GITHUB_RUN_ID="12", GITHUB_RUN_ATTEMPT="1", GITHUB_SHA="candidate"):
            check(reports, True)
            for key in ("GITHUB_RUN_ID", "GITHUB_RUN_ATTEMPT", "GITHUB_SHA"):
                with patch.dict(os.environ, {key: "stale"}), self.assertRaises(ValueError):
                    check(reports, True)
            with self.assertRaises(ValueError):
                check([], True)
        for incomplete in (reports[:-1], reports + reports[:1]):
            with self.assertRaises(ValueError):
                check(incomplete)
        for field in ("hostname", "run", "revision", "attempt"):
            with patch.dict(reports[0].attrib, {field: "2"}), self.assertRaises(ValueError):
                check(reports)
        for tag in ("failure", "skipped"):
            case = reports[0][0]
            item = ET.SubElement(case, tag)
            with self.assertRaises(ValueError):
                check(reports)
            case.remove(item)
        reports[0][0].set("name", reports[0][1].get("name"))
        with self.assertRaises(ValueError):
            check(reports)

    def test_scale(self):
        validate_scale("focused border 2 DPR 1.25", "1.25")
        for log in ("", "focused border 2 DPR 1", "focused border 2 DPR 1.25" * 2):
            with self.assertRaises(RuntimeError):
                validate_scale(log, "1.25")

    def test_launch(self):
        root = "/var/tmp/dpfm/tmp/nightly.test"
        env = dict(NIGHTLY_APP="native", NIGHTLY_LANGUAGE="ja", NIGHTLY_LOCALE="ja_JP.UTF-8",
                   HICS_FM_UI_LANGUAGE="en", QT_QPA_PLATFORM="offscreen")
        self.assertEqual(command(env, ["--smoke-test"]), ["native", "--smoke-test"])
        self.assertNotIn("HICS_FM_UI_LANGUAGE", env)
        self.assertEqual((env["LANG"], env["QT_QPA_PLATFORM"]), ("ja_JP.UTF-8", "wayland"))
        env.update(NIGHTLY_FLATPAK=root + "/flatpak", NIGHTLY_RUNTIME="/run/user/5",
                   WAYLAND_DISPLAY="/run/user/5/wayland-1", NIGHTLY_BUS="session",
                   HOME=root + "/fixtures/one/home", HICS_FM_SMOKE_OUTPUT=root + "/fixtures/frame")
        with self.assertRaises(ValueError):
            command(env | {"HOME": "/outside"}, [])
        args = command(env, ["--smoke-test"])
        self.assertEqual(args[:3], ["flatpak", "run", "--user"])
        self.assertEqual(args[-2:], ["/app/bin/hics-fm-app", "--smoke-test"])
        self.assertIn("HOME=" + root + "/fixtures/one/home", args)
        self.assertEqual(env["WAYLAND_DISPLAY"], "wayland-1")

    def test_guest_routes(self):
        session = "XDG_RUNTIME_DIR=/run/user/5\nWAYLAND_DISPLAY=wayland-1\nDBUS_SESSION_BUS_ADDRESS=bus"
        with patch.dict(os.environ, CARGO_TARGET_DIR="/fake-target"), \
                patch("nightly_guest.output", side_effect=[session, "6.18", "x86_64", "ext4", "6.9"]), \
                patch("platform.freedesktop_os_release", return_value={"ID": "hics", "PRETTY_NAME": "HICS"}), \
                patch("locale.setlocale"), patch("os.access", return_value=True), \
                patch.object(Path, "is_socket", return_value=True), patch.object(Path, "is_file", return_value=True), \
                patch.object(Path, "mkdir"), patch.object(Path, "write_bytes"), patch.object(Path, "chmod"), \
                patch("subprocess.run") as run:
            run.return_value.stdout = "focused border 2 DPR 1"
            self.assertEqual(main(24), 0)
            calls = [list(map(str, call.args[0])) for call in run.call_args_list]
            self.assertIn("package-test.sh", calls[1][1])
            self.assertEqual(calls[1][-1], "nightly")
            self.assertIn("scripts/batch-rename-smoke.py", calls[5])
            self.assertIn("search", calls[5])
            self.assertTrue(all(run.call_args_list[i].kwargs["check"] for i in (0, 1, 5)))
            self.assertEqual(run.return_value.check_returncode.call_count, 5)
            for call, flag in zip(run.call_args_list[2:5], ("TEST_NAVIGATION", "SMOKE_COPY_JOB", "SMOKE_TRASH")):
                self.assertIn("NIGHTLY_FLATPAK", call.kwargs["env"])
                self.assertEqual(call.kwargs["env"]["HICS_FM_" + flag], "1")

    def test_target_failures(self):
        with patch("subprocess.run") as run, patch.object(Path, "mkdir"), patch.object(Path, "write_text"), patch.object(Path, "read_text", return_value="KIO fixture"):
            for number, language, response in ((6, "ja", "[]"), (7, "tr", '[{"name":"i"}]'),
                                               (18, "ru", "<node/>"), (19, "en", "wrong bytes")):
                run.return_value.stdout = response
                with self.subTest(number=number), self.assertRaises(RuntimeError):
                    targets(number, language, "cli", "app", Path("/fixtures"), Mock())

    def test_guest_mismatch(self):
        guest = dict(profile="btrfs", kernel="6.18", release="6.18.1", machine="x86_64",
                     distro={"ID": "hics"}, desktop="HICS", root_fs="btrfs")
        check_profile(**guest)
        for change in (dict(release="6.6.1"), dict(release="6.17.99"), dict(machine="aarch64"), dict(root_fs="xfs"),
                       dict(distro={"ID": "debian"}), dict(profile="gnome"),
                       dict(profile="ubuntu-new", distro={"ID": "ubuntu", "VERSION_ID": "25.04"})):
            with self.subTest(change=change), self.assertRaises(RuntimeError):
                check_profile(**(guest | change))


if __name__ == "__main__":
    unittest.main()
