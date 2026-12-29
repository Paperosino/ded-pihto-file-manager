"""Offline controls. No SSH, build, display, or fixture files required."""

from io import BytesIO
import hashlib
import nightly_rtl
import nightly_schedule
import json
import os
from pathlib import Path
import subprocess
import tarfile
import unittest
from unittest.mock import Mock, patch
import xml.etree.ElementTree as ET

from nightly import LOCALES, ROWS, SPEC_ROWS, check_profile, execute, expected_checks, run_guest, shard, validate_receipt, verify
from nightly import request_id, current_context, source_archive
from nightly_guest import validate_scale, main
from nightly_targets import targets
from nightly_launch import command


PORTAL = """<node><interface name="org.freedesktop.portal.FileChooser">
<method name="OpenFile"><arg type="s"/><arg direction="in" type="s"/>
<arg type="a{sv}"/><arg type="o" direction="out"/></method></interface></node>"""


def receipt(number):
    profile, kernel, scale, language = ROWS[number - 1].split()
    distro = ("hics" if profile in ("hyprland", "arm", "flatpak", "btrfs", "xfs")
              else "ubuntu" if profile.startswith("ubuntu-") else "debian" if profile == "trixie" else profile)
    system = dict(release=kernel, machine="aarch64" if number == 23 else "x86_64", desktop=profile,
                  root_fs=profile if number in (21, 22) else "ext4",
                  distro=dict(ID=distro, VERSION="24.04 LTS", VERSION_ID="25.10"))
    rtl = dict(manifest=dict(locale="ar", binary="a"*64, application="c"*64, qml={"fixture": "b"*64},
                             files={k: hashlib.sha256(b"x").hexdigest() for k in nightly_rtl.FILES}),
               reference="UNREVIEWED", data={k: "eA==" for k in nightly_rtl.FILES})
    return dict(rtl=rtl if language == "ar" else None, number=number, completed=expected_checks(number, language), system=system, qt="6.9", locale=LOCALES[language] + ".UTF-8",
                revision=current_context()[2], request=request_id(number, current_context()), platform="wayland",
                fixture_fs=system["root_fs"], hyprland="0.56.2" if profile == "hyprland" else None,
                dpr=float(scale), launch="flatpak" if number == 24 else "native")


class Compatibility(unittest.TestCase):
    def test_arabic_evidence(self):
        for number in (5, 12):
            sample = receipt(number)
            validate_receipt(number, sample)
            for name in nightly_rtl.FILES:
                with patch.dict(sample["rtl"]["data"], {name: "eQ=="}), self.assertRaises(ValueError):
                    validate_receipt(number, sample)
            del sample["rtl"]
            with self.assertRaises(ValueError):
                validate_receipt(number, sample)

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

    def test_invalid_identifiers(self):
        for agent in (True, 1.0, False):
            with self.assertRaises(ValueError):
                shard(agent)
        for number in (True, 1.0, 0, 25, -1):
            with self.assertRaises(ValueError):
                validate_receipt(number, receipt(1))

    def test_distribution(self):
        calls = []
        for agent in range(1, 5):
            report = Mock(spec=Path)
            self.assertEqual(execute(agent, report, lambda n: calls.append(n) or receipt(n)), 0)
            self.assertEqual(len(ET.fromstring(report.write_bytes.call_args.args[0])), 6)
        self.assertEqual(sorted(calls), list(range(1, 25)))
        for invalid in (0, 5):
            with self.assertRaises(ValueError):
                shard(invalid)

    def test_failures_do_not_hide_later_rows(self):
        def fake(number):
            if number == 1:
                raise subprocess.TimeoutExpired("ssh", 1)
            return {5: 77, 9: 255}.get(number, receipt(number))
        report = Mock(spec=Path)
        self.assertEqual(execute(1, report, fake), 1)
        suite = ET.fromstring(report.write_bytes.call_args.args[0])
        self.assertEqual(len(suite), 6)
        self.assertEqual(len(suite.findall("testcase/failure")), 2)
        self.assertEqual(len(suite.findall("testcase/skipped")), 1)

    def test_skip_is_incomplete(self):
        report = Mock(spec=Path)
        self.assertEqual(execute(4, report, lambda n: 77 if n == 24 else receipt(n)), 1)
        suite = ET.fromstring(report.write_bytes.call_args.args[0])
        self.assertEqual(suite.get("skipped"), "1")
        self.assertEqual(suite.get("failures"), "0")

    def suite_for(self, agent, runner):
        report = Mock(spec=Path)
        with patch.dict(os.environ, RUNNER_NAME=runner, GITHUB_RUN_ID="12",
                        GITHUB_RUN_ATTEMPT="1", GITHUB_SHA="a" * 40):
            self.assertEqual(execute(agent, report, receipt), 0)
        return ET.fromstring(report.write_bytes.call_args.args[0])

    def test_schedule(self):
        success = dict(status="completed", conclusion="success")
        run = dict(success, repository={"full_name": "org/project"}, event="schedule", id=12,
                   run_attempt=1, head_sha="a" * 40, path=".github/workflows/files-nightly.yml")
        common = dict(success, run_id=12, run_attempt=1, head_sha="a" * 40)
        steps = ["Check distribution and run six systems", "Publish per-system results"]
        jobs = [dict(common, id=i, name=f"compatibility ({i})", runner_id=100+i,
                     runner_name=f"runner-{i}", labels=["linux", "self-hosted", "files-nightly", f"agent-{i}"],
                     steps=[dict(success, name=name) for name in steps]) for i in range(1, 5)]
        jobs.append(dict(common, id=5, name="verify",
                         steps=[dict(success, name="Require all 24 systems from this workflow attempt")]))
        reports = [ET.tostring(self.suite_for(i, f"runner-{i}")) for i in range(1, 5)]

        def check():
            nightly_schedule.check("org/project", "a" * 40, run, dict(total_count=5, jobs=jobs),
                                   [BytesIO(data) for data in reports])

        check()
        for target, change in [(run, dict(event="push")), (jobs[0], dict(runner_id=102)),
                               (jobs[1], dict(run_attempt=2)), (jobs[2], dict(head_sha="b" * 40)),
                               (jobs[3]["steps"][1], dict(conclusion="skipped")), (jobs[4], dict(steps=[]))]:
            with self.subTest(change=change), patch.dict(target, change), self.assertRaises(ValueError):
                check()
        with patch.dict(jobs[0], name="compatibility (2)"), self.assertRaises(ValueError):
            check()
        with patch.dict(jobs[0], runner_name="other"), self.assertRaisesRegex(ValueError, "scheduled job"):
            check()

    def test_evidence(self):
        def check(suites, github_context=False):
            files = [BytesIO(ET.tostring(s)) for s in suites]
            for agent, stream in enumerate(files, 1):
                stream.name = f"compatibility-1-{agent}/nightly-12-1-{agent}.xml"
            verify(files, github_context=github_context)

        reports = [self.suite_for(agent, f"runner-{agent}") for agent in range(1, 5)]
        check(reports)
        for change in ({"errors": "1"}, {"hostname": "  "}, {"hostname": " 2 "}):
            with patch.dict(reports[0].attrib, change), self.assertRaises(ValueError):
                check(reports)
        first = reports[0][0]
        ambiguous = '{"platform":"xcb",' + first.get("receipt")[1:]
        with patch.dict(first.attrib, receipt=ambiguous), self.assertRaisesRegex(ValueError, "duplicate"):
            check(reports)
        # Bind all six requests to the actual spelling before testing uniqueness.
        for alias in ("runner-2", " RUNNER-2 ", "RUNNER-2", " runner-2 "):
            duplicate = self.suite_for(1, alias)
            with self.subTest(alias=alias), self.assertRaisesRegex(ValueError, "four different runners"):
                check([duplicate, *reports[1:]])
        with self.assertRaises(ValueError):
            verify([BytesIO(ET.tostring(s)) for s in reports], revision="b" * 40)
        with patch.dict(os.environ, GITHUB_RUN_ID="12", GITHUB_RUN_ATTEMPT="1", GITHUB_SHA="a" * 40):
            check(reports, True)
            with self.assertRaisesRegex(ValueError, "artifact"):
                check(reports[::-1], True)
            for key in ("GITHUB_RUN_ID", "GITHUB_RUN_ATTEMPT", "GITHUB_SHA"):
                with patch.dict(os.environ, {key: "stale"}), self.assertRaises(ValueError):
                    check(reports, True)
            with self.assertRaises(ValueError):
                check([], True)
        for incomplete in (reports[:-1], reports + reports[:1]):
            with self.assertRaises(ValueError):
                check(incomplete)
        for field in ("run", "revision", "attempt"):
            with patch.dict(reports[0].attrib, {field: "2"}), self.assertRaises(ValueError):
                check(reports)
        with patch.dict(reports[0].attrib, hostname="other-runner"), self.assertRaisesRegex(ValueError, "mismatched guest receipt"):
            check(reports)
        for suite in reports:
            for case in suite:
                changed = json.loads(case.get("receipt")) | {"revision": "b" * 40}
                with self.subTest(case=case.get("name")), patch.dict(case.attrib, receipt=json.dumps(changed)), self.assertRaises(ValueError):
                    check(reports)
        for tag in ("failure", "skipped"):
            case = reports[0][0]
            item = ET.SubElement(case, tag)
            with self.assertRaises(ValueError):
                check(reports)
            case.remove(item)
        for case, change in [(reports[3][0], {"hyprland": None}), (reports[0][5], {"fixture_fs": "ext4"}),
                             (reports[1][0], {"dpr": True}), (reports[0][0], {"number": True}),
                             (reports[1][0], {"platform": "xcb"}), (reports[1][0], {"qt": "7"}),
                             (reports[3][0], {"request": request_id(4, ("12", "0", "a" * 40))})]:
            bad = json.loads(case.get("receipt")) | change
            with self.subTest(change=change), patch.dict(case.attrib, receipt=json.dumps(bad)), self.assertRaises(ValueError):
                check(reports)
        case = reports[3][-1]
        valid = json.loads(case.get("receipt"))
        for bad in (None, receipt(1), valid | {"completed": []}, valid | {"launch": "native"},
                    valid | {"dpr": 2}, valid | {"system": {}}, valid | {"qt": "6.8"}):
            with patch.dict(case.attrib, receipt=json.dumps(bad)), self.assertRaises(ValueError):
                check(reports)
        reports[0][0].set("name", reports[0][1].get("name"))
        with self.assertRaises(ValueError):
            check(reports)

    def test_committed_sources(self):
        # Exercise the actual CI working directory and archive, without extracting it.
        revision = subprocess.check_output(["git", "rev-parse", "HEAD"], text=True).strip()
        with source_archive(revision) as archive:
            with tarfile.open(fileobj=archive.stdout, mode="r|") as tree:
                files = {member.name for member in tree if member.isfile()}
                commit = tree.pax_headers.get("comment")
            archive.stdout.read()
            self.assertEqual(archive.wait(), 0)
        self.assertEqual(commit, revision)
        self.assertTrue({"Cargo.toml", "Cargo.lock", "scripts/nightly_guest.py", "scripts/nightly.py",
                         "scripts/nightly_launch.py", "scripts/nightly_rtl.py", "scripts/nightly_targets.py",
                         "scripts/supply_scan.py", "scripts/gui-smoke.py", "scripts/batch-rename-smoke.py",
                         "scripts/visual/direction.py", "qa/portal/package-test.sh"} <= files)
        self.assertFalse(any(name.startswith((".github/", "hics-files/")) for name in files))

    @patch.dict(os.environ, GITHUB_SHA="a" * 40)
    def test_transport(self):
        with patch("subprocess.Popen") as archive, patch("subprocess.run") as ssh:
            process = archive.return_value.__enter__.return_value
            process.wait.return_value = 0
            ssh.return_value = subprocess.CompletedProcess([], 0, json.dumps(receipt(4)).encode())
            self.assertEqual(run_guest(4), receipt(4))
            self.assertIn("files-04", ssh.call_args.args[0])
            command = ssh.call_args.args[0][-1]
            self.assertIn("git get-tar-commit-id < source.tar", command)
            self.assertLess(command.index('test "$NIGHTLY_REVISION" = "' + "a"*40 + '"'),
                            command.index("tar -xf source.tar"))
            self.assertIn("export NIGHTLY_REQUEST=" + request_id(4, current_context()), ssh.call_args.args[0][-1])
            self.assertEqual(archive.call_args.args[0][-3:], ["a" * 40, "--", "."])
            with patch.dict(os.environ, GITHUB_SHA="b" * 40):
                run_guest(4)
                self.assertEqual(archive.call_args.args[0][-3], "b" * 40)
            with patch.dict(os.environ, GITHUB_SHA="HEAD; injected"), self.assertRaises(ValueError):
                run_guest(4)
            self.assertIs(ssh.call_args.kwargs["stdin"], process.stdout)
            self.assertEqual(ssh.call_args.kwargs["stdout"], subprocess.PIPE)
            for raw in (b"", b"{", b"login banner\n{}", b'{"revision":"old","revision":"new"}', b'{"system":{"a":1,"a":2}}'):
                ssh.return_value.stdout = raw
                with self.assertRaises(ValueError):
                    run_guest(4)
            ssh.return_value.returncode = 77
            self.assertEqual(run_guest(4), 77)
            process.wait.return_value = 1
            with self.assertRaises(RuntimeError):
                run_guest(4)

    def test_missing_receipt(self):
        report = Mock(spec=Path)
        self.assertEqual(execute(1, report, lambda n: 0 if n == 1 else receipt(n)), 1)
        suite = ET.fromstring(report.write_bytes.call_args.args[0])
        self.assertEqual(suite.get("failures"), "1")
        self.assertEqual(len(suite), 6)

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
        with patch.dict(os.environ, CARGO_TARGET_DIR="/fake-target", NIGHTLY_REVISION=current_context()[2],
                NIGHTLY_REQUEST=request_id(24, current_context())), \
                patch("nightly_guest.output", side_effect=[session, "6.18", "x86_64", "ext4", "6.9"]), \
                patch("platform.freedesktop_os_release", return_value={"ID": "hics", "PRETTY_NAME": "HICS"}), \
                patch("locale.setlocale"), patch("os.access", return_value=True), \
                patch.object(Path, "is_socket", return_value=True), patch.object(Path, "is_file", return_value=True), \
                patch.object(Path, "mkdir"), patch.object(Path, "write_bytes"), patch.object(Path, "chmod"), patch.object(Path, "write_text") as saved, \
                patch("subprocess.run") as run:
            run.return_value.stdout = "focused border 2 DPR 1"
            self.assertEqual(main(24), 0)
            validate_receipt(24, json.loads(saved.call_args.args[0]))
            calls = [list(map(str, call.args[0])) for call in run.call_args_list]
            self.assertIn("package-test.sh", calls[1][1])
            self.assertEqual(calls[1][-1], "nightly")
            self.assertIn("scripts/batch-rename-smoke.py", calls[5])
            self.assertIn("search", calls[5])
            self.assertTrue(all(run.call_args_list[i].kwargs["check"] for i in (0, 1, 5)))
            self.assertEqual(run.return_value.check_returncode.call_count, 5)
            focus = run.call_args_list[6].kwargs["env"]
            self.assertEqual(focus["HICS_FM_SMOKE_ROW_FOCUS"], "1")
            self.assertNotEqual(focus.get("HICS_FM_SMOKE_VERBOSE"), "1")
            for call, flag in zip(run.call_args_list[2:5], ("TEST_NAVIGATION", "SMOKE_COPY_JOB", "SMOKE_TRASH")):
                self.assertIn("NIGHTLY_FLATPAK", call.kwargs["env"])
                self.assertEqual(call.kwargs["env"]["HICS_FM_" + flag], "1")

    def test_all_target_routes(self):
        def answer(argv, **kwargs):
            if argv[0] == "cli":
                return Mock(stdout=json.dumps([dict(name=n) for n in names]))
            if argv[0] == "gdbus":
                self.assertIn("--xml", argv)
            return Mock(stdout={"gdbus": PORTAL, "gsettings": "'Adwaita'\n",
                                "kioclient6": "KIO fixture"}.get(argv[0], ""))

        with patch("subprocess.run", side_effect=answer), patch.object(Path, "mkdir"), \
                patch.object(Path, "write_text"), patch.object(Path, "read_text", return_value="KIO fixture"):
            for number, row in enumerate(ROWS, 1):
                language = row.split()[-1]
                names = ["東京.txt", "かな.txt", "カナ.txt"] if language == "ja" else ["i", "İ", "I", "ı"]
                completed = []

                def smoke(flag, value="1"):
                    completed.append(flag.removeprefix("HICS_FM_"))

                with self.subTest(number=number):
                    targets(number, language, "cli", "app", Path("/fixtures"), smoke, completed)
                    self.assertEqual(completed, expected_checks(number, language)[5:])

    def test_target_failures(self):
        with patch("subprocess.run") as run, patch.object(Path, "mkdir"), patch.object(Path, "write_text"), patch.object(Path, "read_text", return_value="KIO fixture"):
            for number, language, response in ((6, "ja", "[]"), (7, "tr", '[{"name":"i"}]'),
                                               (17, "en", "''"), (17, "en", "false"), (17, "en", ""),
                                               (18, "ru", "<node/>"), (18, "ru", "org.freedesktop.portal.FileChooser"),
                                               (18, "ru", PORTAL.replace("FileChooser", "FileChooserExtra")),
                                               (18, "ru", PORTAL.replace("OpenFile", "SaveFile")),
                                               (18, "ru", PORTAL.replace("a{sv}", "s")),
                                               (18, "ru", PORTAL.replace("out", "in")),
                                               (19, "en", "wrong bytes")):
                run.return_value.stdout = response
                with self.subTest(number=number), self.assertRaises(RuntimeError):
                    targets(number, language, "cli", "app", Path("/fixtures"), Mock(), [])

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
