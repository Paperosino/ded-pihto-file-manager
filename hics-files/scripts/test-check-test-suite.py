#!/usr/bin/env python3
"""Fixtures for the audit only; never starts Cargo or the product."""
import contextlib
import importlib.util
import io
import subprocess
import unittest
import sys
import tempfile
import runpy
from pathlib import Path
from unittest.mock import patch
from test_level import select_cpus

spec = importlib.util.spec_from_file_location("suite_audit", Path(__file__).with_name("check-test-suite.py"))
audit = importlib.util.module_from_spec(spec)
spec.loader.exec_module(audit)


def result(passed=2, failed=0, ignored=0):
    return f"test result: ok. {passed} passed; {failed} failed; {ignored} ignored; 0 measured; 0 filtered out; finished in 0.00s\n"


class AuditTests(unittest.TestCase):
    def test_only_integration_loopback_is_allowed(self):
        path = audit.CRATES / "hics-fm-storage/tests/ftp_control.rs"
        sample = path.read_text()
        self.assertTrue(audit.loopback_fixture(path, sample))
        self.assertFalse(audit.loopback_fixture(audit.CRATES / "hics-fm-core/src/tests.rs", sample))
        for bad in (sample.replace("127.0.0.1", "0.0.0.0"),
                    sample.replace("listener.local_addr()?", "external"),
                    sample.replace("let timeout", "let listener = other;\nlet timeout")):
            self.assertFalse(audit.loopback_fixture(path, bad))

    def test_discarded_gui_dispatch(self):
        for source in ("let _ = qt.queue(move |job| {});", "let _queued = thread.queue(f);",
                       " let _=updates.queue(f);", " let _ = qt\n .queue(f);"):
            self.assertEqual(audit.discarded_deliveries(source), [1])
        for source in ("crate::delivery(qt.queue(f));", "if qt.queue(f).is_err() { return; }",
                       "// let _ = qt.queue(f);", "let _guard = work.acquire().await?;"):
            self.assertEqual(audit.discarded_deliveries(source), [])

    def test_slow_warning_excludes_captured_text(self):
        output = ("running 2 tests\ntest execution::tests::large has been running for over 60 seconds\n"
                  "successes:\n---- demo stdout ----\ntest private has been running for over 60 seconds\n"
                  "running 2 tests\ntest child has been running for over 60 seconds\n"
                  + result() + result())
        with contextlib.redirect_stdout(io.StringIO()) as stream:
            audit.report_slow_suites(output, "Running unittests src/lib.rs (target/debug/deps/search)")
        self.assertEqual(stream.getvalue().splitlines(),
                         ["INFO libtest over 60 s execution::tests::large", "INFO libtest 0.00 s search"])

    def test_slow_target_diagnostics_require_matching_counts(self):
        log = " Running tests/a.rs (/private path/a-123)\n  Doc-tests core\n"
        stream = io.StringIO()
        with contextlib.redirect_stdout(stream):
            audit.report_slow_suites(("running 2 tests\n" + result()) + ("running 2 tests\n" + result()).replace("0.00", "2.34"), log)
        self.assertEqual(stream.getvalue().splitlines(),
                         ["INFO libtest 2.34 s doc-core", "INFO libtest 0.00 s a-123"])
        stream = io.StringIO()
        with contextlib.redirect_stdout(stream):
            audit.report_slow_suites(("running 2 tests\n" + result()), log)
        self.assertIn("ambiguous target count", stream.getvalue())
        self.assertNotIn("a-123", stream.getvalue())
        self.assertIn("2 names, 1 durations", stream.getvalue())
        stream = io.StringIO()
        with contextlib.redirect_stdout(stream):
            audit.report_slow_suites("private payload\n" + "".join(
                ("running 2 tests\n" + result()).replace("0.00", f"{i}.12") for i in range(7)), log)
        self.assertEqual(stream.getvalue().splitlines()[1:],
                         [f"INFO libtest {i}.12 s (unattributed)" for i in range(6,1,-1)])

    def test_child_time_does_not_shift_target_labels(self):
        log = " Running tests/a.rs (target/debug/deps/a-123)\n Doc-tests core\n"
        child = "test watchdog ... running 1 test\n" + result(1).replace("0.00", "99.99")
        output = "running 2 tests\n" + child + result() + "running 0 tests\n" + result(0)
        stream = io.StringIO()
        with contextlib.redirect_stdout(stream):
            audit.report_slow_suites(output, log)
        self.assertEqual(stream.getvalue().splitlines(),
                         ["INFO libtest 0.00 s doc-core", "INFO libtest 0.00 s a-123"])

    def test_native_smoke_exit_context(self):
        path = Path("smoke_sample.inc")
        self.assertEqual(audit.native_exit_errors(path, "finishSmoke(892);"), [])
        self.assertEqual(audit.native_exit_errors(path, "if (bad)\n QCoreApplication::exit (892);"),
                         ["smoke_sample.inc:2: use finishSmoke"])
        app = Path("application.cpp")
        self.assertEqual(audit.native_exit_errors(app, "QCoreApplication::exit(1);\n"
                                                  "void SmokeProbe::check() {finishSmoke(3);}"), [])

    def test_uri_corpus_requires_provenance(self):
        reader = runpy.run_path(str(Path(__file__).with_name("check-uri-properties.py")))["seeds"]
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "uri").mkdir()
            (root / "uri/name").write_bytes(b"61ff\n")
            manifest = root / "README.md"
            manifest.write_text("")
            with self.assertRaisesRegex(ValueError, "untracked"):
                reader(root)
            manifest.write_text("| `uri/name` | Synthetic sample |\n")
            self.assertEqual(reader(root), b"61ff\n")
            (root / "uri/name").write_bytes(b"61ff\n00\n")
            with self.assertRaisesRegex(ValueError, "one hex seed"):
                reader(root)

    def test_uri_corpus_timeout_and_failure_are_fatal(self):
        replay = runpy.run_path(str(Path(__file__).with_name("check-uri-properties.py")))["replay"]
        with self.assertRaisesRegex(RuntimeError, "timeout"):
            replay([sys.executable, "-c", "import signal; signal.pause()"], b"", timeout=0.2)
        with self.assertRaises(subprocess.CalledProcessError):
            replay([sys.executable, "-c", "raise SystemExit(1)"], b"")


    def test_versioned_exports_cannot_disappear(self):
        names, problems = audit.qml_contracts.module_surface()
        self.assertFalse(problems)
        self.assertTrue(names)
        for i in range(len(names)):
            self.assertTrue(audit.qml_contracts.check_exports(names[:i]+names[i+1:], names))

    def test_qml_io_and_publication_guards(self):
        q = audit.qml_contracts
        for snippet in ('Image { source: "file:///x" }','Qt . openUrlExternally(uri)',
                        'new XMLHttpRequest()', 'Process {}', 'WebSocket {}'):
            self.assertTrue(q.qml_io(snippet),snippet)
        self.assertFalse(q.qml_io('Image { source: "qrc:/icon" }'))
        shim = (q.QT / "cpp/folder_model_shim.cpp").read_text()
        listing = (q.QT / "src/model/listing.rs").read_text()
        self.assertFalse(q.publication_problems(shim, listing))
        for token in ("result = received", "result.is_err()", "cancellation.cancelled()",
                      "from_millis(16)", "ack.send", ".queue(", "take(LIMIT)", "LIMIT: usize = 1024", "entries.len() <= LIMIT",
                      "listing_batches(entries)", "batches.next()", "append_batch(entries, batch, total)"):
            self.assertTrue(q.publication_problems(shim, listing.replace(token, "")),token)
        self.assertTrue(q.publication_problems(shim.replace("requireGuiThread(this);",""),listing))


    def test_public_diagnostics_require_stable_routes_and_extensibility(self):
        path = Path("crates/hics-fm-core/src/error.rs")
        decl = "pub enum NewError<T> { Invalid(T) }"
        self.assertIn("ENG-041", str(audit.source_contract(path, decl)))
        self.assertFalse(audit.source_contract(path, "#[non_exhaustive]\n"+decl))
        source = '"rename.conflict" "query.too_deep"'
        self.assertFalse(audit.diagnostic_routes(source, source))
        self.assertIn("query.too_deep", str(audit.diagnostic_routes(source, '"rename.conflict"')))


    def test_error_crates_and_renamed_target_dependencies(self):
        crate = {"package": {"name": "hics-fm-vfs"}, "dev-dependencies": {"anyhow": "1"}}
        self.assertTrue(audit.diagnostic_dependencies(crate, {}))
        crate["dependencies"] = {"thiserror": "2"}
        self.assertFalse(audit.diagnostic_dependencies(crate, {}))
        crate["target"] = {"cfg(unix)": {"dependencies": {"wrapped": {"workspace": True}}}}
        shared = {"wrapped": {"package": "anyhow", "version": "1"}}
        self.assertTrue(audit.diagnostic_dependencies(crate, shared))
        crate["package"]["name"] = "hics-fm-cli"
        self.assertFalse(audit.diagnostic_dependencies(crate, shared))

    def test_editor_paths(self):
        for value in ("/home/example/tool", "/opt/qt", r"C:\Users\example"):
            self.assertTrue(audit.editor_paths("settings.json", value))
        self.assertFalse(audit.editor_paths("settings.json", "${workspaceFolder}/tool"))


    def test_core_diagnostic_templates_reject_prose(self):
        for crate in ("hics-fm-core", "hics-fm-vfs"):
            path = Path("crates", crate, "src", "error.rs")
            for template in ("vfs.not_found uri={uri}", "uri.invalid_name", "{0}"):
                self.assertFalse(audit.source_contract(path, f'#[error("{template}")]'))
            for template in ("missing {uri}", "vfs.error missing {uri}", "Ошибка"):
                self.assertIn("I18N-002", str(audit.source_contract(path, f'#[error("{template}")]')))

    def test_row_delegate_contract(self):
        path = Path("FileDelegate.qml")
        good = "pragma ComponentBehavior: Bound\nItem { required property int index }"
        self.assertFalse(audit.source_contract(path, good))
        for bad in (good.replace("required ", ""), good + " Behavior on color {}",
                    good + " Component.onCompleted: component.createObject(parent)",
                    good + " Loader { asynchronous: false }"):
            self.assertTrue(audit.source_contract(path, bad), bad)

    def test_t0_respects_cpuset_and_distinguishes_smt(self):
        def topology(n):
            return str(n // 2)
        self.assertEqual(select_cpus(range(16), topology), (list(range(0, 16, 2)), 8))
        self.assertEqual(select_cpus({1, 2, 3}, topology), ([1, 2, 3], 2))
        self.assertEqual(select_cpus([4, 8], lambda _: ""), ([4, 8], 0))

    def test_backend_extension_requires_contract(self):
        source = "pub trait VfsBackend {\nfn new_method(&self);\n}"
        case = "#[test]\nfn c46_extension() {\nbackend.new_method();\n}"
        self.assertTrue(audit.vfs_contract_problems(source, case.replace("backend.", "// backend.")))
        self.assertTrue(audit.vfs_contract_problems(source, case.replace("c46_", "")))
        self.assertEqual(audit.vfs_contract_problems(source, case), [])
        self.assertEqual(audit.check_vfs_contracts(), [])

    def test_release_contract_rejects_git_and_unlocked_cmake(self):
        lock = '[[package]]\nname = "fixture"\n'
        command = 'COMMAND "${CARGO_EXECUTABLE}" build --workspace --locked)'
        wrapped = command.replace("COMMAND", 'COMMAND "${CMAKE_COMMAND}" -E env "HELPER=/path"')
        self.assertEqual(audit.release_problems(lock, wrapped), [])
        unlocked = wrapped.replace("--locked", "")
        self.assertTrue(audit.release_problems(lock, unlocked))
        self.assertTrue(audit.release_problems(lock, unlocked[:-1] + " COMMAND echo --locked)"))
        self.assertTrue(audit.release_problems(lock, command + "\n" + unlocked))
        self.assertEqual(audit.release_problems(lock, command), [])
        self.assertTrue(audit.release_problems(lock, command.replace("--locked", "") + " # --locked"))
        self.assertTrue(audit.release_problems(lock, command + "\n" + command.replace("--locked", "--release")))
        self.assertTrue(audit.release_problems(lock + 'source = "git+https://example.invalid/x#abcdef"', command))
        self.assertTrue(audit.release_problems("", command))

    def test_window_shortcuts_and_primary_paste_scope(self):
        view = Path("FileView.qml")
        for text, rule in [("Qt.ApplicationShortcut", "KBD-087"),
                           ("org.freedesktop.portal.GlobalShortcuts", "KBD-086"),
                           ("pastePrimary()", "SEL-017")]:
            with self.subTest(text=text):
                self.assertIn(rule, audit.process_policy(view, text)[0])
        self.assertEqual(audit.process_policy(view, "button === Qt.MiddleButton"), [])
        self.assertEqual(audit.process_policy(Path("Editor.qml"), "pastePrimary()"), [])

    def test_process_policy_detects_locale_mutation_and_sqpoll(self):
        for text, rule in [("::setlocale (LC_ALL, lang)", "I18N-035"),
                           ("flags |= IORING_SETUP_SQPOLL", "VFS-031"),
                           ("ring.setup_sqpoll(100)", "VFS-031")]:
            with self.subTest(text=text):
                self.assertIn(rule, audit.process_policy(Path("dummy"), text)[0])
        self.assertEqual(audit.process_policy(Path("dummy"), "QLocale::system()"), [])


    def test_workspace_skip_baseline_rejects_growth_and_substitution(self):
        def sample(names):
            return "".join(f"---- {name} stdout ----\nSKIPPED {name}: fixture unavailable\n" for name in names)
        names = sorted(audit.CI_SKIPS)
        self.assertEqual(audit.unexpected_skips(sample(names), len(names)), "")
        self.assertEqual(audit.unexpected_skips(sample(names[:1]), 1), "")
        self.assertEqual(audit.unexpected_skips("", 0), "")
        self.assertTrue(audit.unexpected_skips(sample(names + ["new"]), len(names) + 1))
        self.assertIn("new", audit.unexpected_skips(sample(["new"]), 1))
        self.assertTrue(audit.unexpected_skips(sample(names), len(names) + 1))
        self.assertTrue(audit.unexpected_skips("", 1), "ignored libtest case must fail CI")

    def test_absence_requires_a_nonfollowing_lookup(self):
        fixture = r'''assert!(!path.exists());
assert!(
    !dir.join("file").exists(), "leftover"
);
assert!(source.exists());
assert_absent!(path);
// assert!(!path.exists());
let example = "assert!(!sample.exists())";
assert!(entry.object_path.symlink_metadata().is_err());
assert!(
    fs::symlink_metadata(&link).is_err(), "gone"
);
assert!(fs::symlink_metadata(&link).is_err_and(|e| e.kind() == ErrorKind::NotFound));
assert!(fs::symlink_metadata(&link).is_ok());
// assert!(target.symlink_metadata().is_err());
'''
        self.assertEqual(list(audit.ambiguous_absence(fixture)), [1, 2, 9, 10])

    def test_assertions_distinguish_nested_commas_and_multiline_messages(self):
        fixture = r'''assert!(ok(1, "x,y"));
assert!(matches!(value, Some((a,b))),);
assert!(
    values.contains(&[1, 2]),
    // invariant
    "expected tuple at {path}"
);
let demo = r#"assert!(example)"#;
/* assert!(disabled) */
assert!(foo::<A, B>());
assert!(false, r#"message with a comma, and brackets )"#);
'''
        self.assertEqual(list(audit.bare_assertions(fixture)), [1, 2, 10])

    def test_mixed_bridge_and_test_items_do_not_hide_production_unsafe(self):
        source = r"""
        #[cxx_qt::bridge(namespace = "a")]
        mod ffi { unsafe extern "C++" {} }
        #[cfg(test)]
        mod fixtures { fn test() { unsafe { f() } } }
        const LABEL: &str = r#"unsafe { a() }"#;
        unsafe impl Send for Handle {}
        #[cfg(test)] mod separate;
        fn product() { unsafe
            { f() } } // unsafe
        """
        self.assertEqual(audit.unsafe_sites(source), 3)
        injected = source.replace('extern "C++" {}', 'extern "C++" {} fn extra() { unsafe { op() } }')
        self.assertEqual(audit.unsafe_sites(injected), 4)
        self.assertEqual(audit.unsafe_sites('unsafe extern "C++" {}'), 1)

    def test_source_contracts_reject_regressions(self):
        for source in ('value.unwrap()', 'todo!()', 'thread::sleep(d)', 'Box::leak(x)',
                       '#[cfg(test)] pub fn hidden() {}', '#[rustfmt::skip]', 'Command::new("/bin/sh")'):
            self.assertTrue(audit.source_contract(Path("src/file.rs"), source), source)
        self.assertFalse(audit.source_contract(Path("src/file.rs"), 'let s = "value.unwrap()";'))
        for source in ('import Qt.labs.platform', 'FileDialog {}', 'eval(script)', 'console.log(x)',
                       'required property int index', 'color: "#123456"',
                       'Loader { sourceComponent: Image { asynchronous: true } }'):
            self.assertTrue(audit.source_contract(Path("GalleryView.qml"), source), source)
        self.assertFalse(audit.source_contract(Path("GalleryView.qml"),
                         'Loader {\n asynchronous: true\n sourceComponent: Item {} }'))

    def test_qml_embedding_rejects_actual_resources_and_literals(self):
        cases = [
            ('const UI: &str = include_str!("../../qml/FileView.qml");', ".rs"),
            ('const UI: &str = include_str /* comment */ ! (r#"FileView.qml"#);', ".rs"),
            ('include_str!["FileView.qml"]', ".rs"),
            ('include_str!{"FileView.qml"}', ".rs"),
            ('include_str!(concat!(env!("ROOT"), "/FileView.qml"))', ".rs"),
            ('const UI: &str = r###"import QtQuick\nItem { width: 1 }"###;', ".rs"),
            ('const UI: &str = "Item { width: 1 }";', ".rs"),
            ('const UI: &str = "import QtQuick\\nItem {}";', ".rs"),
            ('Item {}', ".qml"),
            ('<RCC><qresource><file>../../qml/View.qml</file></qresource></RCC>', ".qrc"),
            ('<RCC><qresource><file alias="View.qml">blob</file></qresource></RCC>', ".qrc"),
        ]
        for source, suffix in cases:
            with self.subTest(source=source):
                self.assertTrue(audit.embeds_qml(source, suffix))

    def test_qml_embedding_ignores_mentions_comments_and_other_resources(self):
        cases = [
            ('format!("Undo {id:?} rejected {file:#?}");', ".rs"),
            ('format!("SKIPPED {test}: {reason}"); format!("Field{index}\\0value");', ".rs"),
            ("let quote = '\"'; const NAME: &str = \"FileView.qml\";", ".rs"),
            ('/// FileView.qml translates these catalogs.\nconst RU: &str = include_str!("ru.ts");', ".rs"),
            ('const NAME: &str = "FileView.qml"; const RU: &str = include_str!("ru.ts");', ".rs"),
            ('// include_str!("FileView.qml")\nconst RU: &str = include_str!("ru.ts");', ".rs"),
            ('/* outer /* nested */ include_str!("FileView.qml") */', ".rs"),
            ('const EXAMPLE: &str = r#"include_str!("FileView.qml")"#;', ".rs"),
            ('const URI: &str = "https://example.test"; const RU: &str = include_str!("ru.ts");', ".rs"),
            ('<RCC><!-- FileView.qml --><qresource><file>ru.ts</file></qresource></RCC>', ".qrc"),
        ]
        for source, suffix in cases:
            with self.subTest(source=source):
                self.assertFalse(audit.embeds_qml(source, suffix))

    def test_nested_child_and_multiple_binaries(self):
        log = ("running 2 tests\ntest watchdog ... running 1 test\n" + result(1)
               + "ok\n" + result(2) + "running 0 tests\n" + result(0)
               + "running 3 tests\n" + result(2, ignored=1))
        self.assertEqual(audit.parse_test_results(log), (4, 0, 1))

    def test_failed_tests_and_incomplete_logs(self):
        self.assertEqual(audit.parse_test_results("running 2 tests\n" + result(1, 1)), (1, 1, 0))
        for output in ("", result(), "running 2 tests\n", "running 2 tests\nrunning 1 test\n" + result(1)):
            with self.subTest(output=output), self.assertRaises(ValueError):
                audit.parse_test_results(output)

    def measure(self, responses):
        stream = io.StringIO()
        with patch.object(audit.subprocess, "run", side_effect=responses) as run, contextlib.redirect_stdout(stream):
            measured = audit.measure_suite()
        return measured, run, stream.getvalue()

    def test_standalone_integration_does_not_depend_on_shell_or_x11(self):
        for file, fragment, rule in [
            ("drive.rs", 'Command::new("/usr/bin/mount")', "042"),
            ("drive.cpp", 'QProcess::execute(QStringLiteral("mount"), args)', "042"),
            ("view.cpp", 'XOpenDisplay(nullptr)', "126"),
            ("app.cpp", 'atom("_NET_WM_STATE")', "126"),
            ("D.qml", 'x: parent.mapToGlobal(0,0).x', "124"),
            ("D.qml", 'import qs.services', "169"),
            ("D.qml", 'import Quickshell.Io', "169"),
        ]:
            with self.subTest(fragment=fragment):
                errors = audit.process_policy(Path(file), fragment)
                self.assertIn("REQ-INT-" + rule, str(errors))
        self.assertEqual(audit.process_policy(Path("D.qml"), 'import Hics.Files 1.0'), [])
        self.assertEqual(audit.process_policy(Path("nfs.rs"), 'format!("mount --mkdir {args}")'), [])

    def test_model_role_access_is_bounded_to_cached_calls(self):
        header = "int count() const { return static_cast<int>(m_rows.size()); }"
        body = "const auto& row=m_rows.at(index.row()); return row.name;"
        actual = (audit.CRATES / "hics-fm-qt/cpp/folder_model_shim.h").read_text()
        decoded = body.replace("row.name;", "row.name() + row.uri();")
        self.assertEqual(audit.model_access_problems(decoded, actual, ""), [])
        for token in ("leaf->text()", "bytes.data()", "description->prefix"):
            injected = actual.replace(token, "readDirectory()")
            self.assertTrue(audit.model_access_problems(decoded, injected, ""), token)
        self.assertEqual(audit.model_access_problems(body, header, ""), [])
        for extra in ["bridge.fetch(row);", "readFile(row);", "q.read(row);"]:
            with self.subTest(extra=extra):
                self.assertTrue(audit.model_access_problems(body + extra, header, ""))
        self.assertTrue(audit.model_access_problems(body, "int count() const;", ""))
        self.assertTrue(audit.model_access_problems(body, header, "QSortFilterProxyModel proxy;"))

    def test_assertions_require_nonblank_context_and_handle_raw_byte_literals(self):
        fixture = r'''assert!(ok, "");
assert!(ok, "   ");
assert!(ok, r#""#);
assert!(parse(br#"{"uri":"file:///a","v":1}"#).is_err(), "unexpected valid JSON");
assert!(parse(br#"{"uri":"file:///a","v":1}"#).is_err());
assert!(call::<A, S>());
assert!(!path.try_exists()?, "gone");
assert!(matches!(path.try_exists(), Ok(false)), "gone");
'''
        self.assertEqual(list(audit.bare_assertions(fixture)), [1, 2, 3, 5, 6])
        self.assertEqual(list(audit.ambiguous_absence(fixture)), [7, 8])

    def test_first_failed_invariant_survives_large_output(self):
        log = ("failures:\n\n---- undo stdout ----\nexpected original, got replacement\n"
               "---- copy stdout ----\nexpected 12 bytes, got 3\n" + "x" * 80000 + "final summary")
        measured, _, output = self.measure([subprocess.CompletedProcess([], 0, "", ""),
                                            subprocess.CompletedProcess([], 101, log, "failed")])
        self.assertIsNone(measured)
        for marker in ["expected original", "expected 12 bytes", "final summary"]:
            self.assertIn(marker, output)
        self.assertLess(len(output), 12000)

    def test_verbose_fixture_cannot_hide_a_late_assertion(self):
        diagnostic = ("thread 'unlink' panicked at case.rs:5:7:\n"
                      "assertion failed: undo left dangling link at fixture/link\n"
                      "  left: Ok(Symlink)\n right: Err(NotFound)")
        log = ("failures:\n---- unlink stdout ----\nseed=7\n" + "x" * 9000 + "\n"
               + diagnostic + "\n---- copy stdout ----\n" + "y" * 9000
               + "\nError: expected 12 bytes, got 3\nfailures:\n" + "z" * 3000)
        excerpt = audit.failure_excerpt(log)
        for expected in ["seed=7", diagnostic, "Error: expected 12 bytes, got 3"]:
            self.assertIn(expected, excerpt)
        self.assertLess(len(excerpt), 11000)
        interrupted = "failures:\n---- unlink stdout ----\n" + "x" * 8000 + "\n" + diagnostic + "\n" + "y" * 4000
        self.assertIn(diagnostic, audit.failure_excerpt(interrupted))

    def test_prebuild_failure_stops_before_tests(self):
        measured, run, output = self.measure([subprocess.CompletedProcess([], 101, "", "compile failed")])
        self.assertIsNone(measured)
        self.assertEqual(run.call_count, 1)
        self.assertIn("prebuild rc=101", output)

    def test_nonzero_exit_overrides_successful_subtests(self):
        measured, _, output = self.measure([
            subprocess.CompletedProcess([], 0, "", ""),
            subprocess.CompletedProcess([], 101, "running 2 tests\n" + result(), "doctest build failed"),
        ])
        self.assertIsNone(measured)
        self.assertIn("cargo test rc=101", output)

    def test_skip_debt_and_phase_reporting_are_visible(self):
        measured, run, output = self.measure([
            subprocess.CompletedProcess([], 0, "", ""),
            subprocess.CompletedProcess([], 0, "running 2 tests\n---- fixture stdout ----\nSKIPPED fixture: unavailable\nSKIPPED fixture: second reason\n" + result(), ""),
        ])
        self.assertEqual(measured[0], 1)
        self.assertIn("--show-output", run.call_args.args[0])
        self.assertIn("prebuild wall time", output)
        self.assertIn("includes any rebuild", output)
        self.assertIn("passed=1 skipped=1 failed=0", output)
        self.assertNotIn("PASS", output)


if __name__ == "__main__":
    unittest.main()
