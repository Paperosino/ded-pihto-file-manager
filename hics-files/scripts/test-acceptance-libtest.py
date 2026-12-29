"""Synthetic Cargo/libtest transcripts. Never create artifacts or start Cargo."""
import io
import json
from pathlib import Path
import runpy
import subprocess
import sys
import unittest
from unittest.mock import Mock, patch

import acceptance_libtest as route

ROOT = Path(__file__).resolve().parents[1]
PACKAGE = "hics-fm-core"
DIRECTORY = ROOT / "crates" / PACKAGE
SHA = "a" * 40
HOST = "x86_64-unknown-linux-gnu"
NAME = "tests::alpha"
CMD = ["cargo", "test", "--locked", "--offline", "-p", PACKAGE, NAME, "--", "--exact"]
OK = f"test {NAME} ... ok\ntest result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 1 filtered out"


class Routing(unittest.TestCase):
    def setUp(self):
        self.env = {"CARGO_TARGET_DIR": str(ROOT / "fiction"), "RUST_TEST_THREADS": "5"}
        self.fields = {"CARGO_MANIFEST_DIR": str(DIRECTORY), "LD_LIBRARY_PATH": "/fiction"}
        self.artifacts = []
        self.inventory = {}
        self.head = SHA
        self.add("unit", "lib", [NAME, NAME + "_suffix", "same", "skipped"], ["skipped"])
        self.add("integration", "test", ["same", "real_integration"], [])
        self.stage = Mock(return_value=0)
        self.log = Mock()
        self.log.read_text.return_value = OK
        self.stamp = self.enterContext(patch.object(route, "_stamp", return_value=(1, 2, 3, 4, 5)))
        self.commands = []

    def add(self, target, kind, names, ignored):
        path = str(ROOT / "fiction/debug/deps" / target)
        self.artifacts.append(dict(reason="compiler-artifact", package_id="core",
                                   manifest_path=str(DIRECTORY / "Cargo.toml"),
                                   target=dict(kind=[kind], test=True),
                                   profile=dict(test=True), executable=path))
        self.inventory[path] = (names, ignored)

    def capture(self, cmd, cwd, env):
        self.commands.append(cmd)
        if cmd[0] == "git":
            return self.head
        if cmd[0] == "cargo":
            self.assertEqual(cwd, ROOT)
            self.assertEqual(env, self.env)
            if "--no-run" in cmd:
                self.assertIn("--message-format=json", cmd)
                return "\n".join(map(json.dumps, self.artifacts +
                                     [dict(reason="build-finished", success=True)]))
            self.assertEqual(cmd[-2:], ["--", "--list"])
            return "\n".join(json.dumps(dict(binary=p, cwd=str(DIRECTORY), fields=self.fields,
                                               digest=route._digest({**env, **self.fields})))
                             for p in self.inventory)
        self.assertEqual(cwd, DIRECTORY)
        self.assertEqual(env, {**self.env, **self.fields})
        self.assertIn(cmd[1:], [["--list"], ["--list", "--ignored"]])
        names = self.inventory[cmd[0]]["--ignored" in cmd]
        return "".join(f"{n}: test\n" for n in names) + f"\n{len(names)} tests, 0 benchmarks\n"

    def prepare(self, **kwargs):
        with patch.object(Path, "resolve", lambda path, **kw: path), \
                patch.object(Path, "is_file", return_value=True), patch.object(route.os, "access", return_value=True):
            return route.prepare(ROOT, kwargs.get("package", PACKAGE), self.env, host=HOST,
                                 revision=SHA, capture=kwargs.get("capture", self.capture))

    def execute(self, session, name=NAME):
        with patch.object(Path, "open", side_effect=lambda *a: io.BytesIO(b"fake")):
            return session.run(CMD[:-3] + [name, "--", "--exact"], self.log, self.env, self.stage)

    def test_exact_fresh_process_and_package_environment(self):
        session = self.prepare()
        self.assertIsNone(session.reason)
        for _ in range(2):
            self.assertEqual(self.execute(session), 0)
        self.assertEqual(self.stage.call_count, 2)
        self.assertEqual(sum("--no-run" in c for c in self.commands), 1)
        argv, _, env = self.stage.call_args.args
        self.assertEqual(argv[-4:], [str(DIRECTORY), next(iter(self.inventory)), NAME, "--exact"])
        self.assertEqual(env, {**self.env, **self.fields})
        self.assertEqual(len(session.sha256), 1)

    def test_integration_selected_by_complete_name(self):
        self.log.read_text.return_value = OK.replace(NAME, "real_integration")
        self.execute(self.prepare(), "real_integration")
        self.assertEqual(self.stage.call_args.args[0][-3], list(self.inventory)[1])

    def test_ambiguous_and_ignored_are_never_retried(self):
        session = self.prepare()
        for case in ["same", "skipped"]:
            with self.assertRaises(route.Refused):
                self.execute(session, case)
        self.stage.assert_not_called()

    def test_unknown_and_feature_commands_go_to_cargo_unchanged(self):
        session = self.prepare()
        for cmd in [CMD[:-3] + ["alpha", "--", "--exact"], CMD[:2] + ["--features", "unstable"] + CMD[2:]]:
            session.run(cmd, self.log, self.env, self.stage)
            self.stage.assert_called_with(cmd, self.log, self.env)

    def test_non_native_and_qt_do_not_prepare(self):
        self.assertIsNotNone(self.prepare(package="hics-fm-qt").reason)
        self.env["CARGO_BUILD_TARGET"] = HOST
        self.assertIsNotNone(self.prepare().reason)
        self.assertEqual(self.commands, [])

    def test_untrusted_or_missing_artifact_falls_back(self):
        for executable in ["/foreign/debug/deps/other", None]:
            self.artifacts[0]["executable"] = executable
            self.execute(self.prepare())
            self.stage.assert_called_with(CMD, self.log, self.env)

    def test_environment_or_list_mismatch_falls_back(self):
        for stage in ["--config", "--ignored", "--no-run"]:
            def capture(cmd, cwd, env):
                if stage in cmd:
                    return '{"fields":{}}' if stage == "--config" else "unexpected"
                return self.capture(cmd, cwd, env)
            self.execute(self.prepare(capture=capture))
            self.stage.assert_called_with(CMD, self.log, self.env)

    def test_revision_and_binary_drift_fail_closed(self):
        session = self.prepare()
        self.head = "b" * 40
        with self.assertRaises(route.Refused):
            self.execute(session)
        self.head = SHA
        self.stamp.return_value = (2, 3, 4, 5, 6)
        with self.assertRaises(route.Refused):
            self.execute(session)
        self.stage.assert_not_called()

    def test_failure_is_final(self):
        self.stage.return_value = 101
        self.assertEqual(self.execute(self.prepare()), 101)
        self.stage.assert_called_once()

    def test_zero_ignored_failed_or_different_test_cannot_pass(self):
        session = self.prepare()
        for text in ["", OK.replace(NAME, NAME + "_suffix"), OK.replace("0 ignored", "1 ignored"),
                     OK.replace("1 passed", "0 passed"), OK + "\ntest result: FAILED."]:
            self.log.read_text.return_value = text
            with self.assertRaises(route.Refused):
                self.execute(session)
        self.assertEqual(self.stage.call_count, 5)

    def test_changed_env_falls_back_and_mismatched_runtime_is_not_used(self):
        session = self.prepare()
        changed = dict(self.env, RUST_TEST_THREADS="3")
        session.run(CMD, self.log, changed, self.stage)
        self.stage.assert_called_with(CMD, self.log, changed)
        for key, value in [("digest", "bogus"), ("cwd", str(ROOT))]:
            def capture(cmd, cwd, env):
                data = self.capture(cmd, cwd, env)
                if "--config" in cmd:
                    return "\n".join(json.dumps({**json.loads(line), key: value})
                                     for line in data.splitlines())
                return data
            self.assertIsNotNone(self.prepare(capture=capture).reason)

    def test_sha_changed_during_run_even_on_fallback(self):
        session = self.prepare()
        def mutate(*args):
            self.head = "b" * 40
            return 0
        self.stage.side_effect = mutate
        for name in (NAME, "not_listed"):
            self.head = SHA
            with self.assertRaises(route.Refused):
                self.execute(session, name)

    def test_exec_shim_preserves_process_argv_and_environment(self):
        cmd = [route.__file__, "_exec", str(DIRECTORY), "/fake", NAME, "--exact"]
        with patch.object(sys, "argv", cmd), patch.object(route.os, "chdir") as chdir, \
                patch.object(route.os, "execve") as execute:
            runpy.run_path(route.__file__, run_name="__main__")
            chdir.assert_called_once_with(str(DIRECTORY))
            execute.assert_called_once_with("/fake", cmd[3:], route._initial_env())

    def test_observer_omits_arbitrary_environment_values(self):
        env = {"PRIVATE_SENTINEL": "not-for-output", **self.fields}
        output = subprocess.check_output([sys.executable, "-I", "-B", "-S", route.__file__,
                                          "_observe", "/fake", "--list"], cwd=DIRECTORY, env=env)
        self.assertNotIn(b"not-for-output", output)
        self.assertEqual(json.loads(output)["digest"], route._digest(env))


if __name__ == "__main__":
    unittest.main()
