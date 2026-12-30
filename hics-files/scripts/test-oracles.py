"""Mutation checks for acceptance probes. No product claims are changed."""
import json
import os
import shutil
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

import acceptance as cli
import diagnostic_rust as rust
import view_budgets
import view_actions
import acceptance_contract as rules
import network_oracle as net
import work_guard as guard


class Oracles(unittest.TestCase):
    def test_governance_catalog_and_cpp_mutations(self):
        root = Path(__file__).resolve().parents[1]
        subprocess.run([sys.executable, "-B", "qa/governance/test_eng_038.py",
                        "--root", str(root)], cwd=root, check=True, timeout=60)

    def test_owner_progress_must_prove_held_prompt_and_disk_result(self):
        stage = "script:ownership-kvm-cancel"
        self.assertIn(stage, rules.plan("REQ-UX-003", {"criteria": []}, [])["stages"])
        lines = ["UX003 owner stop ready_ns=5 frame_ns=200000000",
                 "OWNER prompt_held_ms=500",
                 "PASS UX003 owner authorization stopped, file unchanged on disk",
                 *["b"*64 + " guest-gui-cancel." + ext
                   for ext in ("log", "pending.png", "png", "payload", "stat")],
                 "PASS live ownership KVM cancel"]
        log = "\n".join(lines)
        cli.audit_script(stage, log)
        for line in lines:
            for replacement in ("", line + "\n" + line):
                with self.assertRaises(ValueError):
                    cli.audit_script(stage, log.replace(line, replacement))
        for bad in (log.replace("500", "499"), log.replace("200000000", "200000001"),
                    log.replace("ready_ns=5", "ready_ns=0")):
            with self.assertRaises(ValueError):
                cli.audit_script(stage, bad)

    def test_keyboard_scenarios_require_both_surfaces_manual_retry_and_gui_archive(self):
        plan = rules.plan("REQ-KBD-131", {"criteria": []}, [])["stages"]
        self.assertIn("script:keyboard-controls", plan)
        cases = {
            "script:keyboard-jpeg": ["JPEG 4000x3000 panel frame_ms=121",
                                     "JPEG 4000x3000 modal frame_ms=150", "PASS extended jpeg"],
            "script:keyboard-dav": ["PASS keyboard DAV interrupted download waiting and manual retry"],
            "script:keyboard-archive-write": [
                "PASS keyboard read-only guard add and independent disk evidence",
                "PASS keyboard read-only guard replace and independent disk evidence",
                "PASS keyboard addition zip and independent disk evidence",
                "PASS keyboard addition tar and independent disk evidence",
                "PASS keyboard addition cancel and independent disk evidence",
                "PASS keyboard addition duplicate and independent disk evidence"],
        }
        for stage, lines in cases.items():
            self.assertIn(stage, plan)
            log = "\n".join(lines)
            cli.audit_script(stage, log)
            for i in range(len(lines)):
                with self.assertRaises(ValueError):
                    cli.audit_script(stage, "\n".join(lines[:i] + lines[i+1:]))
            for wrong in (log + "\n" + lines[0], log.replace("modal", "panel"),
                          log.replace("keyboard", "CLI edit"), log.replace("121", "-1")):
                if wrong != log:
                    with self.assertRaises(ValueError):
                        cli.audit_script(stage, wrong)

    def test_controls_cannot_be_substituted_by_other_keyboard_profiles(self):
        stage = "script:keyboard-controls"
        self.assertIn(stage, rules.plan("REQ-KBD-001", {"criteria": []}, [])["stages"])
        marker = "PASS keyboard controls 14 suites"
        cli.audit_script(stage, marker)
        for bad in ("", "PASS keyboard controls 9 suites", "PASS keyboard controls 5 suites", "PASS keyboard controls 8 suites",
                    "PASS keyboard workflows 4 suites", "PASS keyboard functional 9 suites",
                    marker + "\n" + marker, marker + "\nFAIL"):
            with self.assertRaises(ValueError):
                cli.audit_script(stage, bad)

    def test_isolated_directory_requires_protocol_and_stopped_server(self):
        for key in ("REQ-VFS-105", "REQ-VFS-107"):
            plan = rules.plan(key, {"criteria": []}, [])
            self.assertTrue({"script:mounted-read", "script:mounted-mkdir", "script:mounted-cancel", "script:nfs-squash"}.issubset(plan["stages"]))
        with self.assertRaisesRegex(ValueError, "mode 2"):
            cli.audit_script("script:mounted-cancel", "PASS mounted readdir cancel before release and retry mode 1")
        clicks = "\n".join(f"PASS mounted readdir cancel before release and retry mode {i}" for i in [1,2])
        with self.assertRaisesRegex(ValueError, "automatic timeout"):
            cli.audit_script("script:mounted-cancel", clicks)
        cases = ["PASS mounted archive list stat read stream and stale finish",
                 *[f"PASS application annotation xattr {case}" for case in ("success","deny","stale","swap")],
                 *[f"PASS supervised annotation {case}" for case in (
                     "success", "denied", "before-cancel", "before-timeout", "after-cancel", "after-timeout")],
                 *[f"PASS supervised GIO {case}" for case in ("local","answer","cancel","stall")],
                 "PASS mounted archive blocked stat pid=123 cancel=true peer closed",
                 "PASS mounted archive blocked stat pid=456 cancel=false peer closed",
                 "PASS: two tabs, one GOA recheck after 1.002s for 61s validity",
                 "PASS local inspect ACL trash 100 and panel without worker exec",
                 "PASS supervised portable query cancel",
                 "PASS supervised portable query timeout",
                 "PASS local query after mounted query cancellation and timeout",
                 "PASS portable query exact limit overflow and final link",
                 "PASS search rejected direct and aliased mounted scope before lookup"]
        for marker in cases:
            with self.subTest(marker=marker), self.assertRaisesRegex(ValueError, "GIO|archive|GOA|query|trash|scope|annotation"):
                cli.audit_script("script:mounted-mkdir", "\n".join(x for x in cases if x != marker))
        cases += ["PASS mkdir cancelled after parent check before authorisation",
                 *[f"PASS mkdir {case} backing directory and reopened journal"
                   for case in ("success", "sync-error", "cancel")]]
        with self.assertRaisesRegex(ValueError, "timeout"):
            cli.audit_script("script:mounted-mkdir", "\n".join(cases))
        cases.append("PASS mkdir timeout backing directory and reopened journal")
        with self.assertRaisesRegex(ValueError, "create-file"):
            cli.audit_script("script:mounted-mkdir", "\n".join(cases))
        cases += ["PASS create-file cancelled after parent check before authorisation",
                  *[f"PASS create-file {case} backing file and reopened journal"
                    for case in ("success", "sync-error", "cancel", "timeout", "parent-sync")],
                  "PASS rename before no publication", "PASS rename occupied preserved both files",
                  *[f"PASS rename {case} backing bytes and reopened journal"
                    for case in ("success", "cancel", "timeout")]]
        with self.assertRaisesRegex(ValueError, "swap"):
            cli.audit_script("script:mounted-mkdir", "\n".join(cases))
        cases.append("PASS rename swap no publication")
        for op in ("unlink", "rmdir"):
            cases += [f"PASS {op} {case} protected" for case in ("before", "swap")]
            cases += [f"PASS {op} {case} absent and reopened journal"
                      for case in ("success", "cancel", "timeout")]
            with self.assertRaisesRegex(ValueError, op + " late"):
                cli.audit_script("script:mounted-mkdir", "\n".join(cases))
            cases.append(f"PASS {op} late protected")
        with self.assertRaisesRegex(ValueError, "million"):
            cli.audit_script("script:mounted-mkdir", "\n".join(cases))
        cases.append("PASS tree million last forbidden ancestor")
        for op in ("tree", "sync"):
            cases += [f"PASS directory {op} {case} worker and result"
                      for case in ("ok", "cancel", "timeout")]
            with self.assertRaisesRegex(ValueError, op + " swap"):
                cli.audit_script("script:mounted-mkdir", "\n".join(cases))
            cases.append(f"PASS directory {op} swap worker and result")
        for op in ("hard", "soft"):
            cases += [f"PASS link {op} {case} protected" for case in ("before", "swap", "occupied")]
            cases += [f"PASS link {op} {case} inode and reopened journal"
                      for case in ("success", "cancel", "timeout")]
            with self.assertRaisesRegex(ValueError, op + " sync-error"):
                cli.audit_script("script:mounted-mkdir", "\n".join(cases))
            cases.append(f"PASS link {op} sync-error inode and reopened journal")
        for op in ("mode", "acls", "meta"):
            with self.assertRaisesRegex(ValueError, "mounted " + op):
                cli.audit_script("script:mounted-mkdir", "\n".join(cases))
            cases.append(f"PASS mounted {op} edits with approval, swap, stale and late cancellation")
        for case in ("open-cancel", "choose-timeout", "pin-cancel", "source-timeout",
                     "parent-cancel", "grant-cancel"):
            with self.assertRaisesRegex(ValueError, "activation " + case):
                cli.audit_script("script:mounted-mkdir", "\n".join(cases))
            cases.append(f"PASS activation {case} isolated and local folder ready")
        for result in ("receipt-cancel while local folder ready",
                       "receipt-timeout while local folder ready",
                       "receipt exact bytes, stale identity and wrong original",
                       "restore cancellation, no-clobber and completion",
                       "purge stale rejection, lost reply and completion",
                       "panel list cancellation, size timeout, local navigation and retry",
                       "deposit before verified",
                       "deposit success verified",
                       "deposit cancel verified",
                       "deposit timeout verified",
                       "direct deny verified",
                       "direct occupied verified",
                       "direct ok verified",
                       "direct full verified",
                       "tree size root cancelled and child timed out during local navigation",
                       "properties, access ACL and fields cancelled and timed out, retry identity preserved",
                       "direct late verified"):
            with self.assertRaisesRegex(ValueError, "mounted " + result):
                cli.audit_script("script:mounted-mkdir", "\n".join(cases))
            cases.append("PASS mounted " + result)
        for case in ("ok", "grant", "pause", "cancel", "timeout", "conflict", "batch", "swap"):
            with self.assertRaisesRegex(ValueError, "transfer " + case):
                cli.audit_script("script:mounted-mkdir", "\n".join(cases))
            cases.append(f"PASS mounted transfer {case} worker, progress and publication")
        cli.audit_script("script:mounted-mkdir", "\n".join(cases))
        incomplete = "PASS mounted directory: shared cursor, exact raw names, multiple buffers, EOF"
        with self.assertRaisesRegex(ValueError, "mounted listing open"):
            cli.audit_script("script:mounted-read", incomplete)


    def test_tools_requires_one_exact_pin(self):
        marker = "PASS tools pinned rust=1.99.0 nightly=2026-12-23 public-api=0.53.0"
        old = marker.replace("1.99.0", "1.85.0")
        for bad in (old, "PASS", marker.replace("1.99.0", "1.99.0-beta"),
                    marker.replace("1.99.0", "1.99.1"), marker.replace("1.99.0", "1x99x0"),
                    marker.replace("0.53.0", "0.53.1"), marker.replace("12-23", "07-01"),
                    "FAIL\n" + marker, marker + "\nFAIL", old + "\n" + marker,
                    marker + "\n" + marker, "echo " + marker, marker + " skipped"):
            with self.subTest(output=bad), self.assertRaisesRegex(ValueError, "toolchain"):
                cli.audit_script("script:tools", bad)
        cli.audit_script("script:tools", marker)
        with tempfile.TemporaryDirectory() as folder:
            log = Path(folder) / "tools.log"
            self.assertEqual(cli.run_stage(["bash", "scripts/check-tools.sh"], log, os.environ), 0)
            self.assertEqual(log.read_text(), marker + "\n")
            cli.audit_script("script:tools", log.read_text())

    def test_tools_rejects_compiler_override(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            env = dict(os.environ, PATH=folder + os.pathsep + os.environ["PATH"])
            for tool in ("rustc", "cargo"):
                with self.subTest(tool=tool):
                    executable = root / tool
                    executable.write_text(f"#!/bin/sh\necho '{tool} 1.85.0 (fixture)'\n")
                    executable.chmod(0o700)
                    log = root / "tools.log"
                    code = cli.run_stage(["bash", "scripts/check-tools.sh"], log, env)
                    self.assertNotEqual(code, 0)
                    self.assertIn(f"expected {tool} 1.99.0", log.read_text())
                    self.assertNotIn("PASS", log.read_text())
                    executable.unlink()

    def test_tools_rejects_explicit_old_rustc(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            old = root / "old rustc"
            old.write_text("#!/bin/sh\necho 'rustc 1.85.0 (fixture)'\n")
            old.chmod(0o700)
            log = root / "tools.log"
            for variable in ("RUSTC", "CARGO_BUILD_RUSTC"):
                with self.subTest(variable=variable):
                    env = os.environ.copy()
                    env.pop("RUSTC", None)
                    env.pop("CARGO_BUILD_RUSTC", None)
                    env[variable] = str(old)
                    code = cli.run_stage(["bash", "scripts/check-tools.sh"], log, env)
                    self.assertNotEqual(code, 0)
                    self.assertIn("expected rustc 1.99.0", log.read_text())
                    self.assertNotIn("PASS", log.read_text())

    def test_tools_rejects_mixed_ci_pins(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder) / "hics-files"
            workflows = root.parent / ".github/workflows"
            shutil.copytree(cli.ROOT.parent / ".github/workflows", workflows)
            for name in ("Cargo.lock", "rust-toolchain.toml", "Cargo.toml", "qa/domain/Cargo.toml",
                         "qa/loom/Cargo.toml", "qa/rust-contracts/Cargo.toml", "experiments/yazi-backend/Cargo.toml",
                         "fuzz/Cargo.toml", "fuzz/archive/Cargo.toml", "fuzz/parsers/Cargo.toml",
                         "scripts/check-tools.sh", "scripts/quality_coverage.py"):
                (root / name).parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(cli.ROOT / name, root / name)
            log = root / "tools.log"
            command = ["bash", str(root / "scripts/check-tools.sh")]
            self.assertEqual(cli.run_stage(command, log, os.environ), 0)
            for file, pin, wrong in (
                ("files-pr-core.yml", "cargo +1.99.0", "cargo +1.85.0"),
                ("chapter-portable.yml", "RUSTUP_TOOLCHAIN=1.99.0", "RUSTUP_TOOLCHAIN=stable"),
                ("files-quality.yml", "nightly-2026-12-23", "nightly-2026-07-01"),
            ):
                with self.subTest(file=file):
                    path = workflows / file
                    source = path.read_text()
                    self.assertIn(pin, source)
                    path.write_text(source.replace(pin, wrong, 1))
                    self.assertNotEqual(cli.run_stage(command, log, os.environ), 0)
                    self.assertIn("inconsistent Rust toolchain", log.read_text())
                    self.assertNotIn("PASS", log.read_text())
                    path.write_text(source)

    def test_explicit_decision_required(self):
        plan = rules.plan("REQ-RISK-004", {"criteria": []}, [])
        stage = "script:risk-decisions"
        self.assertIn(stage, plan["stages"])
        marker = "PASS RISK-004 decisions R-P01"
        cli.audit_script(stage, marker)
        for bad in ("", "PASS RISK-004", marker + " R-P02", marker + "\n" + marker):
            with self.assertRaises(ValueError):
                cli.audit_script(stage, bad)


    def test_diagnostic_batch_boundaries(self):
        names = [f"rust:hics-fm-qt:tests::case_{i}" for i in range(25)]
        groups = rust.groups([*names, "build", names[-1], "rust:hics-fm-vfs:test"])
        self.assertEqual(len(groups), 24)
        self.assertEqual(groups[names[0]], names[:24])
        self.assertEqual(rust.groups(["rust:hics-fm-api:actions::a", "rust:hics-fm-api:b"]), {})
        self.assertEqual(rust.groups(["rust:hics-fm-qt:a", "rust:hics-fm-qt:--help"]), {})
        self.assertEqual(rust.command(["rust:hics-fm-core:mime::a",
                                       "rust:hics-fm-backend-local:mime::b"]),
                         ["cargo", "test", "--locked", "--offline", "-p",
                          "hics-fm-backend-local", "--", "--exact", "--test-threads=1",
                          "mime::a", "mime::b"])
        self.assertIn("unstable", rust.command(["rust:hics-fm-api:actions::a"]))
        with self.assertRaises(ValueError):
            rust.groups(["rust:hics-fm-core:mime::a", "rust:hics-fm-backend-local:mime::a"])

    def test_diagnostic_batch_exact_witnesses(self):
        group = ["rust:hics-fm-qt:a", "rust:hics-fm-qt:a_more"]
        good = "test a_more ... ok\ntest a ... ok\n"
        rust.validate(group, good)
        for text in ("", good.splitlines()[0], good + good, good + "test x ... ok",
                     good + "test x ... FAILED", good + "test y ... ignored",
                     good.replace("a_more", "a_mores"), good.replace("a ...", "a...")):
            with self.subTest(text=text), self.assertRaises(ValueError):
                rust.validate(group, text)

    def test_diagnostic_batch_records_each_stage_and_rejects_nonzero(self):
        from io import StringIO
        from unittest.mock import patch
        group = ["rust:hics-fm-qt:one", "rust:hics-fm-qt:two"]
        plans = {"REQ-KBD-001": {"cases": [], "stages": group}}
        text = "test one ... ok\ntest two ... ok\n"

        def run(argv, log, env):
            log.write_text("" if argv == ["build"] else text)
            return 0 if argv == ["build"] else exit_code

        for exit_code in (0, 1):
            with tempfile.TemporaryDirectory() as tmp, patch.multiple(
                cli, commands=lambda *args: {"build": ["build"]},
                stages_for=lambda _: ["build", *group], run_stage=run,
                binaries=lambda _: ["app", "cli"]
            ), patch.object(cli.cachelib, "environment", return_value={}), patch(
                "sys.stdout", new_callable=StringIO
            ), patch("sys.stderr", new_callable=StringIO):
                out = Path(tmp)
                if exit_code:
                    with self.assertRaises(ValueError):
                        cli.execute(out, plans, "development", "HEAD", batch_rust=True)
                    steps = json.loads((out / "steps.json").read_text())
                    self.assertEqual(steps[group[0]]["status"], "FAIL")
                    self.assertNotIn(group[1], steps)
                else:
                    steps = cli.execute(out, plans, "development", "HEAD", batch_rust=True)["steps"]
                    for stage in group:
                        log = out / (stage.replace(":", "_") + ".log")
                        self.assertEqual(log.read_text(), text)
                        self.assertEqual(steps[stage]["log"], cli.sha(log))
                        self.assertEqual(steps[stage]["status"], "PASS")
        with self.assertRaises(ValueError):
            cli.execute(None, plans, "development", "HEAD", cache=object(), batch_rust=True)

    def test_terminal_panel_requires_its_own_pty_and_frame(self):
        stage = "script:keyboard-terminal"
        for req in ("REQ-TEST-073", "REQ-KBD-131", "REQ-KBD-001"):
            self.assertIn(stage, rules.plan(req, {"criteria": []}, [])["stages"])
        marker = "PASS terminal panel visible-output cwd same-shell focus"
        cli.audit_script(stage, marker)
        for bad in ("", "PASS terminal external", "PASS terminal missing", "PASS terminal panel",
                    marker + "\n" + marker, marker + "\nFAIL late"):
            with self.assertRaises(ValueError):
                cli.audit_script(stage, bad)

    def test_extended_controls_and_route_inventory(self):
        import runpy
        keymap = runpy.run_path("qa/keyboard/keymap.py")
        routes = [n for n, (suite, _, _) in keymap["ROUTES"].items()
                  if not suite.startswith("surfaces/")]
        cases = keymap["manifest"]()
        cli.audit_keymap("script:keyboard-extended", "PASS §13 application routes " +
                         " ".join(map(str, routes)) + "\n" + keymap["qt_marker"](cases))
        markers = cli.EXTENDED_KEYBOARD_MARKERS
        self.assertEqual(len(markers), 16)
        text = "\n".join(markers)
        cli.audit_extended_controls(text)
        for marker in markers:
            for bad in (text.replace(marker, ""), text + "\n" + marker):
                with self.assertRaises(ValueError):
                    cli.audit_extended_controls(bad)

    def test_qml_inventory_rejects_replaced_component_and_stale_report(self):
        import runpy
        inventory = runpy.run_path("scripts/check-qml-order.py")["production_files"]
        count = len(inventory(Path(".")))
        marker = f"PASS qml order files={count} categories=1..9"
        cli.audit_script("script:qml-order", marker)
        for text in (marker + "\n" + marker, marker.replace(str(count), str(count - 1))):
            with self.assertRaises(ValueError):
                cli.audit_script("script:qml-order", text)
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "tooling").mkdir()
            (root / "qml/Hics/Files").mkdir(parents=True)
            names = [f"Case{n}" for n in range(68)]
            (root / "tooling/qml-members-v1.json").write_text(
                json.dumps({"types": dict.fromkeys(names, [])}))
            paths = [Path("Hics/Files") / (name + ".qml") for name in names]
            for path in paths:
                (root / "qml" / path).touch()
            qrc = root / "qml/ui.qrc"
            qrc.write_text("<RCC>" + "".join(f"<file>{path}</file>" for path in paths) + "</RCC>")
            self.assertEqual(len(inventory(root)), 68)
            (root / "qml" / paths[0]).rename(root / "qml/Hics/Files/Other.qml")
            qrc.write_text(qrc.read_text().replace("Case0.qml", "Other.qml"))
            with self.assertRaises(SystemExit):
                inventory(root)

    def test_keymap_requires_both_routes_and_isolated_keys(self):
        previous = ("PASS §13 application routes 4 14 15 28 29 67 104 112\n"
                    "PASS §13 isolated Qt rows=87, keys=95, separate application rows=10, exceptions=29")
        with self.assertRaises(ValueError):
            cli.audit_keymap("script:keyboard-extended", previous)
        plan = rules.plan("REQ-TEST-073", {"criteria": []}, [])
        for stage, markers in (
            ("script:keyboard-routes", ["PASS §13 application routes 105 106"]),
            ("script:keyboard-extended", ["PASS §13 application routes 4 14 15 28 29 39 60 67 70 86 87 103 104 112 97 107 113 114 116 117 122 76 96 98 99 102 45 118",
             "PASS §13 isolated Qt rows=95, keys=103, separate application rows=30, dedicated=71, exceptions=0"]),
        ):
            self.assertIn(stage, plan["stages"])
            log = "\n".join(markers)
            cli.audit_keymap(stage, log)
            for marker in markers:
                for bad in (log.replace(marker, ""), log + "\n" + marker,
                            log.replace(marker, marker[:-1] + ("1" if marker.endswith("0") else "0"))):
                    with self.assertRaises(ValueError):
                        cli.audit_keymap(stage, bad)


    def test_keyboard_workflows_floor(self):
        stage = "script:keyboard-workflows"
        self.assertIn(stage, rules.plan("REQ-KBD-131", {"criteria": []}, [])["stages"])
        marker = "PASS keyboard workflows 4 suites"
        cli.audit_script(stage, marker + "\n")
        for bad in ("", "PASS keyboard functional 9 suites", marker + "\n" + marker, marker + "\nFAIL"):
            with self.assertRaises(ValueError):
                cli.audit_script(stage, bad)

    def test_keyboard_functional_floor(self):
        stage = "script:keyboard-functional"
        self.assertIn(stage, rules.plan("REQ-KBD-131", {"criteria": []}, [])["stages"])
        marker = "PASS keyboard functional 9 suites"
        cli.audit_script(stage, marker + "\n")
        for bad in ("", marker.replace("9", "8"), marker + "\n" + marker, marker + "\nSKIP"):
            with self.assertRaises(ValueError):
                cli.audit_script(stage, bad)

    def test_keyboard_routes_exact_replay(self):
        stage = "script:keyboard-routes"
        fixture = Path(__file__).resolve().parents[1] / "tests/keyboard/routes-cf397.txt"
        rows = fixture.read_text().splitlines()
        self.assertEqual(len(rows), 38)
        # cf397 predates the two viewport checks. Its historical log is incomplete now.
        with self.assertRaises(ValueError):
            cli.audit_script(stage, "\n".join(rows))
        rows[6:6] = [
            "PASS 7 Ctrl+End and Ctrl+Home move without selecting rows",
            "PASS 8 PageDown and PageUp follow the viewport step and clamp at bounds",
        ]
        self.assertEqual(len(rows), 40)
        cli.audit_script(stage, "\n".join(rows))
        for i, marker in enumerate(rows):
            for bad in (rows[:i] + rows[i+1:], rows[:i] + [marker] + rows[i:],
                        rows[:i] + [marker + " stale"] + rows[i+1:]):
                with self.subTest(marker=marker), self.assertRaises(ValueError):
                    cli.audit_script(stage, "\n".join(bad))
        for i in range(len(rows)-1):
            swapped = rows.copy()
            swapped[i], swapped[i+1] = swapped[i+1], swapped[i]
            with self.assertRaises(ValueError):
                cli.audit_script(stage, "\n".join(swapped))

    def test_nfs_plan_survives_missing_matrix_hints(self):
        plan = rules.plan("REQ-META-127", {"criteria": []}, [])
        self.assertIn("script:nfs-squash", plan["stages"])
        self.assertTrue({"ACL", "REPORT"}.issubset(plan["cases"]))
        for test in ("acl_write_refusal_preserves_server_and_errno",
                     "nfs_metadata_classifies_only_denied_writes",
                     "nfs_metadata_annotation_denial_is_descriptor_specific",
                     "nfs_denial_survives_journal_roundtrip",
                     "acl_error_causes_keep_their_distinct_localized_messages",
                     "nfs_metadata_strict_report_roundtrip"):
            self.assertTrue(any(stage.endswith("::" + test) for stage in plan["stages"]), test)

    def test_squashed_metadata_requires_independent_routes(self):
        lines = [
            "PASS: NFS ACL server refusal and unchanged mode",
            "PASS: NFS unprivileged copy owner denial",
            "PASS: NFS interrupted worker stage removed without publication",
            "PASS: NFS frozen cleanup, concurrent local listing and bounded reap",
            "PASS: NFSv4 interrupted close, local listing and reap after resume",
            'PASS: NFS root_squash owner_denied nfs_server_denied uid/gid=65534 xattr=Err(Os { code: 13, kind: PermissionDenied, message: "Permission denied" })',
            "PASS: NFS metadata CLI and Qt refused, original values preserved",
            "PASS: NFS stat saturation, independent local metadata, cancellation and reap",
            "PASS: NFS empty file identity, exclusive create and symlink preserved",
            "PASS: NFS mkdir checked parent, durable identity, collision and plain create",
            "PASS: NFS listing 130 sizes, 132 identities and both symlink states",
            "PASS: NFS pinned tree size, hidden file, hardlink and external symlink",
            "PASS: NFS listing open, local directory, cancellation, deadline and reap",
            *[f"PASS: NFS Qt {op} denied, server values preserved"
              for op in ("tag-add", "field-update", "rating", "comment")],
            *[f"PASS: strict NFS directory copy user.{attr} vfs.published "
              "uri=file:///mnt/protected-directory source=vfs.nfs_metadata_denied "
              "uri=file:///mnt/protected-directory Permission denied (os error 13)"
              for attr in ("hics-test", "xdg.tags", "hics.comment")],
        ]
        def check(rows):
            cli.audit_script("script:nfs-squash", "\n".join(rows))
        check(lines)
        for i in range(len(lines)):
            with self.assertRaises(ValueError):
                check(lines[:i] + lines[i+1:])
        for old, new in (("os error 13", "os error 30"), ("code: 13", "code: 2"),
                         ("nfs_metadata_denied", "permission_denied"), ("uid/gid=65534", "uid/gid=0")):
            with self.assertRaises(ValueError):
                check([line.replace(old, new) for line in lines])
        with self.assertRaises(ValueError):
            check(lines + [lines[-1]])

    def test_capture_inventory_requires_a_single_complete_scan(self):
        message = "REQ-INT-125: 785 files checked, no unreviewed capture markers"
        cli.audit_script("script:capture-policy", message)
        for incomplete in ("PASS", message.replace("785", "0"), message.replace("785", "784"),
                           message + "\n" + message, message + " failed"):
            with self.assertRaises(ValueError):
                cli.audit_script("script:capture-policy", incomplete)


    def test_qml_exports_require_both_metadata_and_install(self):
        lines = ["10 negative checks passed", "3 negative classinfo checks passed",
                 "Verified named CXX-Qt elements: 14", "Verified tooling exports: 25",
                 "1: Verified installed exports: 25", "PASS QML install rejects missing native typeinfo"]
        cli.audit_script("script:qml-exports", "\n".join(lines))
        for index, line in enumerate(lines):
            with self.subTest(line=line), self.assertRaises(ValueError):
                cli.audit_script("script:qml-exports", "\n".join(lines[:index] + lines[index+1:]))


    def test_window_budget_cannot_be_hidden(self):
        row = dict(first_ms=22, ready_ms=121)
        data = dict(samples=[row], medians=row, exceeded=True, reference=False)
        def audit():
            cli.audit_script("script:live-window",
                             "PASS two ShellBridge launches use distinct profiles\n"+json.dumps(data))
        audit()
        data["exceeded"] = False
        with self.assertRaises(ValueError):
            audit()
        row["ready_ms"] = 20
        with self.assertRaises(ValueError):
            audit()

    def test_warm_renderer_budget_and_complete_frames(self):
        def sample(count, nav):
            return dict(rows=count, navigation=nav, graphics_api="opengl", gl_renderer="llvmpipe",
                        window_dpr=1.25, platform="wayland", qt_version="6.9.0", rss_kib=81920, final_kib=82432,
                        batch_ms=list(range(16, 176, 16)) if nav else [],
                        swap_ms=200, ready_ms=300, input_ms=302, response_ms=332, tab_ms=185 if count else 30, first_content_ms=40)
        rows = [sample(n, nav) for n, nav in ((0, False), (10000, False), (10000, True))
                for _ in range(3)]
        values = dict(startup_ms=200, interactive_ms=332, empty_tab_ms=30, large_tab_ms=185,
                      navigation_first_ms=40, navigation_full_ms=185)
        warmups = []
        for i, row in enumerate(rows):
            base = (1 + 8 * (i // 3)) * 10**9
            if i % 3 == 0:
                warmups.append(dict(start_ns=base, end_ns=base + 3 * 10**9,
                                    rows=row["rows"], navigation=row["navigation"]))
            start = base + (4 + i % 3) * 10**9
            if not row["rows"]:
                row.update(input_ns=start + 302_000_000, response_ns=start + 332_000_000)
            row.update(exec_ns=start, first_swap_ns=start + 200_000_000,
                       quit_requested_ns=start + 600_000_000, exit_observed_ns=start + 700_000_000)
        report = dict(quick=True, profile="wayland-opengl", reference=False, samples=rows,
                      binary_sha256="a"*64, warmups=warmups, values=values, exceeded=["large_tab_ms"])
        validate = cli.view_perf_oracle.validate_warm
        validate(report)
        for key in ("rss_kib", "final_kib", "quit_requested_ns", "exit_observed_ns"):
            with self.subTest(missing=key), self.assertRaises(ValueError):
                validate(report | dict(samples=[{k:v for k,v in rows[0].items() if k != key}, *rows[1:]]))
        fast = [r | dict(swap_ms=1, first_swap_ns=r["exec_ns"] + 1_000_000) for r in rows]
        validate(report | dict(samples=fast, values=values | dict(startup_ms=1)))
        with self.assertRaises(ValueError):
            validate(report | dict(samples=fast, values=values | dict(startup_ms=True)))
        for change in (dict(binary_sha256=""), dict(warmups=[]),
                       dict(warmups=[dict(warmups[0], end_ns=rows[0]["exec_ns"])] + warmups[1:]),
                       dict(samples=[rows[0], rows[0], *rows[2:]])):
            with self.assertRaises(ValueError):
                validate(report | change)
        for change in (dict(rows=False), dict(rows=0.0), dict(rss_kib=0), dict(final_kib=-1),
                       dict(rss_kib=True), dict(final_kib=1.5), dict(quit_requested_ns=True),
                       dict(exit_observed_ns=rows[0]["quit_requested_ns"]),
                       dict(window_dpr=1.5), dict(platform="offscreen"), dict(qt_version=""),
                       dict(first_swap_ns=rows[0]["first_swap_ns"] + 1),
                       dict(response_ns=rows[0]["quit_requested_ns"]), dict(response_ms=300), dict(input_ms=299, response_ms=329),
                       dict(response_ms=333), dict(input_ms=None)):
            with self.assertRaises(ValueError):
                validate(report | dict(samples=[rows[0] | change] + rows[1:]))
        with self.assertRaises(ValueError):
            validate(report | dict(values=values | dict(interactive_ms=300)))
        for mutation in (dict(reference=True), dict(samples=rows[:-1]), dict(exceeded=[]),
                         dict(samples=rows[:-1]+[dict(rows[-1], batch_ms=list(range(15,165,15)))]),
                         dict(values=values | dict(large_tab_ms=40)), dict(quick=False)):
            with self.assertRaises(ValueError):
                validate(report | mutation)
        for change in (dict(batch_ms=None), dict(first_content_ms=True), dict(first_content_ms=1),
                       dict(tab_ms=None), dict(navigation=False), dict(first_content_ms=195), dict(graphics_api="software"),
                       dict(gl_renderer=""), dict(tab_ms=float("nan"))):
            with self.assertRaises(ValueError):
                validate(report | dict(samples=rows[:-1]+[rows[-1] | change]))

    def test_unsafe_inventory_tracks_sources(self):
        report = subprocess.check_output(
            [sys.executable, "-B", "scripts/check-unsafe-rationale.py"], cwd=cli.ROOT, text=True)
        cli.audit_script("script:unsafe-rationale", report)
        count = int(report.split("sites=")[1].split()[0])
        for bad in ("", report * 2, report.replace("boundaries=2", "boundaries=1"),
                    *(report.replace(f"sites={count}", f"sites={n}") for n in (0, count-1, count+1))):
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                cli.audit_script("script:unsafe-rationale", bad)

    def test_must_use_evidence(self):
        ok = "PASS ENG-032 production targets=18 all features"
        old = ok
        ok += "\n" + old.replace("032", "046")
        cli.audit_script("script:must-use", ok)
        for bad in ("", old, ok.replace("18", "19", 1), ok.replace("18", "0"), ok.replace("all", "default"), ok + "\n" + ok):
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                cli.audit_script("script:must-use", bad)

    def test_action_measurements_require_both_directions_and_real_filter(self):
        small = dict(rows=10000, icons=100, list=200000001, menu=50000000, data=1000,
                     properties=80000000, rename=30000000)
        large = dict(rows=100000, typeahead=40000000, extend=50000001, close=40000000,
                     filter=70000000, before_remove=30000000, after_remove=60000000)
        samples = [small, large]
        results = view_actions.summarize(samples, 1)
        report = dict(profile="offscreen-software", samples_ns=samples, results=results)
        cli.audit_script("script:view-actions", json.dumps(report))
        self.assertEqual(sum(r["exceeded"] for r in results.values()), 3)
        for key in results:
            invalid = results | {key: results[key] | {"exceeded":not results[key]["exceeded"]}}
            with self.assertRaises(ValueError):
                cli.view_perf_oracle.validate_actions(report | dict(results=invalid), quick=True)
        for bad in [samples[::-1], [small, large | dict(before_remove=65000000)],
                    [small, large | dict(extend=True)], [small, large | dict(filter=1)]]:
            with self.assertRaises(ValueError):
                view_actions.summarize(bad, 1)
        cli.view_perf_oracle.validate_actions(report | dict(samples_ns=[small]*30+[large]*30), quick=False)

    def test_chapter_four_drift(self):
        spec = view_budgets.SPEC.read_text()
        rows = view_budgets.inventory(spec)
        self.assertEqual(len(rows), 59)
        for name in {view_budgets.SCROLL: None} | view_budgets.ACTIONS | view_budgets.BUDGETS | view_budgets.COPY | view_budgets.CPU:
            token = f"| {name} | {rows[name]} |"
            self.assertIn(token, spec)
            for replacement in (f"| {name} | other |", f"| missing | {rows[name]} |",
                                token + "\n" + token):
                with self.subTest(name=name), self.assertRaises(ValueError):
                    view_budgets.inventory(spec.replace(token, replacement))

    def test_exact_rust_probe_requires_complete_path_segments(self):
        def probes(path):
            return rules.probes("REQ-OPS-133", {"criteria": [
                {"verdict": "PASS", "probes": ["rust:hics-fm-qt:" + path]}
            ]})
        for path in ("check_delivery", "copy_job::cadence::tests::check_delivery"):
            self.assertEqual(probes(path), {"rust:hics-fm-qt:" + path})
        for path in ("tests:check_delivery", "a:::b", "::leading", "tests::", "a::::b"):
            with self.subTest(path=path), self.assertRaisesRegex(ValueError, "invalid probes"):
                probes(path)

    def test_inventory_rejects_missing_case_and_unreported_overrun(self):
        names = """copy_5k_small copy_large_sparse copy_hardlinks copy_xattr_acl copy_symlink
            copy_into_self copy_enospc move_cross_fs move_rename_atomic kill_mid_copy
            resume_after_crash undo_copy trash_roundtrip conflict_race cancel_at_10_50_90 fuzz_paths""".split()
        rows = ["EXECUTED "+name for name in names]
        rows.extend(["MEASURE seed=87 vfs_ns 120000000 cp_ns 80000000","COVERAGE §7.2 16"])
        text = "\n".join(rows)
        cli.audit_script("script:operation-inventory",text)
        for line in rows:
            with self.assertRaises(ValueError):
                cli.audit_script("script:operation-inventory",text.replace(line,""))
        for bad in ["120000001 cp_ns 80000000","120000000 cp_ns 79999999"]:
            with self.assertRaises(ValueError):
                cli.audit_script("script:operation-inventory",text.replace("120000000 cp_ns 80000000",bad))

    def test_navigation_uses_the_first_content_swap(self):
        rows = [dict(rows=n, navigation=i==2, recycled=i==3, swap_ms=99, ready_ms=110, input_ms=113, response_ms=233,
                     rss_kib=10000+n, final_kib=20000, tab_ms=120, frames=300,
                     scroll_ms=5010, low=0, high=1300, p99_ms=16.71, p99_saturated=False,
                     quit_requested_ns=100, exit_observed_ns=100000100,
                     longest_gap_ns=20000000, scroll_cpu_ns=501000000)
                for i,n in enumerate([0,10000,10000,100000])]
        report = dict(profile="offscreen-software", quick=True, samples=rows,
                      values=dict(navigation_ms=85,startup_ms=99,interactive_ms=233,
                                  empty_tab_ms=120,large_tab_ms=120,rss_delta_kib=100000,
                                  scroll_p99_ms=16.71),
                      limits=dict(navigation_ms=100,startup_ms=400,interactive_ms=400,
                                  empty_tab_ms=120,large_tab_ms=120,rss_delta_kib=61440,
                                  scroll_p99_ms=16.7),
                      exceeded=["rss_delta_kib","scroll_p99_ms"])
        nav = rows[2]
        nav.update(first_content_ms=85, tab_ms=320)
        thousand = [rows[0] | dict(rows=1000,startup_content_ms=105),
                    nav | dict(rows=1000,first_content_ms=80)]
        huge = [nav | dict(rows=100000, tab_ms=701)]
        report.update(thousand=thousand, large_nav=huge,
                      chapter_four=view_budgets.chapter_four(rows,thousand,huge,quick=True))
        for bad in ([], [nav], [huge[0] | dict(navigation=False)], [huge[0] | dict(tab_ms=700)]):
            with self.assertRaises(ValueError):
                cli.view_perf_oracle.validate(report | dict(large_nav=bad), quick=True)
        for gap, missed in [(50100000, 2), (50100001, 3)]:
            data = rows[:-1] + [rows[-1] | dict(p99_ms=16.7, longest_gap_ns=gap, scroll_ms=16000)]
            measured = view_budgets.chapter_four(data, thousand, huge, quick=True)
            self.assertEqual(measured[view_budgets.SCROLL]["missed"], missed)
            self.assertEqual(measured[view_budgets.SCROLL]["exceeded"], missed > 2)
        with self.assertRaises(ValueError):
            cli.view_perf_oracle.validate(report | dict(samples=rows[:-1] + [
                rows[-1] | dict(longest_gap_ns=50100001)]), quick=True)
        for name, measurement in report["chapter_four"].items():
            for field, bad in [("value", float("nan")), ("value",measurement["value"]+1),
                               ("limit",99999), ("unit","?"), ("exceeded",not measurement["exceeded"])]:
                changed = report["chapter_four"] | {name: measurement | {field: bad}}
                with self.subTest(name=name,field=field), self.assertRaises(ValueError):
                    cli.view_perf_oracle.validate(report | dict(chapter_four=changed), quick=True)
        for bad in [[], thousand[::-1], [thousand[0] | dict(startup_content_ms=10), thousand[1]]]:
            with self.assertRaises(ValueError):
                cli.view_perf_oracle.validate(report | dict(thousand=bad), quick=True)
        cli.audit_script("script:view-perf",json.dumps(report))
        full = report | dict(quick=False, large_nav=huge*30, thousand=thousand*30, samples=[rows[0]]*30 + rows[1:3]*30
                             + [rows[-1] | dict(scroll_ms=600000)])
        full["chapter_four"] = view_budgets.chapter_four(full["samples"],full["thousand"],full["large_nav"],quick=False)
        cli.view_perf_oracle.validate(full, quick=False)
        full["samples"][30] = rows[1] | dict(tab_ms=900)
        cli.view_perf_oracle.validate(full, quick=False)
        full["samples"].pop(30)
        with self.assertRaises(ValueError):
            cli.view_perf_oracle.validate(full, quick=False)
        for field in ("values","limits"):
            for key, value in report[field].items():
                with self.subTest(field=field,key=key), self.assertRaises(ValueError):
                    cli.audit_script("script:view-perf",json.dumps(
                        report | {field: report[field] | {key: value+1}}))
        with self.assertRaises(ValueError):
            cli.audit_script("script:view-perf",json.dumps(report | {"exceeded":[]}))
        for bad in (dict(swap_ms=float("nan")),dict(first_content_ms=0),dict(tab_ms=80),
                    dict(navigation=False),dict(first_content_ms=320)):
            rows[2] = nav | bad
            with self.assertRaises(ValueError):
                cli.audit_script("script:view-perf",json.dumps(report))

    def test_dense_grid_excludes_idle_frames(self):
        sample = dict(rows=5000, recycled=True, low=0, high=4999, loadedPages=150,
                      framesWith100Ready=100, visibleTiles=105, maxReadyVisible=110, scroll_ms=60000,
                      warm_kib=10000, peak_sample_kib=12000, final_kib=11000,
                      move100_ms=[10]*98+[25,40], move100_p99_ms=25, p99_ms=10)

        def audit(row):
            cli.audit_script("script:thumbnail-dense", json.dumps(row)
                             + "\nPASS grid 5000 cached images after warmup")

        audit(sample)
        for bad in (dict(move100_ms=[]), dict(move100_p99_ms=10),
                    dict(visibleTiles=99), dict(maxReadyVisible=99), dict(framesWith100Ready=99)):
            with self.assertRaises(ValueError):
                audit(sample | bad)

    def setUp(self):
        tmp=tempfile.TemporaryDirectory(dir=os.getenv("TMPDIR","/var/tmp"))
        self.addCleanup(tmp.cleanup)
        self.root=Path(tmp.name)

    def test_ip_and_incomplete_traces(self):
        trace=self.root/"trace"
        trace.write_text("")
        with self.assertRaises(ValueError):
            net.hits(trace)
        trace.write_text('1 execve("fixture", [], 0) = 0\n'
                         '2 sendmmsg(4, [{msg_name={sa_family=AF_INET6, ...}}], ...) = 1\n'
                         '2 sendto(4, "", 3, 0, {sa_family=AF_INET, ...}, 16) = -1\n'
                         '3 write(4<TCP:[127.0.0.1:99]>, "", 1) = 1\n'
                         '4 connect(5, {sa_family=AF_UNIX}, 12) = 0\n')
        self.assertEqual(net.hits(trace),["sendmmsg","sendto","write"])
        trace.write_text('1 execve("fixture", [], 0) = 0\n'
                         '2 socket(AF_INET6, SOCK_STREAM|SOCK_CLOEXEC, IPPROTO_TCP) = 78\n'
                         '2 connect(78, 0x1234, 28) = 0\n')
        self.assertEqual(net.hits(trace),["socket"])

    def test_zero_exit_cannot_replace_observations(self):
        for stage in ("progress","long-pause","long-cancel","interprogram","ux009-network","wayland","accessible-rows","a11y-orca","license-install","command-palette","keyboard","invariants","security","selection","visual-policy","cache-ui","governance","selection-anchor","naming","test-independence","space-preflight","thumbnail-isolation","thumbnail-fail","thumbnail-concurrency","thumbnail-budget","thumbnail-media","thumbnail-notifications","thumbnail-render-space","text-preview","block-on","qml-registry","qml-single","symlink-fail","config-preserve","contrast","test-sleep","plural-other","comment-code","sec-009","sec-008","sec-005","sec-003","sec-004","sec-006","sec-002","sec-007","sec-026","sec-100","sec-141","sec-080","sec-081","sec-143","sec-144","sec-142","undo-confirm","sec-140","api-010","api-060","arc-001","api-015","api-013","api-032","test-names","deprecation","sec-082","sec-084","vfs-004","test-083","eng-043","eng-016","api-014","sec-023","unknown"):
            with self.subTest(stage=stage),self.assertRaises(ValueError):
                cli.audit_script("script:"+stage,"PASS")
        lines=["PASS network controls: TCP, UDP4/6 sendto+sendmsg, UNIX"]+[
            "PASS network session: "+case for case in net.CASES]
        cli.audit_script("script:ux009-network","\n".join(lines))
        for line in lines:
            with self.assertRaises(ValueError):
                cli.audit_script("script:ux009-network","\n".join(x for x in lines if x!=line))
        wayland=["PASS wayland x11-refused","PASS wayland no-session-refused",
                 "PASS wayland labwc policy clipboard+primary",
                 "PASS wayland weston app foreign paste keyboard copy",
                 "PASS wayland weston app foreign paste context cut",
                 "PASS wayland app filename paste route",
                 "PASS wayland hyprland policy clipboard+primary",
                 "PASS wayland acceptance complete"]
        cli.audit_script("script:wayland","\n".join(wayland))
        for line in wayland:
            with self.assertRaises(ValueError):
                cli.audit_script("script:wayland","\n".join(x for x in wayland if x!=line))
        accessible=["PASS en accessible rows, toolbar roles, focus, filter, rounded metadata and paste announcements",
                    "PASS ru accessible rows, toolbar roles, focus, filter, rounded metadata and paste announcements",
                    "PASS en coalesced cursor and folder speech","PASS ru coalesced cursor and folder speech"]
        cli.audit_script("script:accessible-rows","\n".join(accessible))
        for line in accessible:
            with self.assertRaises(ValueError):
                cli.audit_script("script:accessible-rows","\n".join(x for x in accessible if x!=line))
        cli.audit_script("script:license-install","PASS license component installation")
        with self.assertRaises(ValueError):
            cli.audit_script("script:license-install","PASS license component")
        with self.assertRaises(ValueError):
            cli.audit_script("script:license-install",
                             "PASS license component installation\nTraceback (most recent call last):")
        orca=[f"PASS step {number} [1.0s]: [speech]" for number in range(1,13)]+[
                  "PASS §5.3 Orca scenario"]
        cli.audit_script("script:a11y-orca","\n".join(orca))
        for line in orca:
            with self.assertRaises(ValueError):
                cli.audit_script("script:a11y-orca","\n".join(x for x in orca if x!=line))
        with self.assertRaises(ValueError):
            cli.audit_script("script:a11y-orca","\n".join(orca[:-2]+orca[-1:]))
        with self.assertRaises(ValueError):
            cli.audit_script("script:a11y-orca","\n".join(orca+["FAIL step 12"]))
        palette=["PASS command palette"]*3+["PASS command palette zoom via keyboard and reset via pointer"]*2+[
            "PASS command palette routes"]*2+["PASS F11 and command palette fullscreen"]*2
        cli.audit_script("script:command-palette","\n".join(palette))
        with self.assertRaises(ValueError):
            cli.audit_script("script:command-palette","\n".join(palette[:-1]))
        keyboard=["PASS REQ-KBD-005 x: ok","PASS REQ-KBD-009 x: ok","PASS REQ-KBD-010 x: ok",
                  "PASS REQ-KBD-017 x: ok","PASS REQ-KBD-040 x: ok","PASS REQ-KBD-046 x: ok",
                  "PASS REQ-KBD-068 x: ok","PASS REQ-KBD-069 x: ok","PASS REQ-KBD-070 x: ok",
                  "PASS REQ-A11Y-015 x: ok","PASS REQ-A11Y-017 x: ok","PASS REQ-A11Y-030 x: ok",
                  "PASS REQ-A11Y-032 x: ok","PASS REQ-A11Y-035 x: ok","PASS REQ-A11Y-036 x: ok",
                  "PASS REQ-A11Y-037 x: ok","PASS REQ-A11Y-038 x: ok","PASS REQ-UX-008 x: ok",
                  "PASS REQ-UX-025 x: ok","PASS REQ-VIEW-114 x: ok",
                  "SUMMARY keyboard/a11y: 93 PASS, 0 FAIL/GAP; 11 keyboard, 12 accessibility, 3 localization/ux/view ids covered"]
        cli.audit_script("script:keyboard","\n".join(keyboard))
        for line in keyboard[:-1]:
            with self.assertRaises(ValueError):
                cli.audit_script("script:keyboard","\n".join(x for x in keyboard if x!=line))
        with self.assertRaises(ValueError):
            cli.audit_script("script:keyboard","\n".join(keyboard+["FAIL REQ-KBD-005 x: bad"]))
        inv_ids=("REQ-UI-050","REQ-VIEW-201","REQ-THM-042","REQ-THM-045","REQ-SRC-020",
                 "REQ-TEST-004","REQ-TEST-005","REQ-TEST-076","REQ-TEST-081",
                 "REQ-TEST-130","REQ-A11Y-001")
        invariants=[f"PASS {key} x: ok" for key in inv_ids]+["SUMMARY invariants: 11 PASS, 0 FAIL/GAP; 11 ids covered"]
        cli.audit_script("script:invariants","\n".join(invariants))
        for line in invariants[:-1]:
            with self.assertRaises(ValueError):
                cli.audit_script("script:invariants","\n".join(x for x in invariants if x!=line))
        with self.assertRaises(ValueError):
            cli.audit_script("script:invariants","\n".join(invariants+["FAIL REQ-OPS-132 x: bad"]))
        sec_ids=("REQ-SEC-027",)
        security=[f"PASS {key} x: ok" for key in sec_ids]+["SUMMARY security/vfs: 1 PASS, 0 FAIL/GAP; 1 ids covered"]
        cli.audit_script("script:security","\n".join(security))
        for line in security[:-1]:
            with self.assertRaises(ValueError):
                cli.audit_script("script:security","\n".join(x for x in security if x!=line))
        with self.assertRaises(ValueError):
            cli.audit_script("script:security","\n".join(security+["FAIL REQ-SEC-020 x: bad"]))
        sel_ids=("REQ-SEL-012","REQ-SEL-013","REQ-SEL-044","REQ-SEL-045","REQ-SEL-061","REQ-SEL-062",
                 "REQ-SEL-081","REQ-SEL-089","REQ-SEL-910","REQ-SEL-911","REQ-SEL-920","REQ-SEL-921",
                 "REQ-SEL-922","REQ-SEL-923","REQ-SEL-924","REQ-SEL-941","REQ-SEL-957","REQ-SEL-958",
                 "REQ-SEL-959","REQ-SEL-960")
        selection=[f"PASS {key} x: ok" for key in sel_ids]+["SUMMARY selection/menu: 20 PASS, 0 FAIL/GAP; 20 ids covered"]
        cli.audit_script("script:selection","\n".join(selection))
        for line in selection[:-1]:
            with self.assertRaises(ValueError):
                cli.audit_script("script:selection","\n".join(x for x in selection if x!=line))
        with self.assertRaises(ValueError):
            cli.audit_script("script:selection","\n".join(selection+["FAIL REQ-SEL-012 x: bad"]))
        visual_policy=["PASS REQ-TEST-132 cold/warm verdict equal","SUMMARY visual-policy: 1 PASS, 0 FAIL/GAP; 1 ids covered"]
        cli.audit_script("script:visual-policy","\n".join(visual_policy))
        with self.assertRaises(ValueError):
            cli.audit_script("script:visual-policy","\n".join(visual_policy[:-1]))
        with self.assertRaises(ValueError):
            cli.audit_script("script:visual-policy","\n".join(visual_policy+["FAIL REQ-TEST-132 x: bad"]))
        cache_ids=("REQ-THM-151",)
        cache=[f"PASS {key} x: ok" for key in cache_ids]+["SUMMARY cache-ui: 5 PASS, 0 FAIL/GAP; 1 ids covered"]
        cli.audit_script("script:cache-ui","\n".join(cache))
        with self.assertRaises(ValueError):
            cli.audit_script("script:cache-ui","\n".join(cache[:-1]))
        with self.assertRaises(ValueError):
            cli.audit_script("script:cache-ui","\n".join(cache+["FAIL REQ-THM-151 x: bad"]))
        for suffix, count in (("012", 3), ("034", 14), ("038", 7)):
            stage = "script:governance" + ("" if suffix == "012" else "-" + suffix)
            key = "REQ-ENG-" + suffix
            self.assertIn(stage, rules.plan(key, {"criteria": []}, [])["stages"])
            markers = cli.GOVERNANCE_CHECKS[stage]
            self.assertEqual(len(set(markers)), count)
            self.assertTrue(markers[0].startswith(key + " "))
            gov = [f"PASS {marker}: ok" for marker in markers]
            gov.append(f"SUMMARY governance: {count} PASS, 0 FAIL/GAP; 1 ids covered")
            cli.audit_script(stage, "\n".join(gov))
            for bad in (gov[:-1], gov[1:], gov + [gov[-1]], gov + ["FAIL x"],
                        [gov[1], *gov[1:]], [gov[0].replace(key, "REQ-ENG-099"), *gov[1:]]):
                with self.assertRaises(ValueError):
                    cli.audit_script(stage, "\n".join(bad))
        anchor_lines=["PASS REQ-UI-032 x: ok","SUMMARY selection-anchor: 2 PASS, 0 FAIL/GAP; 1 ids covered"]
        cli.audit_script("script:selection-anchor","\n".join(anchor_lines))
        with self.assertRaises(ValueError):
            cli.audit_script("script:selection-anchor","\n".join(anchor_lines[:-1]))
        with self.assertRaises(ValueError):
            cli.audit_script("script:selection-anchor","\n".join(anchor_lines+["FAIL REQ-UI-032 x: bad"]))
        naming=["PASS REQ-ENG-044 x: ok","SUMMARY naming: 2 PASS, 0 FAIL/GAP; 1 ids covered"]
        cli.audit_script("script:naming","\n".join(naming))
        with self.assertRaises(ValueError):
            cli.audit_script("script:naming","\n".join(naming[:-1]))
        with self.assertRaises(ValueError):
            cli.audit_script("script:naming","\n".join(naming+["FAIL REQ-ENG-044 x: bad"]))
        ind=["PASS REQ-TEST-083 x: ok","SUMMARY test-independence: 2 PASS, 0 FAIL/GAP; 1 ids covered"]
        cli.audit_script("script:test-independence","\n".join(ind))
        with self.assertRaises(ValueError):
            cli.audit_script("script:test-independence","\n".join(ind[:-1]))
        with self.assertRaises(ValueError):
            cli.audit_script("script:test-independence","\n".join(ind+["FAIL REQ-TEST-083 x: bad"]))
        space=["PASS REQ-OPS-130 x: ok","SUMMARY space-preflight: 2 PASS, 0 FAIL/GAP; 1 ids covered"]
        cli.audit_script("script:space-preflight","\n".join(space))
        with self.assertRaises(ValueError):
            cli.audit_script("script:space-preflight","\n".join(space[:-1]))
        with self.assertRaises(ValueError):
            cli.audit_script("script:space-preflight","\n".join(space+["FAIL REQ-OPS-130 x: bad"]))
        iso=["PASS REQ-THM-152 x: ok","SUMMARY thumbnail-isolation: 2 PASS, 0 FAIL/GAP; 1 ids covered"]
        cli.audit_script("script:thumbnail-isolation","\n".join(iso))
        with self.assertRaises(ValueError):
            cli.audit_script("script:thumbnail-isolation","\n".join(iso[:-1]))
        with self.assertRaises(ValueError):
            cli.audit_script("script:thumbnail-isolation","\n".join(iso+["FAIL REQ-THM-152 x: bad"]))
        tf=["PASS REQ-THM-251 x: ok","SUMMARY thumbnail-fail: 2 PASS, 0 FAIL/GAP; 1 ids covered"]
        cli.audit_script("script:thumbnail-fail","\n".join(tf))
        with self.assertRaises(ValueError):
            cli.audit_script("script:thumbnail-fail","\n".join(tf[:-1]))
        with self.assertRaises(ValueError):
            cli.audit_script("script:thumbnail-fail","\n".join(tf+["FAIL REQ-THM-251 x: bad"]))
        tc=["PASS REQ-THM-058 x: ok","SUMMARY thumbnail-concurrency: 2 PASS, 0 FAIL/GAP; 1 ids covered"]
        cli.audit_script("script:thumbnail-concurrency","\n".join(tc))
        with self.assertRaises(ValueError):
            cli.audit_script("script:thumbnail-concurrency","\n".join(tc[:-1]))
        with self.assertRaises(ValueError):
            cli.audit_script("script:thumbnail-concurrency","\n".join(tc+["FAIL REQ-THM-058 x: bad"]))
        tb=["PASS REQ-THM-064 x: ok","SUMMARY thumbnail-budget: 2 PASS, 0 FAIL/GAP; 1 ids covered"]
        cli.audit_script("script:thumbnail-budget","\n".join(tb))
        with self.assertRaises(ValueError):
            cli.audit_script("script:thumbnail-budget","\n".join(tb[:-1]))
        with self.assertRaises(ValueError):
            cli.audit_script("script:thumbnail-budget","\n".join(tb+["FAIL REQ-THM-064 x: bad"]))
        tp=["PASS REQ-THM-044 x: ok","SUMMARY text-preview: 2 PASS, 0 FAIL/GAP; 1 ids covered"]
        cli.audit_script("script:text-preview","\n".join(tp))
        with self.assertRaises(ValueError):
            cli.audit_script("script:text-preview","\n".join(tp[:-1]))
        with self.assertRaises(ValueError):
            cli.audit_script("script:text-preview","\n".join(tp+["FAIL REQ-THM-044 x: bad"]))
        bo=["PASS REQ-ENG-061 x: ok","SUMMARY block-on: 2 PASS, 0 FAIL/GAP; 1 ids covered"]
        cli.audit_script("script:block-on","\n".join(bo))
        with self.assertRaises(ValueError):
            cli.audit_script("script:block-on","\n".join(bo[:-1]))
        with self.assertRaises(ValueError):
            cli.audit_script("script:block-on","\n".join(bo+["FAIL REQ-ENG-061 x: bad"]))
        qr=["PASS REQ-ENG-069 x: ok","SUMMARY qml-registry: 2 PASS, 0 FAIL/GAP; 1 ids covered"]
        cli.audit_script("script:qml-registry","\n".join(qr))
        with self.assertRaises(ValueError):
            cli.audit_script("script:qml-registry","\n".join(qr[:-1]))
        with self.assertRaises(ValueError):
            cli.audit_script("script:qml-registry","\n".join(qr+["FAIL REQ-ENG-069 x: bad"]))
        qs=["PASS REQ-ENG-068 x: ok","SUMMARY qml-single: 2 PASS, 0 FAIL/GAP; 1 ids covered"]
        cli.audit_script("script:qml-single","\n".join(qs))
        with self.assertRaises(ValueError):
            cli.audit_script("script:qml-single","\n".join(qs[:-1]))
        with self.assertRaises(ValueError):
            cli.audit_script("script:qml-single","\n".join(qs+["FAIL REQ-ENG-068 x: bad"]))
        sf=["PASS REQ-THM-090 x: ok","SUMMARY symlink-fail: 2 PASS, 0 FAIL/GAP; 1 ids covered"]
        cli.audit_script("script:symlink-fail","\n".join(sf))
        with self.assertRaises(ValueError):
            cli.audit_script("script:symlink-fail","\n".join(sf[:-1]))
        with self.assertRaises(ValueError):
            cli.audit_script("script:symlink-fail","\n".join(sf+["FAIL REQ-THM-090 x: bad"]))
        cp=["PASS REQ-ENG-163 x: ok","SUMMARY config-preserve: 2 PASS, 0 FAIL/GAP; 1 ids covered"]
        cli.audit_script("script:config-preserve","\n".join(cp))
        with self.assertRaises(ValueError):
            cli.audit_script("script:config-preserve","\n".join(cp[:-1]))
        with self.assertRaises(ValueError):
            cli.audit_script("script:config-preserve","\n".join(cp+["FAIL REQ-ENG-163 x: bad"]))
        ct=["PASS REQ-A11Y-029 x: ok","SUMMARY contrast: 2 PASS, 0 FAIL/GAP; 1 ids covered"]
        cli.audit_script("script:contrast","\n".join(ct))
        with self.assertRaises(ValueError):
            cli.audit_script("script:contrast","\n".join(ct[:-1]))
        with self.assertRaises(ValueError):
            cli.audit_script("script:contrast","\n".join(ct+["FAIL REQ-A11Y-029 x: bad"]))
        ts=["PASS REQ-ENG-104 x: ok","SUMMARY test-sleep: 2 PASS, 0 FAIL/GAP; 1 ids covered"]
        cli.audit_script("script:test-sleep","\n".join(ts))
        with self.assertRaises(ValueError):
            cli.audit_script("script:test-sleep","\n".join(ts[:-1]))
        with self.assertRaises(ValueError):
            cli.audit_script("script:test-sleep","\n".join(ts+["FAIL REQ-ENG-104 x: bad"]))
        po=["PASS REQ-I18N-009 x: ok","SUMMARY plural-other: 2 PASS, 0 FAIL/GAP; 1 ids covered"]
        cli.audit_script("script:plural-other","\n".join(po))
        with self.assertRaises(ValueError):
            cli.audit_script("script:plural-other","\n".join(po[:-1]))
        with self.assertRaises(ValueError):
            cli.audit_script("script:plural-other","\n".join(po+["FAIL REQ-I18N-009 x: bad"]))
        cc=["PASS REQ-ENG-095 x: ok","SUMMARY comment-code: 2 PASS, 0 FAIL/GAP; 1 ids covered"]
        cli.audit_script("script:comment-code","\n".join(cc))
        with self.assertRaises(ValueError):
            cli.audit_script("script:comment-code","\n".join(cc[:-1]))
        with self.assertRaises(ValueError):
            cli.audit_script("script:comment-code","\n".join(cc+["FAIL REQ-ENG-095 x: bad"]))
        s9=["PASS REQ-SEC-009 x: ok","SUMMARY sec-009: 2 PASS, 0 FAIL/GAP; 1 ids covered"]
        cli.audit_script("script:sec-009","\n".join(s9))
        with self.assertRaises(ValueError):
            cli.audit_script("script:sec-009","\n".join(s9[:-1]))
        with self.assertRaises(ValueError):
            cli.audit_script("script:sec-009","\n".join(s9+["FAIL REQ-SEC-009 x: bad"]))
        s8=["PASS REQ-SEC-008 x: ok","SUMMARY sec-008: 2 PASS, 0 FAIL/GAP; 1 ids covered"]
        cli.audit_script("script:sec-008","\n".join(s8))
        with self.assertRaises(ValueError):
            cli.audit_script("script:sec-008","\n".join(s8[:-1]))
        with self.assertRaises(ValueError):
            cli.audit_script("script:sec-008","\n".join(s8+["FAIL REQ-SEC-008 x: bad"]))
        s5=["PASS REQ-SEC-005 x: ok","SUMMARY sec-005: 2 PASS, 0 FAIL/GAP; 1 ids covered"]
        cli.audit_script("script:sec-005","\n".join(s5))
        with self.assertRaises(ValueError):
            cli.audit_script("script:sec-005","\n".join(s5[:-1]))
        with self.assertRaises(ValueError):
            cli.audit_script("script:sec-005","\n".join(s5+["FAIL REQ-SEC-005 x: bad"]))
        s3=["PASS REQ-SEC-003 x: ok","SUMMARY sec-003: 2 PASS, 0 FAIL/GAP; 1 ids covered"]
        cli.audit_script("script:sec-003","\n".join(s3))
        with self.assertRaises(ValueError):
            cli.audit_script("script:sec-003","\n".join(s3[:-1]))
        with self.assertRaises(ValueError):
            cli.audit_script("script:sec-003","\n".join(s3+["FAIL REQ-SEC-003 x: bad"]))
        s4=["PASS REQ-SEC-004 x: ok","SUMMARY sec-004: 2 PASS, 0 FAIL/GAP; 1 ids covered"]
        cli.audit_script("script:sec-004","\n".join(s4))
        with self.assertRaises(ValueError):
            cli.audit_script("script:sec-004","\n".join(s4[:-1]))
        with self.assertRaises(ValueError):
            cli.audit_script("script:sec-004","\n".join(s4+["FAIL REQ-SEC-004 x: bad"]))
        s6=["PASS REQ-SEC-006 x: ok","SUMMARY sec-006: 2 PASS, 0 FAIL/GAP; 1 ids covered"]
        cli.audit_script("script:sec-006","\n".join(s6))
        with self.assertRaises(ValueError):
            cli.audit_script("script:sec-006","\n".join(s6[:-1]))
        with self.assertRaises(ValueError):
            cli.audit_script("script:sec-006","\n".join(s6+["FAIL REQ-SEC-006 x: bad"]))
        s2=["PASS REQ-SEC-002 x: ok","SUMMARY sec-002: 2 PASS, 0 FAIL/GAP; 1 ids covered"]
        cli.audit_script("script:sec-002","\n".join(s2))
        with self.assertRaises(ValueError):
            cli.audit_script("script:sec-002","\n".join(s2[:-1]))
        with self.assertRaises(ValueError):
            cli.audit_script("script:sec-002","\n".join(s2+["FAIL REQ-SEC-002 x: bad"]))
        s7=["PASS REQ-SEC-007 x: ok","SUMMARY sec-007: 2 PASS, 0 FAIL/GAP; 1 ids covered"]
        cli.audit_script("script:sec-007","\n".join(s7))
        with self.assertRaises(ValueError):
            cli.audit_script("script:sec-007","\n".join(s7[:-1]))
        with self.assertRaises(ValueError):
            cli.audit_script("script:sec-007","\n".join(s7+["FAIL REQ-SEC-007 x: bad"]))
        s26=["PASS REQ-SEC-026 x: ok","SUMMARY sec-026: 2 PASS, 0 FAIL/GAP; 1 ids covered"]
        cli.audit_script("script:sec-026","\n".join(s26))
        with self.assertRaises(ValueError):
            cli.audit_script("script:sec-026","\n".join(s26[:-1]))
        with self.assertRaises(ValueError):
            cli.audit_script("script:sec-026","\n".join(s26+["FAIL REQ-SEC-026 x: bad"]))
        s100=["PASS REQ-SEC-100 x: ok","SUMMARY sec-100: 2 PASS, 0 FAIL/GAP; 1 ids covered"]
        cli.audit_script("script:sec-100","\n".join(s100))
        with self.assertRaises(ValueError):
            cli.audit_script("script:sec-100","\n".join(s100[:-1]))
        with self.assertRaises(ValueError):
            cli.audit_script("script:sec-100","\n".join(s100+["FAIL REQ-SEC-100 x: bad"]))
        s141=["PASS REQ-SEC-141 x: ok","SUMMARY sec-141: 2 PASS, 0 FAIL/GAP; 1 ids covered"]
        cli.audit_script("script:sec-141","\n".join(s141))
        with self.assertRaises(ValueError):
            cli.audit_script("script:sec-141","\n".join(s141[:-1]))
        with self.assertRaises(ValueError):
            cli.audit_script("script:sec-141","\n".join(s141+["FAIL REQ-SEC-141 x: bad"]))
        s80=["PASS REQ-SEC-080 x: ok","SUMMARY sec-080: 2 PASS, 0 FAIL/GAP; 1 ids covered"]
        cli.audit_script("script:sec-080","\n".join(s80))
        with self.assertRaises(ValueError):
            cli.audit_script("script:sec-080","\n".join(s80[:-1]))
        with self.assertRaises(ValueError):
            cli.audit_script("script:sec-080","\n".join(s80+["FAIL REQ-SEC-080 x: bad"]))
        s81=["PASS REQ-SEC-081 x: ok","SUMMARY sec-081: 2 PASS, 0 FAIL/GAP; 1 ids covered"]
        cli.audit_script("script:sec-081","\n".join(s81))
        with self.assertRaises(ValueError):
            cli.audit_script("script:sec-081","\n".join(s81[:-1]))
        with self.assertRaises(ValueError):
            cli.audit_script("script:sec-081","\n".join(s81+["FAIL REQ-SEC-081 x: bad"]))
        s143=["PASS REQ-SEC-143 x: ok","SUMMARY sec-143: 2 PASS, 0 FAIL/GAP; 1 ids covered"]
        cli.audit_script("script:sec-143","\n".join(s143))
        with self.assertRaises(ValueError):
            cli.audit_script("script:sec-143","\n".join(s143[:-1]))
        with self.assertRaises(ValueError):
            cli.audit_script("script:sec-143","\n".join(s143+["FAIL REQ-SEC-143 x: bad"]))
        s144=["PASS REQ-SEC-144 x: ok","SUMMARY sec-144: 2 PASS, 0 FAIL/GAP; 1 ids covered"]
        cli.audit_script("script:sec-144","\n".join(s144))
        with self.assertRaises(ValueError):
            cli.audit_script("script:sec-144","\n".join(s144[:-1]))
        with self.assertRaises(ValueError):
            cli.audit_script("script:sec-144","\n".join(s144+["FAIL REQ-SEC-144 x: bad"]))
        s142=["PASS REQ-SEC-142 x: ok","SUMMARY sec-142: 2 PASS, 0 FAIL/GAP; 1 ids covered"]
        cli.audit_script("script:sec-142","\n".join(s142))
        with self.assertRaises(ValueError):
            cli.audit_script("script:sec-142","\n".join(s142[:-1]))
        with self.assertRaises(ValueError):
            cli.audit_script("script:sec-142","\n".join(s142+["FAIL REQ-SEC-142 x: bad"]))
        uc=["PASS REQ-OPS-082 x: ok","SUMMARY undo-confirm: 2 PASS, 0 FAIL/GAP; 1 ids covered"]
        cli.audit_script("script:undo-confirm","\n".join(uc))
        with self.assertRaises(ValueError):
            cli.audit_script("script:undo-confirm","\n".join(uc[:-1]))
        with self.assertRaises(ValueError):
            cli.audit_script("script:undo-confirm","\n".join(uc+["FAIL REQ-OPS-082 x: bad"]))
        s140=["PASS REQ-SEC-140 explicit DAV transfer with journal",
              "PASS REQ-SEC-140 IP socket count matches fixture",
              "MEASURE DAV sockets=5 accepted=5 receipts=10",
              "SUMMARY sec-140: 2 PASS, 0 FAIL/GAP; 1 ids covered"]
        with self.assertRaises(ValueError):
            cli.audit_script("script:sec-140","\n".join(s140).replace("accepted=5","accepted=4"))
        cli.audit_script("script:sec-140","\n".join(s140))
        with self.assertRaises(ValueError):
            cli.audit_script("script:sec-140","\n".join(s140[:-1]))
        with self.assertRaises(ValueError):
            cli.audit_script("script:sec-140","\n".join(s140+["FAIL REQ-SEC-140 x: bad"]))
        a10=["PASS REQ-API-010 x: ok","SUMMARY api-010: 2 PASS, 0 FAIL/GAP; 1 ids covered"]
        cli.audit_script("script:api-010","\n".join(a10))
        with self.assertRaises(ValueError):
            cli.audit_script("script:api-010","\n".join(a10[:-1]))
        with self.assertRaises(ValueError):
            cli.audit_script("script:api-010","\n".join(a10+["FAIL REQ-API-010 x: bad"]))
        a60=["PASS REQ-API-060 x: ok","SUMMARY api-060: 2 PASS, 0 FAIL/GAP; 1 ids covered"]
        cli.audit_script("script:api-060","\n".join(a60))
        with self.assertRaises(ValueError):
            cli.audit_script("script:api-060","\n".join(a60[:-1]))
        with self.assertRaises(ValueError):
            cli.audit_script("script:api-060","\n".join(a60+["FAIL REQ-API-060 x: bad"]))
        a1=["PASS REQ-ARC-001 x: ok","SUMMARY arc-001: 2 PASS, 0 FAIL/GAP; 1 ids covered"]
        cli.audit_script("script:arc-001","\n".join(a1))
        with self.assertRaises(ValueError):
            cli.audit_script("script:arc-001","\n".join(a1[:-1]))
        with self.assertRaises(ValueError):
            cli.audit_script("script:arc-001","\n".join(a1+["FAIL REQ-ARC-001 x: bad"]))
        a15=["PASS REQ-API-015 x: ok","SUMMARY api-015: 2 PASS, 0 FAIL/GAP; 1 ids covered"]
        cli.audit_script("script:api-015","\n".join(a15))
        with self.assertRaises(ValueError):
            cli.audit_script("script:api-015","\n".join(a15[:-1]))
        with self.assertRaises(ValueError):
            cli.audit_script("script:api-015","\n".join(a15+["FAIL REQ-API-015 x: bad"]))
        a13=["PASS REQ-API-013 x: ok","SUMMARY api-013: 2 PASS, 0 FAIL/GAP; 1 ids covered"]
        cli.audit_script("script:api-013","\n".join(a13))
        with self.assertRaises(ValueError):
            cli.audit_script("script:api-013","\n".join(a13[:-1]))
        with self.assertRaises(ValueError):
            cli.audit_script("script:api-013","\n".join(a13+["FAIL REQ-API-013 x: bad"]))
        a32=["PASS REQ-UI-032 x: ok","SUMMARY api-032: 2 PASS, 0 FAIL/GAP; 1 ids covered"]
        cli.audit_script("script:api-032","\n".join(a32))
        with self.assertRaises(ValueError):
            cli.audit_script("script:api-032","\n".join(a32[:-1]))
        with self.assertRaises(ValueError):
            cli.audit_script("script:api-032","\n".join(a32+["FAIL REQ-UI-032 x: bad"]))
        tn=["PASS REQ-ENG-045 x: ok","SUMMARY test-names: 2 PASS, 0 FAIL/GAP; 1 ids covered"]
        cli.audit_script("script:test-names","\n".join(tn))
        with self.assertRaises(ValueError):
            cli.audit_script("script:test-names","\n".join(tn[:-1]))
        with self.assertRaises(ValueError):
            cli.audit_script("script:test-names","\n".join(tn+["FAIL REQ-ENG-045 x: bad"]))
        dep=["PASS REQ-API-126 x: ok","SUMMARY deprecation: 2 PASS, 0 FAIL/GAP; 1 ids covered"]
        cli.audit_script("script:deprecation","\n".join(dep))
        with self.assertRaises(ValueError):
            cli.audit_script("script:deprecation","\n".join(dep[:-1]))
        with self.assertRaises(ValueError):
            cli.audit_script("script:deprecation","\n".join(dep+["FAIL REQ-API-126 x: bad"]))
        s82=["PASS REQ-SEC-082 x: ok","SUMMARY sec-082: 2 PASS, 0 FAIL/GAP; 1 ids covered"]
        cli.audit_script("script:sec-082","\n".join(s82))
        with self.assertRaises(ValueError):
            cli.audit_script("script:sec-082","\n".join(s82[:-1]))
        with self.assertRaises(ValueError):
            cli.audit_script("script:sec-082","\n".join(s82+["FAIL REQ-SEC-082 x: bad"]))
        s84=[f"PASS REQ-SEC-084 {name}: ok" for name in sorted(cli.SEC084_CHECKS)]
        s84.append("SUMMARY sec-084: 33 PASS, 0 FAIL/GAP; 1 ids covered")
        cli.audit_script("script:sec-084","\n".join(s84))
        for bad in (s84[:-1], s84+["FAIL REQ-SEC-084 x: bad"], s84[1:],
                    [s84[1]]+s84[1:], [r for r in s84 if "-gvfs:" not in r],
                    ["PASS REQ-SEC-084 x: ok","SUMMARY sec-084: 2 PASS, 0 FAIL/GAP; 1 ids covered"]):
            with self.assertRaises(ValueError):
                cli.audit_script("script:sec-084","\n".join(bad))
        v4=["PASS REQ-VFS-004 x: ok","SUMMARY vfs-004: 2 PASS, 0 FAIL/GAP; 1 ids covered"]
        cli.audit_script("script:vfs-004","\n".join(v4))
        with self.assertRaises(ValueError):
            cli.audit_script("script:vfs-004","\n".join(v4[:-1]))
        with self.assertRaises(ValueError):
            cli.audit_script("script:vfs-004","\n".join(v4+["FAIL REQ-VFS-004 x: bad"]))
        tn=["PASS REQ-THM-029 thumbnail-model-notification-batches: ok",
            "SUMMARY thumbnail-render: 1 PASS, 0 FAIL/GAP; 1 ids covered"]
        cli.audit_script("script:thumbnail-notifications","\n".join(tn))
        with self.assertRaises(ValueError):
            cli.audit_script("script:thumbnail-notifications","\n".join(tn[:-1]))
        with self.assertRaises(ValueError):
            cli.audit_script("script:thumbnail-notifications","\n".join(tn+["FAIL REQ-THM-029 x: bad"]))
        tm=["PASS REQ-THM-073 mediaplayer-route-video: ok","PASS REQ-THM-073 mediaplayer-route-audio: ok",
            "PASS REQ-THM-073 sparse-4gib-no-full-load: ok","PASS REQ-THM-073 no-source-helper-sparse: ok",
            "PASS REQ-THM-073 invalid-media-error-action: ok","PASS REQ-THM-073 open-external-action: ok",
            "SUMMARY thumbnail-media: 7 PASS, 0 FAIL/GAP; 1 id covered (THM-073)"]
        cli.audit_script("script:thumbnail-media","\n".join(tm))
        with self.assertRaises(ValueError):
            cli.audit_script("script:thumbnail-media","\n".join(tm[:-1]))
        with self.assertRaises(ValueError):
            cli.audit_script("script:thumbnail-media","\n".join(tm+["FAIL REQ-THM-073 x: bad"]))
        trs=["PASS REQ-THM-071 space-measurement-complete: 5 measured opens",
             "PASS REQ-THM-071 space-to-first-image-frame-60ms: max=30.000 ms <= 60.000 ms",
             "PASS REQ-THM-071 cached-color-reaches-settled-frame: all 5 settled frames show cached lime",
             "SUMMARY thumbnail-render: 3 PASS, 0 FAIL/GAP; 1 ids covered"]
        cli.audit_script("script:thumbnail-render-space","\n".join(trs))
        with self.assertRaises(ValueError):
            cli.audit_script("script:thumbnail-render-space","\n".join(trs[:-1]))
        with self.assertRaises(ValueError):
            cli.audit_script("script:thumbnail-render-space","\n".join(trs[:1]+["PASS REQ-THM-071 space-to-first-image-frame-60ms: max=61.000 ms <= 60.000 ms"]+trs[2:]))
        t83=["PASS REQ-TEST-083 x: ok","SUMMARY test-083: 2 PASS, 0 FAIL/GAP; 1 ids covered"]
        cli.audit_script("script:test-083","\n".join(t83))
        with self.assertRaises(ValueError):
            cli.audit_script("script:test-083","\n".join(t83[:-1]))
        with self.assertRaises(ValueError):
            cli.audit_script("script:test-083","\n".join(t83+["FAIL REQ-TEST-083 x: bad"]))
        e43=["PASS REQ-ENG-043 x: ok","SUMMARY eng-043: 2 PASS, 0 FAIL/GAP; 1 ids covered"]
        cli.audit_script("script:eng-043","\n".join(e43))
        with self.assertRaises(ValueError):
            cli.audit_script("script:eng-043","\n".join(e43[:-1]))
        with self.assertRaises(ValueError):
            cli.audit_script("script:eng-043","\n".join(e43+["FAIL REQ-ENG-043 x: bad"]))
        e16=["PASS REQ-ENG-016 x: ok","SUMMARY eng-016: 2 PASS, 0 FAIL/GAP; 1 ids covered"]
        cli.audit_script("script:eng-016","\n".join(e16))
        with self.assertRaises(ValueError):
            cli.audit_script("script:eng-016","\n".join(e16[:-1]))
        with self.assertRaises(ValueError):
            cli.audit_script("script:eng-016","\n".join(e16+["FAIL REQ-ENG-016 x: bad"]))
        a14=["PASS REQ-API-014 x: ok","SUMMARY api-014: 2 PASS, 0 FAIL/GAP; 1 ids covered"]
        cli.audit_script("script:api-014","\n".join(a14))
        with self.assertRaises(ValueError):
            cli.audit_script("script:api-014","\n".join(a14[:-1]))
        with self.assertRaises(ValueError):
            cli.audit_script("script:api-014","\n".join(a14+["FAIL REQ-API-014 x: bad"]))
        s23=["PASS REQ-SEC-023 x: ok","SUMMARY sec-023: 2 PASS, 0 FAIL/GAP; 1 ids covered"]
        cli.audit_script("script:sec-023","\n".join(s23))
        with self.assertRaises(ValueError):
            cli.audit_script("script:sec-023","\n".join(s23[:-1]))
        with self.assertRaises(ValueError):
            cli.audit_script("script:sec-023","\n".join(s23+["FAIL REQ-SEC-023 x: bad"]))

    def test_background_delivery_is_separate_from_rate(self):
        def measured(*gaps):
            return "\n".join(f"MEASURE copy signals: updates=100 max_gap={gap} ms" for gap in gaps)
        cli.audit_background_delivery({"REQ-OPS-120"},measured(126,145))
        cli.audit_background_delivery({"REQ-OPS-133"},measured(117,116))
        for gaps in ((117,), (118,90), (126,145), (105,0)):
            with self.assertRaises(ValueError):
                cli.audit_background_delivery({"REQ-OPS-133"},measured(*gaps))

    def test_timing_boundary(self):
        def measure(count, gap, peak=10):
            cli.audit_script("script:progress",f"MEASURE rolling second: peak={peak}\n"
                             f"MEASURE copy signals: updates={count} max_gap={gap} ms\n"
                             "MEASURE progress cadence: updates=5 max_gap=122 ms")
        measure(3,117)
        for args in ((2,90),(3,118),(4,0),(5,100,11),(4,110,0)):
            with self.assertRaises(ValueError):
                measure(*args)
        with self.assertRaises(ValueError):
            cli.audit_script("script:progress","MEASURE copy signals: updates=5 max_gap=99 ms\n"
                             "MEASURE progress cadence: updates=4 max_gap=98 ms")

    def test_sigterm_undo_requires_complete_ordered_parts_and_exact_identities(self):
        from termination_fixture import verify_undo
        with tempfile.TemporaryDirectory() as directory:
            root=Path(directory)
            parts=[]
            for index in range(2):
                path=root/str(index)
                path.touch()
                st=path.stat()
                identity=dict(device_major=os.major(st.st_dev), device_minor=os.minor(st.st_dev),
                              inode=st.st_ino)
                entry=dict(target=path.as_uri(),identity=dict(object=identity))
                parts.append(dict(k="copy.part",op="batch",index=index,count=2,entries=[entry]))
            verify_undo(parts,root)
            entries=[p["entries"][0] for p in parts]
            verify_undo([dict(k="copy.batch",op="batch",entries=entries)],root)
            for bad in ([],parts[:1],parts[::-1],[parts[0],dict(parts[1],op="other")],
                        [parts[0],dict(k="op.begin"),parts[1]],
                        [parts[0],dict(parts[1],entries=[entries[0]])]):
                with self.assertRaises(AssertionError):
                    verify_undo(bad,root)
            entries[0]["identity"]["object"]["inode"]+=1
            with self.assertRaises(AssertionError):
                verify_undo(parts,root)

    def test_ownership_guest_requires_matching_fresh_outputs(self):
        for mode, suffix in (("system-copy","-system-copy"), ("devices","-devices"), ("policy",""), ("accounts","-accounts"), ("revoke","-revoke"),
                             ("file","-gui"), ("partial","-gui-partial")):
            stage = "script:ownership-kvm-" + mode
            prefix = "a" * 64 + " guest" + suffix
            lines = [prefix + ".log", "PASS live ownership KVM " + mode]
            if mode == "system-copy":
                lines.extend(["PASS admin publish scoped polkit and durable bytes",
                              "PASS KVM CLI /etc copy, DAC denial, supplementary group, revocation and disk bytes"])
                lines.extend(prefix + "." + ext for ext in
                             ("denied.jsonl", "allowed.jsonl", "revoked.jsonl", "payload"))
                for i in range(2, len(lines)):
                    with self.assertRaises(ValueError):
                        cli.audit_script(stage, "\n".join(lines[:i] + lines[i+1:]))
            if mode in ("file", "partial"):
                lines.append(prefix + ".png")
            cli.audit_script(stage, "\n".join(lines))
            for bad in (lines[1:], lines[:-1], lines + lines[:1], ["ARCHIVED transcript checks only"]):
                with self.assertRaises(ValueError):
                    cli.audit_script(stage, "\n".join(bad))

    def test_security_privilege_inventory_rejects_root_and_inconsistent_counts(self):
        probes=rules.security_inventory()
        counts={kind:sum(p.startswith(kind+":") for p in probes) for kind in ("script","rust","gui")}
        line=(f"PASS security tests unprivileged probes={len(probes)} "
              "script={script} rust={rust} gui={gui} privileged=0 euid=1000".format(**counts))
        cli.audit_script("script:security-tests", line)
        for bad in (line+"\n"+line, line.replace("privileged=0","privileged=1"),
                    line.replace("euid=1000","euid=0"),
                    line.replace("gui=","gui=9"),
                    "PASS security tests unprivileged probes=0 script=0 rust=0 gui=0 privileged=0 euid=1000",
                    "PASS security tests unprivileged probes=3 script=1 rust=1 gui=1 privileged=0 euid=1000",
                    ""):
            with self.assertRaises(ValueError):
                cli.audit_script("script:security-tests", bad)

    def test_security_moves_are_limited_to_the_recorded_matrix(self):
        import runpy
        check = runpy.run_path(str(Path(__file__).with_name("check-security-tests.py")))
        actual = check["security_probes"]()
        guest = check["isolated_inventory"]()
        self.assertEqual(guest, {"script:ownership-kvm-" + mode for mode in ("policy", "file", "revoke", "devices", "system-copy")})
        self.assertTrue(guest.isdisjoint(rules.security_inventory()))
        self.assertEqual(actual, rules.security_inventory() | guest)
        moves = check["SEC_022_MOVES"]
        self.assertTrue(set(moves.values()) <= actual)
        self.assertFalse(set(moves) & actual)
        # Reproduce the input with a byte change, then with a new probe.
        # Neither case may silently inherit an exception for the old names.
        with tempfile.TemporaryDirectory() as work:
            folder = Path("docs/implementation")
            source = check["ROOT"] / folder
            target = Path(work) / folder
            criteria = Path("audits/criteria")
            (target / criteria).mkdir(parents=True)
            (target / "requirements.json").symlink_to(source / "requirements.json")
            for path in (source / criteria).glob("REQ-SEC-*.json"):
                if path.stem != "REQ-SEC-022":
                    (target / criteria / path.name).symlink_to(path)
            name = criteria / "REQ-SEC-022.json"
            original = (source / name).read_bytes()
            (target / name).write_bytes(original + b" ")
            changed = check["security_probes"](Path(work))
            self.assertTrue(set(moves) <= changed)
            self.assertNotEqual(changed, actual)
            matrix = json.loads(original)
            item = next(c for c in matrix["criteria"] if c.get("verdict") == "PASS")
            item["probes"].append("script:unclassified-probe")
            (target / name).write_text(json.dumps(matrix))
            self.assertIn("script:unclassified-probe", check["security_probes"](Path(work)))

    def test_security_plan_runs_every_mapped_probe(self):
        plan=rules.plan("REQ-TEST-114",{"criteria":[dict(probes=["contrast"],verdict="PASS")]},[])
        actual=set(plan["stages"])|{"gui:"+case for case in plan["cases"]}
        self.assertFalse((rules.security_inventory()|{"script:security-tests"})-actual)

    def test_mandatory_probe_cannot_be_substituted(self):
        matrix={"criteria":[dict(probes=["contrast"],verdict="PASS")]}
        for key,probe in (("REQ-UX-009","ux009-network"),("REQ-OPS-133","progress"),
                          ("REQ-OPS-134","long-cancel"),("REQ-OPS-147","interprogram"),
                          ("REQ-UX-023","wayland")):
            self.assertIn("script:"+probe,rules.plan(key,matrix,[])["stages"])

    def test_auto_checkpoints_are_per_id(self):
        h=guard.History(self.root)
        plans={"A":{"stages":["build"]},"B":{"stages":["build","capture"]}}
        cli.save(self.root/"plan.json",{"plans":plans})
        cli.save(self.root/"steps.json",{"build":{"status":"PASS"},"capture":{"status":"FAIL"}})
        h.report("key",self.root,"fail",list(plans),list(plans))
        rows=[r for r in h.events() if r["kind"]=="auto"]
        self.assertEqual([r["focus"] for r in rows],["A","B"])
        self.assertNotIn("capture",rows[0]["stages"])
        self.assertEqual(rows[1]["stages"]["capture"],"FAIL")

    def test_manual_plan_is_not_guessed(self):
        rows={"REQ-OPS-001":{"status":"partial"}}
        body="Статус — в работе. REQ-OPS-001\nПлан — 1 partial из очереди"
        result=guard.normalize(body,rows,"a"*40)
        self.assertEqual(guard.cohort(result,rows),list(rows))
        self.assertEqual(guard.normalize(result,rows,"a"*40),result)
        with self.assertRaises(ValueError):
            guard.normalize(body.replace("1 partial","2 partial"),rows,"a"*40)


if __name__=="__main__":
    unittest.main()
