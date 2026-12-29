"""Negative controls for the read-only cancellation inventory."""
from pathlib import Path
import json
import runpy
import subprocess
import tempfile
import unittest

CHECK = runpy.run_path(str(Path(__file__).with_name("check-cancellation-routes.py")))


class MountedGuest(unittest.TestCase):
    def test_native_mtp_requires_package_and_daemon(self):
        script = (CHECK["ROOT"] / "scripts/test-mounted-network.sh").read_text()
        # Run only the guards, without sourcing guest setup or starting jobs.
        host, boundary, _ = script.partition('source "$(dirname "$0")/network-guest-release.sh"')
        self.assertTrue(boundary)
        unpack = script.index('    bsdtar xf "$mtp_package" -C root usr')
        package = script[script.index("\n", unpack):script.index("    cp -L /usr/bin/", unpack)]
        start = script.index("if [[ -f /native-only && ! -x /usr/lib/gvfsd-mtp ]]")
        guest = script[start:script.index("if [[ -x /usr/lib/gvfsd-mtp ]];then", start)]
        guest = guest.replace("/native-only", "./native-only").replace("/usr/lib/gvfsd-mtp", "./gvfsd-mtp")
        with tempfile.TemporaryDirectory(dir=CHECK["ROOT"]) as folder:
            def check(code, error="", **env):
                result = subprocess.run(["/bin/bash", "-c", code], env=env, cwd=folder,
                                        text=True, capture_output=True, timeout=3)
                self.assertEqual(result.returncode, int(bool(error)), result.stderr)
                if error:
                    self.assertIn(error, result.stderr)

            check(host, HICS_NATIVE_ONLY="0")
            for mode in "123456":
                check(host, "HICS_GVFS_MTP_PACKAGE", HICS_NATIVE_ONLY=mode)
            for path in ("", "missing", "."):
                check(host, "HICS_GVFS_MTP_PACKAGE", HICS_NATIVE_ONLY="1", HICS_GVFS_MTP_PACKAGE=path)
            marker = Path(folder) / "native-only"
            check(guest)
            marker.touch()
            check(host, HICS_NATIVE_ONLY="1", HICS_GVFS_MTP_PACKAGE=str(marker))
            check(guest, "Native MTP fixture missing")
            daemon = Path(folder) / "root/usr/lib/gvfsd-mtp"
            daemon.parent.mkdir(parents=True)
            check(package, "Missing executable")
            daemon.touch()
            check(package, "Missing executable")
            daemon.chmod(0o700)
            check(package)
            daemon = Path(folder) / "gvfsd-mtp"
            daemon.touch()
            check(guest, "Native MTP fixture missing")
            daemon.chmod(0o700)
            check(guest)


class IndirectCommands(unittest.TestCase):
    def setUp(self):
        # Mutate one edge at a time. Production takes both inputs from the
        # actual mandatory plan and acceptance.commands, never from this data.
        self.routes = CHECK["command_routes"](Path("out"), Path("debug/app"), "REQ-UX-003")
        self.table = {name: argv for group in self.routes.values() for name, argv in group.items()}
        self.planned = set(self.table)

    def gaps(self, probe, read=None):
        def source(path):
            return (CHECK["ROOT"] / path).read_text()
        return CHECK["command_gaps"]([probe], self.planned, self.table, self.routes, read or source)

    def test_removing_any_mandatory_variant_breaks_coverage(self):
        for probe, required in (
            ("qa/report-cancel/run.sh", ("report-cancel", "review-cancel")),
            ("qa/report-cancel/probe.cpp", ("report-cancel", "review-cancel")),
            ("qa/listing-cancel/run.sh", ("listing-cancel", "mounted-cancel", "ux-cancel-frames")),
            ("scripts/test-mounted-network.sh", ("cancel-nfs", "cancel-mtp")),
            ("crates/hics-fm-storage/examples/mount_acceptance.rs", ("cancel-nfs", "cancel-mtp")),
            ("scripts/storage_fixture.py", ("cancel-peers", "cancel-pressure")),
            ("scripts/batch-rename-smoke.py", ("cancel-recent", "cancel-pressure", "cancel-s3")),
            ("ops:postpublication_replacement_and_failure_need_recovery_cancellation_still_commits",
             ("cancel-mkdir", "cancel-create-file")),
        ):
            self.assertEqual(self.gaps(probe), {})
            for mode in required:
                stage = "script:" + mode
                with self.subTest(probe=probe, omitted=stage):
                    self.planned.remove(stage)
                    self.assertIn(probe, self.gaps(probe))
                    self.planned.add(stage)
                    argv = self.table.pop(stage)
                    self.assertIn(probe, self.gaps(probe))
                    self.table[stage] = argv

    def test_correct_stage_name_does_not_replace_its_command(self):
        for probe, stage, arg in (
            ("scripts/storage_fixture.py", "cancel-pressure", "HICS_FM_TEST_NETWORK_PRESSURE=1"),
            ("scripts/test-mounted-network.sh", "cancel-mtp", "HICS_NATIVE_ONLY=1"),
            ("qa/report-cancel/probe.cpp", "review-cancel", "review"),
            ("scripts/test-ownership-guest.sh", "ownership-kvm-policy", "policy"),
            ("storage:leave_stalled_connections", "cancel-connect", "network-acceptance"),
            ("storage:leave_ftp_during_list_closes_both_channels", "cancel-connect",
             "native::ftp::cancel::leave_ftp_during_list_closes_both_channels"),
            ("backend-local:declined_window_preserves_per_file_progress_and_cancellation",
             "cancel-copy-window", "copy_window"),
            ("backend-local:cancel_after_submission_drains_original_and_cancel_completions",
             "cancel-io", "--show-output"),
        ):
            stage = "script:" + stage
            with self.subTest(probe=probe, omitted=arg):
                self.assertEqual(self.gaps(probe), {})
                original = self.table[stage]
                self.table[stage] = [value for value in original if value != arg]
                self.assertIn(probe, self.gaps(probe))
                self.table[stage] = original

    def test_missing_nested_mode_is_a_gap(self):
        for probe, wrapper, token in (
            ("qa/cancel-routes/run.py", "qa/cancel-routes/peers.py", ', "multipart"'),
            ("qa/permissions-progress/run.sh", "qa/permissions-progress/run.sh", " acl-escape;"),
            ("qa/restore-progress/run.sh", "qa/restore-progress/run.sh", " escape;"),
            ("qa/report-cancel/probe.cpp", "qa/report-cancel/run.sh", "button escape"),
            ("search:cancel_disk_walk", "scripts/test-search-cancel.py", "--exact"),
            ("scripts/s3_fixture.py", "scripts/batch-rename-smoke.py", "from s3_fixture import exercise"),
            ("qa/listing-cancel/run.sh", "qa/cancel-routes/ux.py", '"mounted-cancel", (1, 2, 5)'),
        ):
            def changed(path):
                code = (CHECK["ROOT"] / path).read_text()
                return code.replace(token, "") if path == wrapper else code
            with self.subTest(probe=probe, missing=token):
                self.assertEqual(self.gaps(probe), {})
                self.assertIn(probe, self.gaps(probe, changed))

    def test_unknown_driver_and_plain_leaf_cannot_replace_special_test(self):
        self.assertIn("qa/unknown.py", self.gaps("qa/unknown.py"))
        probe = "search:cancel_disk_walk"
        self.planned.add("rust:hics-fm-search:cancel_disk_walk")
        self.planned.remove("script:cancel-search")
        self.assertIn(probe, self.gaps(probe))


class CancellationRoutes(unittest.TestCase):
    def test_product_frame_deadline(self):
        timing = runpy.run_path(str(Path(__file__).resolve().parents[1] / "qa/cancel-routes/ux.py"))["timing"]
        trace = "UX003 ready_ns=190000000 frame_ns=200000000"
        self.assertEqual(timing(trace), (190000000, 200000000))
        for bad in ("", trace + "1", trace[:-1] + "1", trace + "\n" + trace,
                    "UX003 ready_ns=10 frame_ns=9", "UX003 ready_ns=12"):
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                timing(bad)

    def test_listing_frame_inclusive_bounds(self):
        timing = runpy.run_path(str(CHECK["ROOT"] / "qa/cancel-routes/ux.py"))["timing"]
        trace = "UX003 ready_ns=175000000 frame_ns=200000000"
        self.assertEqual(timing(trace, listing=True), (175000000, 200000000))
        for bad in (trace.replace("175000000", "174999999"), trace.replace("200000000", "200000001")):
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                timing(bad, listing=True)

    def test_listing_uses_original_command_time(self):
        for removed in ("Qt::PreciseTimer", "revealMs = 175", "arm_listing_feedback(elapsed_ms)",
                        "Format.dragClockMs() - window.activationStartedMs", "--listing-log",
                        "let pending = self.rust().refresh_pending;", "pending.manual_start(self.rust().watch_gate.needs_read())"):
            def changed(path):
                text = (CHECK["ROOT"] / path).read_text()
                if path.endswith("HicsFileManager.qml"):
                    text = " ".join(text.split())
                return text.replace(removed, "")
            with self.subTest(removed=removed):
                self.assertFalse(CHECK["listing_deadline"](changed))

    def test_proposed_product_routes(self):
        docs = CHECK["DOCS"]
        root = CHECK["ROOT"]
        key = "REQ-UX-003"
        audit = (docs / "audits/fast29-cancel-admission.md").read_text()
        proposed = json.loads(audit.split("```json\n")[-1].split("\n```")[0])
        matrix = json.loads((docs / f"audits/criteria/{key}.json").read_text())
        registry = json.loads((docs / "requirements.json").read_text())["requirements"]
        row = next(item for item in registry if item["id"] == key)
        self.assertEqual(len(proposed), 2)
        for i, item, expected in zip((0, 2), proposed, (
            {"gui:TRASH", "script:trash-cancel"},
            {"gui:VIEWS", "script:listing-cancel", "script:mounted-cancel"},
        ), strict=True):
            self.assertEqual(item["condition"], matrix["criteria"][i]["condition"])
            self.assertEqual(set(item["probes"]), expected)
            self.assertEqual(item["verdict"], "NOT RUN")
            matrix["criteria"][i] = item
        scenarios = runpy.run_path(str(root / "scripts/visual/run.py"))["CASES"]
        scripts = CHECK["registered_scripts"]()
        self.assertIn("script:templates-progress", scripts)
        self.assertIn("script:cancel-connect", scripts)
        self.assertNotIn("script:cancel-connec", scripts)
        self.assertEqual(CHECK["matrix_errors"](key, matrix, row, scenarios, scripts), [])

    def test_inventory(self):
        rows = CHECK["routes"](CHECK["AUDIT"].read_text())
        self.assertEqual(CHECK["audit"](rows), [])

    def test_missing_and_stale_links(self):
        rows = CHECK["routes"](CHECK["AUDIT"].read_text())
        del rows["Восстановление"]
        rows["broken"] = (["REQ-VOID-000"], ["model.missing"], ["FileView:target.unavailable"],
                          ["qt:nonexistent_test", "qa/missing/run.sh"])
        errors = CHECK["audit"](rows)
        for expected in ("unmapped: trash_model.cancel_restore", "obsolete: model.missing",
                         "unknown requirement REQ-VOID-000", "missing FileView:target.unavailable",
                         "missing probe qt:nonexistent_test", "missing probe qa/missing/run.sh",
                         "unclassified test: qt:restore_cancelled_before_lookup_skips_both_destinations"):
            self.assertTrue(any(expected in error for error in errors), expected)

    def test_unrelated_timer_cannot_mask_delay(self):
        qml = CHECK["qml_source"]("SearchDialog")
        modified = qml.replace("interval: 200", "interval: 201") + "\nTimer {\ninterval: 200\n}"
        self.assertFalse(CHECK["delayed_progress"](modified, "progress.visible"))

    def test_progress_timers_reserve_render_time(self):
        for component, trigger in (("TrashPanel", "panel.showRestoreProgress"),
                                   ("PropertiesDialog", "dialog.showSaveProgress")):
            qml = CHECK["qml_source"](component)
            self.assertTrue(CHECK["delayed_progress"](qml, trigger, 120), component)
            for interval in (0, 200, 201):
                bad = qml.replace("interval: 120", f"interval: {interval}") + "\nTimer {\ninterval: 120\n}"
                self.assertFalse(CHECK["delayed_progress"](bad, trigger, 120), component)

    def test_worker_symbols_are_not_product_calls(self):
        missing = CHECK["missing_search_calls"]
        source = "use saved::update_until; // recent_target_until(uri)\n clear_index_until(p, stop)"
        self.assertEqual(missing(source), ["update_until", "recent_target_until"])
        self.assertEqual(missing("saved::update_until(a); clear_index_until(b); recent_target_until(c)"), [])

    def test_proposed_probes_are_checked(self):
        key = "REQ-UX-003"
        root = CHECK["DOCS"]
        matrix = json.loads((root / f"audits/criteria/{key}.json").read_text())
        registry = json.loads((root / "requirements.json").read_text())["requirements"]
        row = next(item for item in registry if item["id"] == key)
        missing = ["rust:hics-fm-qt:missing_case", "gui:ABSENT", "script:absent"]
        matrix["criteria"] = [{"condition": "probe", "verdict": "NOT RUN", "probes": missing}]
        errors = CHECK["matrix_errors"](key, matrix, row, {}, "")
        self.assertEqual(errors, [f"{key}: unresolved criterion probe {name}" for name in missing])

    def test_shared_fixture_is_not_an_interchangeable_probe(self):
        rows = CHECK["routes"](CHECK["AUDIT"].read_text())
        rows["MTP"][3].remove("crates/hics-fm-storage/examples/mount_acceptance.rs")
        def changed(path):
            return (CHECK["ROOT"] / path).read_text().replace("def do_DELETE(", "def missing(")
        errors = CHECK["scenario_errors"](rows, changed)
        self.assertEqual(len(errors), 2)
        self.assertTrue(any("MTP: missing scenario" in error for error in errors))
        self.assertTrue(any("missing checkpoint def do_DELETE(" in error for error in errors))

    def test_new_controller(self):
        source = """#[qproperty(bool, remote_busy)]
            #[qinvokable]
            #[cxx_name = "cancelRemote"]
            fn cancel_remote(self: Pin<&mut Model>);
            #[inherit]
            fn cancel_parent(self: Pin<&mut Model>);"""
        self.assertEqual(CHECK["bridge"](source), {"remote_busy", "cancel_remote"})


if __name__ == "__main__":
    unittest.main()
