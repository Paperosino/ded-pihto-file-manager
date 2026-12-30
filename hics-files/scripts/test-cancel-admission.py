"""Offline negative controls for the proposed cancellation receipt rules. No jobs run."""
from pathlib import Path
import json
import runpy
import sys
import unittest

import acceptance
import acceptance_contract as contract
import cancel_admission as profile

ROOT = Path(__file__).resolve().parents[1]
ROUTES = runpy.run_path(str(ROOT / "scripts/check-cancellation-routes.py"))
ENG = "REQ-ENG-065"
UX = "REQ-UX-003"


def frame_log():
    result = ["UX003 alternate en " + "a" * 64]
    for name, modes in (("listing-cancel", (1,2,3,4,6,7,8,9,11,12,13,14,21,22,23,24)), ("mounted-cancel", "125"), ("trash-cancel", "12")):
        result.extend(f"UX003 {name}/{mode} 175000000 200000000" for mode in modes)
    return result


class Admission(unittest.TestCase):
    def test_batch_and_extract_proof(self):
        extract = []
        for flag, mode in enumerate(("normal", "reduced")):
            extract += [
                f"extract-{mode} UX003 archive extract ready_ns=1 frame_ns=200000000",
                f"extract-{mode} HOLD archive extract after_sync_ns=200000001 reduced={flag}",
                f"extract-{mode} PASS archive extract sync-held UI-stop unpublished undo-bytes",
            ]
        extract.append("PASS extract-progress 2/2 real-sync cancelled before publication")
        batch = ["UX003 batch-apply button ready_ns=1 frame_ns=200000000",
                 "PASS batch apply button staged=1 restored=1 published=0"]
        mount = ["UX003 mount keyboard ready_ns=1 frame_ns=200000000",
                 "PASS keyboard mount denied retry busy unmount eject and private bus trace"]
        browse = ["UX003 archive-open escape ready_ns=1 frame_ns=200000000",
                  "PASS archive open held cancelled back retry inside.txt"]
        transfer = ["UX003 davs transfer ready_ns=1 frame_ns=200000000",
                    "PASS UX003 network davs transfer cancelled unpublished"]
        for stage, lines in (("script:network-transfer", transfer), ("script:archive-open", browse), ("script:extract-progress", extract), ("script:batch-cancel", batch),
                             ("script:mount-keyboard", mount)):
            self.assertIn(stage, contract.plan(UX, {"criteria": []}, [])["stages"])
            text = "\n".join(lines)
            acceptance.audit_script(stage, text)
            for line in lines:
                for replacement in ("", line + "\n" + line):
                    with self.assertRaises(ValueError):
                        acceptance.audit_script(stage, text.replace(line, replacement, 1))
            with self.assertRaises(ValueError):
                acceptance.audit_script(stage, text.replace("frame_ns=200000000", "frame_ns=200000001"))

    def test_namespace_cancellation(self):
        stage = "script:namespace-cancel"
        self.assertIn(stage, contract.plan(UX, {"criteria": []}, [])["stages"])
        lines = []
        for route in ("mkdir", "create", "rename"):
            for mode in ("button", "escape"):
                lines += [f"UX003 {route} {mode} ready_ns=99 frame_ns=200000000",
                          f"PASS namespace {route} {mode} held cancel retry"]
        text = "\n".join(lines)
        acceptance.audit_script(stage, text)
        for prefix in (lines[0], lines[-1], "held cancel retry", "ready_ns=99", "frame_ns=200000000"):
            for replacement in ("", "invalid-" + prefix):
                with self.assertRaises(ValueError):
                    acceptance.audit_script(stage, text.replace(prefix, replacement, 1))

        for invalid in ("ready_ns=0 frame_ns=1", "ready_ns=2 frame_ns=1",
                        "ready_ns=99 frame_ns=200000001"):
            with self.assertRaises(ValueError):
                acceptance.audit_script(stage, text.replace("ready_ns=99 frame_ns=200000000", invalid, 1))

    def test_preview_requires_control_and_both_interruption_routes(self):
        stage = "script:quickview-progress"
        self.assertIn(stage, contract.plan(UX, {"criteria": []}, [])["stages"])
        lines = []
        for mode in ("control", "escape", "mouse"):
            control = mode == "control"
            eof = 1350000000 if control else 350000000
            lines += [f"UX003 QuickView {mode} ready_ns=100 frame_ns=200",
                      f"REAPED /proc/12 elapsed_ns={eof+1}"]
            if not control:
                lines.append("SUCCESSOR blue_ns=360000000 final_ns=1500000000")
            lines += [f"WORKER held_ns=100000000 action_ns=320000000 eof_ns={eof} released={int(control)}",
                      f"PASS QuickView {mode}"]
        lines.append("PASS UX003 QuickView control escape mouse worker-exit next-frame")
        acceptance.audit_script(stage, "\n".join(lines))
        for i, line in enumerate(lines):
            for replacement in ([], [line, line]):
                with self.assertRaises(ValueError):
                    acceptance.audit_script(stage, "\n".join(lines[:i] + replacement + lines[i+1:]))

    def test_progress_transcripts(self):
        def check(stage, lines):
            text = "\n".join(lines)
            acceptance.audit_script(stage, text)
            for i, line in enumerate(lines):
                for replacement in ([], [line, line], [line+"!"]):
                    with self.subTest(stage=stage, line=line), self.assertRaises(ValueError):
                        acceptance.audit_script(stage, "\n".join(lines[:i]+replacement+lines[i+1:]))
            for invalid in ("0", "200000001"):
                with self.assertRaises(ValueError):
                    acceptance.audit_script(stage, text.replace("frame_ns=200000000", "frame_ns="+invalid))

        stamp = " ready_ns=1 frame_ns=200000000"
        for mode, outcome in (("button", "disconnected"), ("escape", "late-attempt")):
            check("script:network-connect-"+mode, ["UX003 davs "+mode+stamp, "UX003 davs retry"+stamp,
                                                  f"PASS UX003 network davs {mode} {outcome} retry"])
        check("script:report-operations", [f"PASS report cancellation {mode}"+stamp+" held_ns=200000001 retry=1"
                                           for mode in ("search", "page", "export")])
        for variant in ("normal", "reduced"):
            key = "script:mime-"+variant
            event = "PASS UX-003 MIME progress_ns=200000000 cancel stale-rejected sibling-crc32c retry-png"
            control = "PASS: properties Detect type used content magic for extensionless hdr"
            acceptance.audit_script(key, event+"\n"+control)
            for bad in (event, control, event+"\n"+event+"\n"+control,
                        event.replace("200000000", "200000001")+"\n"+control):
                with self.assertRaises(ValueError):
                    acceptance.audit_script(key, bad)
        search = []
        for mode in ("button", "escape"):
            search.extend([f"HELD search {mode} pid=123 held_ns=200000001", f"UX003 search {mode}"+stamp,
                           f"CANCEL search {mode} eof reaped cleared", f"RETRY search {mode} oldhit.txt",
                           f"REPLACE search {mode} freshhit.txt publications=1",
                           f"PASS search-cancel {mode} worker-eof retry stale-reply"])
        check("script:search-cancel-frame", search+["PASS UX003 search button escape frame retry stale-reply"])
        places = []
        for op in ("import", "pin", "editor", "section"):
            for route in ("button", "escape"):
                places.extend([f"UX003 places-{op} {route}"+stamp,
                               f"PASS places {op} {route} held_ns=200000001 stages=2 cancel and retry"])
        check("script:places-progress", places+["PASS UX003 places-progress 8/8"])
        settings = []
        for mode in ("setting", "save", "remove", "compare"):
            settings.extend([f"HELD settings {mode} duration_ns=200000001", "UX003 settings "+mode+stamp,
                             f"PASS settings {mode} cancel and retry"])
        check("script:settings-stop", settings)
        archive = []
        for mode in ("tar", "aes", "add-tar", "add-zip"):
            for flag, variant in enumerate(("normal", "reduced")):
                prefix = mode+"-"+variant
                archive.extend([f"{prefix} UX003 archive {mode}"+stamp,
                                f"{prefix} HOLD archive {mode} after_sync_ns=200000001 reduced={flag}",
                                f"{prefix} PASS archive {mode} sync-held UI-stop status=3 unpublished part-removed"])
        check("script:archive-progress", archive+["PASS archive-progress 8/8 real-sync cancelled before publication"])

    def test_driver_and_stages(self):
        out = Path("out")
        app = Path("debug/hics-fm-app")
        new = profile.commands(out, app, [], "development")
        self.assertEqual(new.keys(), profile.STAGES)
        central = acceptance.commands(out, app, [], "development", "base")
        for stage in new.keys() & central.keys():
            self.assertEqual(new[stage], central[stage], stage)
        self.assertFalse(profile.mandatory("REQ-VFS-105"))
        self.assertFalse(profile.mandatory("REQ-KBD-001"))
        cases = runpy.run_path(str(ROOT / "scripts/visual/run.py"))["CASES"]
        for key in (ENG, UX):
            matrix = json.loads((ROUTES["DOCS"] / f"audits/criteria/{key}.json").read_text())
            current = contract.plan(key, {"criteria": []}, [])
            floor = profile.mandatory(key) | set(current["stages"]) | {"gui:" + c for c in current["cases"]}
            for item in matrix["criteria"]:
                self.assertFalse(set(item.get("probes", [])) - floor, item["condition"])
            for probe in profile.mandatory(key):
                self.assertRegex(probe, "^(" + contract.PROBE.pattern + ")$")
                if probe.startswith("gui:"):
                    self.assertIn(probe[4:], cases)
                elif probe.startswith("script:"):
                    self.assertIn(probe, central.keys() | new.keys())
                else:
                    _, package, test = probe.split(":", 2)
                    self.assertIn(test.split("::")[-1], ROUTES["rust_tests"](package.removeprefix("hics-fm-")))
        self.assertIn("create_file", new["script:cancel-create-file"])
        self.assertIn("mkdir_checked", new["script:cancel-mkdir"])
        self.assertIn("network-acceptance", new["script:cancel-connect"])
        self.assertIn("review", new["script:review-cancel"])
        self.assertNotIn("review", new["script:report-cancel"])
        for guest, mode in (("nfs", 0), ("mtp", 1)):
            cmd = new["script:cancel-" + guest]
            self.assertIn(f"HICS_NATIVE_ONLY={mode}", cmd)
            self.assertIn("scripts/test-mounted-network.sh", cmd)
        self.assertIn("en", new["script:ux-cancel-frames"])
        self.assertIn("ru", profile.commands(out, app, ["OWNER"], "development")["script:ux-cancel-frames"])

    def test_inventory_includes_all_worker_leaves(self):
        rows = ROUTES["routes"](ROUTES["AUDIT"].read_text())
        wanted = {p for *_, probes in rows.values() for p in probes if ":" in p}
        floor = set(ROUTES["stages"](ENG)) | profile.mandatory(ENG)
        found = {s.split(":")[1].removeprefix("hics-fm-") + ":" + s.split(":")[-1]
                 for s in floor if s.startswith("rust:")}
        for package, stage in (("backend-local", "cancel-copy-window"),
                               ("backend-local", "cancel-io"), ("storage", "cancel-connect"),
                               ("ops", "cancel-mkdir"), ("ops", "cancel-create-file")):
            key = "script:" + stage
            self.assertIn(key, floor)
            found.update(package + ":" + t.split("::")[-1] for t in profile.SPECIAL_TESTS[key])
        self.assertIn("script:cancel-search", floor)
        found.add("search:cancel_disk_walk")
        self.assertFalse(wanted - found, sorted(wanted - found))

    def test_every_external_probe_has_its_specific_modes(self):
        grouped = {
            "qa/report-cancel/probe.cpp": {"report-cancel", "review-cancel"},
            "qa/report-cancel/run.sh": {"report-cancel", "review-cancel"},
            "qa/restore-progress/run.sh": {"restore-progress"},
            "qa/permissions-progress/run.sh": {"permissions-progress"},
            "qa/cancel-routes/run.py": {"cancel-peers"},
            "crates/hics-fm-qt/examples/cancel_routes.rs": {"cancel-peers"},
            "crates/hics-fm-storage/examples/cancel_routes.rs": {"cancel-peers"},
            "crates/hics-fm-storage/examples/mount_acceptance.rs": {"cancel-nfs", "cancel-mtp"},
            "crates/hics-fm-backend-local/examples/nfs_copy.rs": {"cancel-nfs"},
            "crates/hics-fm-storage/examples/sftp_acceptance.rs": {"cancel-sftp"},
            "scripts/test-mounted-network.sh": {"cancel-nfs", "cancel-mtp"},
            "scripts/test-ownership-guest.sh": {"ownership-kvm-policy"},
            "scripts/test-search-cancel.py": {"cancel-search"},
            "scripts/batch-rename-smoke.py": {"cancel-pressure", "cancel-recent", "cancel-s3"},
            "scripts/s3_fixture.py": {"cancel-s3"},
            "scripts/storage_fixture.py": {"cancel-pressure"},
            "qa/listing-cancel/run.sh": {"listing-cancel", "mounted-cancel"},
        }
        rows = ROUTES["routes"](ROUTES["AUDIT"].read_text())
        paths = {p for *_, probes in rows.values() for p in probes if ":" not in p}
        for key in (ENG, UX):
            floor = set(ROUTES["stages"](key)) | profile.mandatory(key)
            for path in paths:
                expected = ({"script:" + mode for mode in grouped[path]} if path in grouped
                            else {ROUTES["probe_key"](path)})
                self.assertFalse(expected - floor, (key, path, expected - floor))

    def test_new_stages_have_no_empty_fallback(self):
        for stage in profile.STAGES | {"script:unknown-cancel"}:
            for log in ("", "PASS", "PASS listing cancellation mode 1"):
                with self.subTest(stage=stage, log=log), self.assertRaises(ValueError):
                    profile.audit(stage, log)

    def test_every_marker_required_once(self):
        for stage, markers in profile.MARKERS.items():
            if stage in ("script:cancel-nfs", "script:cancel-sftp", "script:cancel-search"):
                continue
            if stage == "script:review-cancel":
                markers = ("UX003 review escape ready_ns=1 frame_ns=200000000", *markers)
            if stage.endswith("-progress"):
                route = stage.split(":")[1].removesuffix("-progress")
                actions = (("button", "escape") if route in ("templates", "recent")
                           else tuple(marker.split()[-1] for marker in markers))
                traces = tuple(f"UX003 {route} {action} ready_ns=120000000 frame_ns=200000000"
                               for action in actions)
                markers = (*markers, *traces)
            profile.audit(stage, "\n".join(markers))
            for index, marker in enumerate(markers):
                for replacement in ("", "FAIL " + marker, marker + "0", marker + "\n" + marker):
                    broken = [*markers[:index], replacement, *markers[index + 1:]]
                    with self.subTest(stage=stage, marker=marker), self.assertRaises(ValueError):
                        profile.audit(stage, "\n".join(broken))

    def test_progress_deadlines(self):
        stage = "script:templates-progress"
        self.assertIn(stage, contract.plan(UX, {"criteria": []}, [])["stages"])
        self.assertNotIn(stage, contract.plan(ENG, {"criteria": []}, [])["stages"])
        for route, actions in (("templates", ("button", "escape")),
                               ("recent", ("button", "escape")),
                               ("restore", ("button", "escape")),
                               ("permissions", ("mode", "acl", "acl-escape"))):
            stage = f"script:{route}-progress"
            markers = list(profile.MARKERS[stage])
            traces = [f"UX003 {route} {action} ready_ns=125000000 frame_ns=200000000" for action in actions]
            acceptance.audit_script(stage, "\n".join(markers + traces))
            with self.assertRaises(ValueError):
                acceptance.audit_script(stage, "\n".join(markers))
            for index, trace in enumerate(traces):
                for bad in (trace.replace("200000000", "200000001"), trace.replace("200000000", "124999999"),
                            trace.replace("125000000", "0"), trace.replace("200000000", "nan"),
                            trace.replace(route, "report"), traces[index - 1]):
                    rows = markers + traces[:index] + [bad] + traces[index + 1:]
                    with self.subTest(stage=stage, bad=bad), self.assertRaises(ValueError):
                        acceptance.audit_script(stage, "\n".join(rows))

    def test_connect_isolated_stdout(self):
        stage = "script:cancel-connect"
        leave, greeting, listing = profile.CONNECT
        def summary(count):
            return (f"test result: ok. {count} passed; 0 failed; 0 ignored; 0 measured; "
                    "10 filtered out; finished in 0.25s")

        rows = ["running 3 tests", *(f"test {name} ... ok" for name in profile.CONNECT),
                "successes:", f"---- {listing} stdout ----", "FTP control and data closed in 80µs",
                f"---- {leave} stdout ----", "running 1 test",
                *(f"{scheme} zero in-flight and peer closed in 100ms"
                  for scheme in ("s3", "davs", "smb", "ftps", "ftp")),
                f"test {leave} ... ok", summary(1),
                f"---- {greeting} stdout ----", "FTP closed in 30µs",
                "successes:", *("    " + name for name in profile.CONNECT), summary(3)]
        log = "\n".join(rows)
        profile.audit(stage, log)
        suffix = "\n[stderr] " + repr(b"    Finished test\n") + "\n[stderr] " + repr(b"    Running tests\n")
        profile.audit(stage, log + suffix)
        for bad in (log + "\n[stderr] bad", log + "\n[stderr] b'unclosed",
                    log + suffix + "\n" + summary(3), log + "\n[stderr] b'a' b'b'",
                    log.replace(summary(3), "[stderr] " + repr(summary(3).encode())),
                    log.replace(summary(1), summary(1) + suffix)):
            with self.assertRaises(ValueError):
                profile.audit(stage, bad)
        for index, row in enumerate(rows):
            for replacement in ([], [row, row]):
                with self.subTest(index=index, row=row, replacement=replacement), self.assertRaises(ValueError):
                    profile.audit(stage, "\n".join(rows[:index] + replacement + rows[index + 1:]))
        for bad in (log.replace("100ms", "100001µs", 1), log.replace("80µs", "101ms"),
                    log.replace("0 ignored", "1 ignored", 1), log.replace(summary(1), summary(3)),
                    log.replace("smb zero", "s3 zero"), log + "\nSKIPPED probe: EPERM",
                    log.replace("running 1 test", "running 1 test\nSKIPPED peer"),
                    log.replace("0 failed", "1 failed"), log.replace("30µs", "nan")):
            with self.assertRaises(ValueError):
                profile.audit(stage, bad)

    def test_no_skip_even_when_libtest_says_ok(self):
        for stage, tests in profile.SPECIAL_TESTS.items():
            rows = ["test " + name + " ... ok" for name in tests]
            rows.append(f"test result: ok. {len(tests)} passed; 0 failed; 0 ignored; 0 measured")
            if stage == "script:cancel-connect":
                with self.assertRaises(ValueError):
                    profile.audit(stage, "\n".join(rows))
            else:
                profile.audit(stage, "\n".join(rows))
            for broken in (rows[1:], rows + ["SKIPPED probe: EPERM"], rows[:-1], rows + rows[:1]):
                with self.subTest(stage=stage), self.assertRaises(ValueError):
                    profile.audit(stage, "\n".join(broken))

    def test_report_and_frames(self):
        report = ["PASS report cancellation button ready_ns=9000000 frame_ns=10000000",
                  "PASS report cancellation escape ready_ns=190000000 frame_ns=200000000"]
        for stamp in ("200000001", "189999999", "0", "nan"):
            with self.subTest(stamp=stamp), self.assertRaises(ValueError):
                profile.audit("script:report-cancel", "\n".join(report).replace("200000000", stamp))
        with self.assertRaises(ValueError):
            profile.audit("script:report-cancel", "\n".join(report).replace("ready_ns=9000000", "ready_ns=0"))
        for stage, lines in (("script:report-cancel", report), ("script:ux-cancel-frames", frame_log())):
            log = "\n".join(lines)
            profile.audit(stage, log)
            for line in lines:
                for broken in (log.replace(line, ""), log + "\n" + line):
                    with self.subTest(stage=stage, line=line), self.assertRaises(ValueError):
                        profile.audit(stage, broken)
            with self.assertRaises(ValueError):
                profile.audit(stage, log.replace("200", "201", 1))
        with self.assertRaises(ValueError):
            profile.audit("script:ux-cancel-frames", "\n".join(frame_log()).replace("175000000", "174999999", 1))

    def test_each_listing_frame_has_its_own_deadline(self):
        log = "\n".join(frame_log())
        for line in frame_log():
            if not line.startswith("UX003 listing-cancel/"):
                continue
            for bad in ("174999999 200000000", "175000000 200000001", "190000000 189999999"):
                broken = log.replace(line, line.split(" 175")[0] + " " + bad)
                with self.subTest(line=line, bad=bad), self.assertRaises(ValueError):
                    profile.audit("script:ux-cancel-frames", broken)
        with self.assertRaises(ValueError):
            profile.audit("script:ux-cancel-frames", log + "\nUX003 listing-cancel/10 175000000 199999999")

    def test_network_and_search_deadlines(self):
        fixtures = {
            "script:cancel-sftp": [*profile.MARKERS["script:cancel-sftp"],
                "PASS: cancelled READDIR, peer observed transport close, zero in flight in 99ms"],
            "script:cancel-search": [*profile.MARKERS["script:cancel-search"],
                "walk cancellation after 5000 entries: [0.1ms, 8µs, 120ns, 0.02s, 99ms]"],
            "script:cancel-nfs": ["PASS: mounted live 3ms", "PASS: frozen NFS copy cancelled 99ms",
                *profile.MARKERS["script:cancel-nfs"][:2], "PASS: mounted cancel 5ms",
                *profile.MARKERS["script:cancel-nfs"][2:], "PASS: mounted timeout 30.01s", "PASS: mounted live 4ms"],
        }
        for stage, lines in fixtures.items():
            log = "\n".join(lines)
            profile.audit(stage, log)
            for line in lines:
                with self.subTest(stage=stage, line=line), self.assertRaises(ValueError):
                    profile.audit(stage, log.replace(line, ""))
            with self.assertRaises(ValueError):
                profile.audit(stage, log.replace("99ms", "9s"))
        nfs = "\n".join(fixtures["script:cancel-nfs"])
        for bad in ("29.999s", "33s", "30s extra"):
            with self.assertRaises(ValueError):
                profile.audit("script:cancel-nfs", nfs.replace("30.01s", bad))


def check_installed():
    # Deliberately fail on the proposal branch. The client moved on integration only.
    client = ROOT / "crates/hics-fm-storage/examples/cancel_routes.rs"
    if not client.is_file():
        raise ValueError(f"missing storage client {client}")
    out, app = Path("out"), Path("debug/hics-fm-app")
    for key in (ENG, UX):
        plan = contract.plan(key, {"criteria": []}, [])
        expected = profile.mandatory(key)
        actual = set(plan["stages"]) | {"gui:" + case for case in plan["cases"]}
        if expected - actual:
            raise ValueError(f"{key}: missing mandatory stages {sorted(expected - actual)}")
        stages = acceptance.stages_for({key: plan})
        commands = acceptance.commands(out, app, plan["cases"], "development", "base")
        missing = [s for s in stages if s not in commands and not s.startswith("rust:") and s != "frames"]
        if missing:
            raise ValueError(f"{key}: no commands for {missing}")
        if key == UX:
            frame = stages.index("script:ux-cancel-frames")
            if not all(stages.index("script:" + s) < frame for s in
                       ("listing-cancel", "mounted-cancel", "trash-cancel")):
                raise ValueError("frame checks before held operations")
        print(key, len(stages), "stages,", len(plan["cases"]), "GUI cases, no execution")
    for stage in profile.STAGES:
        try:
            acceptance.audit_script(stage, "")
        except ValueError as exc:
            if "no evidence contract" in str(exc):
                raise
        else:
            raise ValueError(f"{stage} accepted empty evidence")


if __name__ == "__main__":
    if "--integrated" in sys.argv:
        sys.argv.remove("--integrated")
        check_installed()
    unittest.main()
