"""Regression cases for automatic acceptance, without touching a product registry."""
import json
import os
from pathlib import Path
import signal
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

import acceptance as cli
import acceptance_contract as rules


class Acceptance(unittest.TestCase):
    def test_keyboard_functional_stage(self):
        stage = "script:keyboard-functional"
        out, app = Path("results"), Path("bin/hics-fm-app")
        self.assertEqual(cli.commands(out, app, [], "development", "HEAD")[stage],
                         ["bash", "qa/keyboard/functional.sh", app, out/"keyboard-functional"])
        for key in ("REQ-KBD-131", "REQ-KBD-001", "REQ-KBD-133", "REQ-TEST-073"):
            stages = rules.plan(key, {"criteria": []}, [], strict=False)["stages"]
            self.assertEqual(stages.count(stage), int(key == "REQ-KBD-131"))
            if key in ("REQ-KBD-131", "REQ-TEST-073"):
                self.assertIn("script:keyboard-extended", stages)

    def test_portal_keyboard_stage(self):
        stage = "script:portal-keyboard"
        out, app = Path("results"), Path("bin/hics-fm-app")
        commands = cli.commands(out, app, [], "development", "HEAD")
        self.assertEqual(commands[stage], ["bash", "qa/portal/provider.sh", app, out/"portal-keyboard", "--keyboard"])
        self.assertEqual(commands["script:portal-provider"],
                         ["bash", "qa/portal/provider.sh", app, out/"portal-provider"])
        for key in ("REQ-KBD-131", "REQ-KBD-001", "REQ-API-022", "REQ-INT-191"):
            stages = rules.plan(key, {"criteria": []}, [], strict=False)["stages"]
            self.assertEqual(stages.count(stage), int(key == "REQ-KBD-131"))
            if key in ("REQ-API-022", "REQ-INT-191"):
                self.assertIn("script:portal-provider", stages)

    def test_portal_keyboard_evidence(self):
        stage = "script:portal-keyboard"
        mouse = ["PASS provider rejects direct sender", "PASS independent client file",
                 "PASS independent client multiple", "PASS independent client directory",
                 "PASS independent client cancel", "PASS independent client save",
                 "PASS HICS provider external Flatpak open directory cancel"]
        keyboard = "PASS external Flatpak keyboard file directory cancel save multiple"
        cli.audit_script("script:portal-provider", "\n".join(mouse))
        cli.audit_script(stage, "\n".join(mouse + [keyboard]))
        for bad in (mouse, mouse + [keyboard + " extra"], mouse + [keyboard, keyboard],
                    *(mouse[:i] + mouse[i+1:] + [keyboard] for i in range(len(mouse)))):
            with self.subTest(log=bad), self.assertRaises(ValueError):
                cli.audit_script(stage, "\n".join(bad))

    @unittest.skipUnless(sys.platform == "linux", "Linux flock and fdinfo")
    def test_guest_detects_closed_parent_lease(self):
        check = """import acceptance, sys
from pathlib import Path
print(acceptance.guest_fds([sys.argv[1]], Path(sys.argv[2])))"""
        with tempfile.TemporaryDirectory() as folder:
            lock = Path(folder) / "lease"
            for driver, suffix, expected in (
                ("other", "9>&-", "()"),
                ("scripts/test-mounted-network.sh", "", "(9,)"),
                ("scripts/copy_mounts_accept.py", "9>&-", "parent holds qa.lock"),
            ):
                shell = ('exec 9>"$1"; flock -n 9 || exit 9; "$2" -B -c "$3" "$4" "$1" '
                         + suffix + '; exit $?')
                run = subprocess.run(["bash", "-c", shell, "probe", str(lock),
                                      sys.executable, check, driver], cwd=Path(__file__).parent,
                                     capture_output=True, text=True, timeout=10)
                self.assertEqual(run.returncode, int(expected.startswith("parent")), run.stderr)
                self.assertIn(expected, run.stdout + run.stderr)

    def test_exact_rust_diagnostics_cannot_split_or_supply_a_result(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            cargo = root / "cargo"
            cargo.write_text("""#!/bin/sh
printf 'test actual '
printf 'ZipWriter drop failed: Cancelled' >&2
printf '... ok\\n'
printf '\\ntest forged ... ok\\rtest extra ... ok\\n' >&2
exit "$STATUS"
""")
            cargo.chmod(0o700)
            log = root / "result"
            for status in (0, 17):
                code = cli.run_stage(["cargo", "test", "--", "--exact", "actual"],
                                     log, dict(PATH=folder, STATUS=str(status)))
                self.assertEqual(code, status)
                text = log.read_text()
                self.assertIn("ZipWriter drop failed: Cancelled", text)
                cli.diagnostic_rust.validate(["rust:sample:actual"], text)
                for name in ("forged", "extra"):
                    with self.assertRaisesRegex(ValueError, "missing exact marker"):
                        cli.exact_lines(text, [f"test {name} ... ok"])
                self.assertEqual(set(root.iterdir()), {cargo, log})

    def test_native_copy_requires_both_guest_results(self):
        from copy_mounts_accept import binaries, TARGETS
        artifacts = [json.dumps(dict(reason="compiler-artifact", target=dict(kind=["test"], name=name),
                                     profile=dict(test=True), executable="/bin/"+name)) for name in TARGETS]
        self.assertEqual(binaries(reversed(artifacts)), ["/bin/"+name for name in TARGETS])
        for bad in (artifacts[:1], artifacts*2, [line.replace("/bin/", "") for line in artifacts]):
            with self.assertRaises(ValueError):
                binaries(bad)
        stage = "script:copy-mounts"
        self.assertIn(stage, rules.plan("REQ-OPS-132", {"criteria":[]}, [], strict=False)["stages"])
        lines = ["verified OPS mixed sources vfat ntfs3", "verified vfat with two individual copies", "verified ntfs3 with two individual copies",
                 "test native_sources_decline_before_local_prefix_and_resume_per_file ... ok",
                 "test mixed_mounts_fall_back_to_individual_source_observations ... ok",
                 "PASS copy_mounts_native ext4 vfat ntfs3",
                 "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured;"] + ["test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured;"]
        cli.audit_script(stage, "\n".join(lines))
        for i in range(len(lines)):
            for bad in (lines[:i]+lines[i+1:], lines+[lines[i]], lines+["SKIPPED guest"]):
                with self.assertRaises(ValueError):
                    cli.audit_script(stage, "\n".join(bad))

    def test_descriptor_trace_needs_every_distinct_route(self):
        rows = list(rules.DESCRIPTOR_MARKERS)
        cli.audit_script("script:descriptor-trace", "\n".join(rows))
        for bad in (rows[:-1], rows + rows[:1], rows[1:] + rows[1:2]):
            with self.assertRaises(ValueError):
                cli.audit_script("script:descriptor-trace", "\n".join(bad))

    def test_long_task_probes_survive_an_incomplete_matrix(self):
        matrix = {"criteria": []}
        plan = rules.plan("REQ-ENG-065", matrix, [], strict=False)
        self.assertTrue(set(rules.CANCELLATION).issubset(plan["stages"]))
        self.assertGreater(len(set(plan["stages"]) - set(rules.COMMON)), len(rules.CANCELLATION))
        other = rules.plan("REQ-ENG-039", matrix, [], strict=False)
        self.assertTrue(set(rules.CANCELLATION).isdisjoint(other["stages"]))

    def test_batch_trace_requires_full_unique_transfer_count(self):
        prefix = ("PASS recovered 337 files in 6 windows after strict prefix\n"
                  "PASS confirmed Undo removed 401 targets and preserved all originals\n")
        line = prefix + "PASS F5 ext4 windows=79 files=5000 FICLONE=0 copy_file_range=5000"
        cli.audit_script("script:batch-trace", line)
        for bad in (line.removeprefix(prefix), line + "\n" + line, line.replace("79", "78"), line[:-1] + "1",
                    line.replace("range=5000", "range=4999")):
            with self.assertRaises(ValueError):
                cli.audit_script("script:batch-trace", bad)

    def test_direction_needs_native_arabic_and_ltr_control(self):
        lines = ["PASS fresh VIEWS COPY", "PASS Arabic Qt locale rtl native",
                 "PASS Arabic Qt locale ltr control"]
        for locale in ("ru", "en", "ar"):
            lines.extend([f"PASS RTL comparison policy {locale} UNREVIEWED",
                          f"PASS mirrored headers, cells, controls and both progress tracks {locale}"])
        cli.audit_script("script:direction", "\n".join(lines))
        for index in range(len(lines)):
            with self.assertRaises(ValueError):
                cli.audit_script("script:direction", "\n".join(lines[:index] + lines[index+1:]))

    def test_module_moves_keep_exactly_one_stage_per_probe(self):
        for prefix, before, after, tests in rules._MOVES:
            old = [prefix + before + test for test in tests]
            new = [prefix + after + test for test in tests]
            unrelated = prefix + before + "unrelated"
            stages = old + new + [unrelated]
            self.assertEqual(rules.resolve_stages(stages), new + [unrelated])
            floor = rules.historical_floor(f"CANCELLATION = {tuple(old)!r}\nraise RuntimeError")
            self.assertEqual(rules.resolve_stages(stages, floor), old + [unrelated])
            self.assertEqual(rules.resolve_stages(stages, new), new + [unrelated])


    def test_stage_termination_releases_grandchild_lock(self):
        import fcntl
        # Only the grandchild owns this lock. It acknowledges acquisition
        # before the stage signals its parent, with a bounded fallback.
        worker = """
import fcntl, sys, signal
signal.alarm(12)
with open(sys.argv[1], 'w') as lock:
    fcntl.flock(lock, fcntl.LOCK_EX)
    print('ready', flush=True)
    signal.pause()
"""
        child = """
import os, signal, subprocess, sys
signal.alarm(12)
worker = subprocess.Popen([sys.executable, "-c", sys.argv[1], sys.argv[2]],
                          stdout=subprocess.PIPE)
assert worker.stdout.readline().strip() == b'ready'
os.kill(os.getppid(), signal.SIGTERM)
signal.pause()
"""
        runner = """
import os, sys, pathlib, acceptance
acceptance.run_stage([sys.executable, '-c', *sys.argv[2:]], pathlib.Path(sys.argv[1]), os.environ)
"""
        lock = self.root / "stage.lock"
        log = self.root / "terminated.log"
        result = subprocess.run([sys.executable, "-B", "-c", runner, str(log), child, worker, str(lock)],
                                cwd=Path(__file__).parent, timeout=10, check=False)
        self.assertEqual(result.returncode, 128 + signal.SIGTERM)
        with lock.open() as stream:
            previous = signal.signal(signal.SIGALRM, lambda *_: self.fail("stage lock orphaned"))
            try:
                signal.alarm(3)
                fcntl.flock(stream, fcntl.LOCK_EX)
            finally:
                signal.alarm(0)
                signal.signal(signal.SIGALRM, previous)

    def setUp(self):
        tmp=tempfile.TemporaryDirectory(dir=os.getenv("TMPDIR","/var/tmp"))
        self.addCleanup(tmp.cleanup)
        self.root=Path(tmp.name)
        self.matrix={"criteria":[dict(condition="GUI report",route="GUI",check="report",
                                      probes=["gui:OWNER"],verdict="PASS")]}
        self.plan=rules.plan("REQ-META-077",self.matrix,[])

    def test_workflow_edit_invalidates_report_proof(self):
        import subprocess
        from types import SimpleNamespace
        def git(*args):
            subprocess.run(["git","-c","user.name=Test","-c","user.email=test@example.invalid",
                            "-c","commit.gpgsign=false","-c","core.hooksPath=/dev/null",*args],
                           cwd=self.root,check=True)
        git("init","-q")
        project=self.root/"project"
        flow=self.root/".github/workflows/isolated.yaml"
        keyboard = project/"docs/spec/14-keyboard.md"
        for path in (project/"tests/golden/hics-fm-api.txt",project/"scripts/ci_reports.py",flow,keyboard):
            path.parent.mkdir(parents=True,exist_ok=True)
            path.write_text("before")
        git("add",".")
        git("commit","-qm","fixture")
        def state(ref):
            return rules.inputs(SimpleNamespace(ref=ref),project)
        original=state("HEAD")
        self.assertIn("../.github/workflows/isolated.yaml",original)
        self.assertEqual(original,state(None))
        keyboard.write_text("changed binding")
        self.assertNotEqual(original,state(None))
        self.assertEqual(original,state(""))
        keyboard.write_text("before")
        flow.write_text("after")
        self.assertNotEqual(original,state(None))
        self.assertEqual(original,state(""))
        git("add",".")
        self.assertEqual(state(""),state(None))
        self.assertNotEqual(state(""),state("HEAD"))

    def test_substring_is_not_independent_evidence(self):
        short="PASS: root-owned SUID copy report warning"
        long=cli.OWNER_LINES[-1]
        with self.assertRaisesRegex(ValueError,"exact marker"):
            cli.exact_lines(long,[short,long])
        with self.assertRaises(ValueError):
            cli.exact_lines("not "+cli.OWNER_LINES[0]+"\n"+long,cli.OWNER_LINES)
        cli.exact_lines("\n".join(cli.OWNER_LINES),cli.OWNER_LINES)

    def test_formatter_or_hidden_detail_is_not_visibility(self):
        (self.root/"probe.log").write_text("\n".join(cli.OWNER_LINES))
        scene=self.root/"frames/1.json"
        scene.parent.mkdir()
        visible=dict(visibleWarnings=cli.WARNINGS,opacity=1,visible=[20,10,150,20])
        for bad in [{}, {"opacity":0}, {"visible":[0,0,0,0]}, {"visibleWarnings":["ownerDenied"]}]:
            scene.write_text(json.dumps([visible|bad] if bad else [{"fullText":cli.WARNINGS}]))
            with self.assertRaises(ValueError):
                cli.owner_frame(self.root)
        scene.write_text(json.dumps([visible,dict(popup=True,visible=[10,10,40,40],opacity=1)]))
        with self.assertRaises(ValueError):
            cli.owner_frame(self.root)
        scene.write_text(json.dumps([visible]))
        self.assertEqual(cli.owner_frame(self.root),scene.with_suffix(".png"))

    def test_no_capture_only_receipt(self):
        receipt=dict(status="PASS",mode="development",base="a"*40,binary="b"*64,
                     steps={stage:dict(status="PASS",exit=0,log="c"*64) for stage in self.plan["stages"]},
                     frames={"OWNER":dict(path="OWNER/frames/2.png",png="e"*64,
                                          observation="Both messages visible and not clipped",visible=cli.WARNINGS)})
        rules.validate(receipt,{},self.plan)
        for stage in ("workspace","audit","product","copy-order","frames"):
            changed=dict(receipt["steps"])
            changed[stage]=changed[stage]|dict(exit=1)
            with self.subTest(stage=stage),self.assertRaises(ValueError):
                rules.validate(receipt|dict(steps=changed),{},self.plan)
        with self.assertRaisesRegex(ValueError,"stale"):
            rules.validate(receipt,{"sources":"e"*64},self.plan)

    def test_binary_tests_precede_production_build(self):
        target="rust:hics-fm-cli:cli_action_discovery_and_dispatch"
        plan={"stages":[target,"script:actions","capture"]}
        stages=cli.stages_for({"one":plan,"two":plan})
        self.assertEqual(stages.count(target),1)
        self.assertLess(stages.index(target),stages.index("build"))
        for stage in ("script:actions","capture"):
            self.assertLess(stages.index("build"),stages.index(stage))
        cli.audit_script("script:actions","PASS actions system and XDG resolution\nPASS actions production deadline")
        with self.assertRaises(ValueError):
            cli.audit_script("script:actions","PASS actions system and XDG resolution")

    def test_planner(self):
        plan=rules.plan("REQ-META-019",self.matrix,["qml/Hics/Files/ToolbarButton.qml"])
        self.assertTrue({"DEFAULT","ACL","VIEWS"}<=set(plan["cases"]))
        self.assertTrue({"normal","reduced","revisions","pointer","audit","product"}<=set(plan["stages"]))
        self.assertEqual(cli.stages_for({"a":plan,"b":plan}).count("capture"),1)
        for probes in ([],["rust:hics-fm-core:test"],["gui:OWNER;touch bad"],["bash:x"]):
            self.matrix["criteria"][0]["probes"]=probes
            with self.assertRaises(ValueError):
                rules.plan("REQ-META-077",self.matrix,[])

    def test_early_failure_stops_before_compilation(self):
        calls = []
        def fake(cmd, log, env):
            calls.append(log.stem)
            log.write_text("fixture")
            return int(cmd[-1] == "--early")
        with patch.object(cli, "run_stage", fake), patch.object(cli.cachelib, "environment", return_value="env"):
            with self.assertRaisesRegex(ValueError, "acceptance failed"):
                cli.execute(self.root, {"x": {"cases": [], "stages": list(rules.COMMON)}}, "development", "a"*40)
        self.assertEqual(calls, ["requirements", "format", "early-source"])
        self.assertIn("early-source.log", cli.read(self.root/"steps.json")["clippy"]["error"])

    def test_failed_probe_keeps_diagnostics_and_blocks(self):
        def fake(cmd,log,env):
            log.write_text("test result")
            if log.name=="workspace.log":
                log.write_text("INFO workspace passed=7 skipped=0 failed=0\nPASS test suite audit\n")
            return int(log.name=="capture.log")
        (self.root/"debug").mkdir()
        (self.root/"debug/hics-fm-app").write_bytes(b"fixture")
        (self.root/"debug/hics-fm-cli").write_bytes(b"fixture")
        with patch.dict(os.environ,CARGO_TARGET_DIR=str(self.root)),patch.object(cli,"run_stage",fake):
            with self.assertRaisesRegex(ValueError,"acceptance failed"):
                cli.execute(self.root,{"x":self.plan},"development","a"*40)
        steps=cli.read(self.root/"steps.json")
        for stage in ("capture","audit","product","frames"):
            self.assertEqual(steps[stage]["status"],"FAIL")
        self.assertFalse((self.root/"result.json").exists())


    def test_acl_guest_replacement_invalidates_evidence(self):
        image = self.root / "guest-kernel"
        env = {"HICS_FM_TEST_SECOND_FS": str(self.root)}
        with patch.object(cli.cachelib.subprocess, "check_output", return_value="version"):
            native = cli.cachelib.environment(env, self.root)
            env["HICS_FM_TEST_ACL_KERNEL"] = str(image)
            with self.assertRaises(ValueError):
                cli.cachelib.environment(env, self.root)
            image.write_bytes(b"first")
            first = cli.cachelib.environment(env, self.root)
            image.write_bytes(b"other")
            second = cli.cachelib.environment(env, self.root)
            self.assertEqual(len({native, first, second}), 3)

    def test_sibling_screen_is_not_a_probe(self):
        paths=["qml/Hics/Files/PropertiesDialog.qml","qml/Hics/Files/AclEditorDialog.qml"]
        backend={"criteria":[dict(probes=["copy-order"],verdict="PASS")]}
        self.assertEqual(rules.plan("REQ-META-075",backend,paths)["cases"],[])
        self.assertEqual(rules.plan("REQ-META-077",self.matrix,paths)["cases"],["OWNER","VIEWS"])

    def test_keys_and_integrity(self):
        a=cli.cachelib.Cache(self.root,{"crates/core/x.rs":1},"env","local")
        b=cli.cachelib.Cache(self.root,{"crates/core/x.rs":2},"env","local")
        self.assertNotEqual(a.key("workspace"),b.key("workspace"))
        self.assertEqual(a.key("copy-order","cli"),b.key("copy-order","cli"))
        self.assertNotEqual(a.key("copy-order","cli"),b.key("copy-order","new"))
        key=a.key("workspace")
        log=self.root/"stage.log"
        log.write_text("test")
        a.pending.append((key,log))
        self.assertIsNone(a.fetch(key))
        a.commit()
        self.assertIsNone(cli.cachelib.Cache(self.root,a.sources,"env","ci").fetch(key))
        self.assertNotEqual(key,cli.cachelib.Cache(self.root,a.sources,"env2","local").key("workspace"))
        with patch.object(cli.cachelib.time,"time",return_value=0):
            self.assertIsNone(a.fetch(key))
        (a.fetch(key)/"log").write_text("edited")
        self.assertIsNone(a.fetch(key))

    def test_capture_only_missing_cases(self):
        pair=["app","cli"]
        def capture(n,cases,locale="ru"):
            out=self.root/str(n)
            out.mkdir()
            cache=cli.cachelib.Cache(self.root,{},"env","local")
            ran=[]
            def run(cmd,log,env):
                ran.extend(cmd[1:])
                for case in ran:
                    folder=out/"visual"/case
                    (folder/"frames").mkdir(parents=True)
                    (folder/"frames/1.png").write_bytes(b"fixture")
                    (folder/"probe.log").write_text(case)
                    (folder/"final.png").write_bytes(b"final")
                from visual.direction import sources
                cli.save(out/"visual/run.json",dict(binary="app",locale=locale,cases=dict.fromkeys(ran,0),qml=sources()))
                return 0
            cache.capture(out,cases,pair,locale,["--cases",*cases],out/"log",{},run)
            cache.commit()
            self.assertEqual(cli.read(out/"visual/run.json")["cases"],dict.fromkeys(cases,0))
            self.assertNotIn("qml",cli.read(out/"visual/run.json"))
            self.assertEqual((out/"visual/ACL/final.png").read_bytes(),b"final")
            return ran
        self.assertEqual(capture(1,["ACL"]),["ACL"])
        self.assertEqual(capture(2,["ACL","REPORT"]),["REPORT"])
        self.assertEqual(capture(3,["ACL"]),[])
        self.assertEqual(capture(4,["ACL"],"en"),["ACL"])

        report=cli.read(self.root/"2/capture-cache.json")
        self.assertEqual(report["cases"]["ACL"]["state"],"hit")
        self.assertEqual(report["cases"]["REPORT"]["state"],"no-matching-key")
        key=report["cases"]["ACL"]["key"]
        (self.root/"local"/key/"data/frames/1.png").write_bytes(b"corrupt")
        self.assertEqual(capture(5,["ACL","REPORT"]),["ACL"])
        self.assertEqual(cli.read(self.root/"5/capture-cache.json")["cases"]["ACL"]["state"],"invalid-or-expired")

    def test_capture_key_includes_product_not_session_bookkeeping(self):
        def key(files):
            return cli.cachelib.Cache(self.root,files,"env","local").key("capture",[["app","cli"],"ru","VIEWS"])
        self.assertEqual(key({}),key({"scripts/work_guard.py":1}))
        for path in ("scripts/gui-smoke.py","scripts/visual/observer.cpp","qml/X.qml","i18n/ru.qm"):
            self.assertNotEqual(key({}),key({path:1}))

    def test_stage_replay_and_binary_replacement(self):
        (self.root/"debug").mkdir()
        for name in ("hics-fm-app","hics-fm-cli"):
            (self.root/"debug"/name).write_text(name)
        stages=[]
        def fake(cmd,log,env):
            stages.append(log.stem)
            log.write_text("INFO workspace passed=7 skipped=0 failed=0\nPASS test suite audit\n")
            return 0
        def once(i):
            stages.clear()
            out=self.root/str(i)
            out.mkdir()
            cache=cli.cachelib.Cache(self.root,{},None,"local")
            with patch.dict(os.environ,CARGO_TARGET_DIR=str(self.root)),patch.object(cli,"run_stage",fake),patch.object(cli.cachelib,"environment",return_value="env"):
                cli.execute(out,{"a":{"cases":[],"stages":[*rules.COMMON,"copy-order"]}},"development","a"*40,cache)
            cache.commit()
            return stages[:]
        self.assertEqual(once(1),["requirements","format","early-source","clippy","workspace","build","copy-order"])
        self.assertEqual(once(2),["requirements"])
        (self.root/"debug/hics-fm-cli").write_text("new")
        self.assertEqual(once(3),["requirements","workspace","build","copy-order"])


if __name__=="__main__":
    unittest.main()
