#!/usr/bin/env python3
"""Fixtures for the audit only; never starts Cargo or the product."""
import contextlib
import importlib.util
import io
import subprocess
import unittest
from pathlib import Path
from unittest.mock import patch

spec = importlib.util.spec_from_file_location("suite_audit", Path(__file__).with_name("check-test-suite.py"))
audit = importlib.util.module_from_spec(spec)
spec.loader.exec_module(audit)


def result(passed=2, failed=0, ignored=0):
    return f"test result: ok. {passed} passed; {failed} failed; {ignored} ignored; 0 measured; 0 filtered out; finished in 0.00s\n"


class AuditTests(unittest.TestCase):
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
            subprocess.CompletedProcess([], 0, "running 2 tests\nSKIPPED fixture: unavailable\n" + result(), ""),
        ])
        self.assertEqual(measured[0], 2)
        self.assertIn("--show-output", run.call_args.args[0])
        self.assertIn("prebuild wall time", output)
        self.assertIn("includes any rebuild", output)
        self.assertIn("exact conditional skip count unavailable", output)
        self.assertNotIn("PASS", output)


if __name__ == "__main__":
    unittest.main()
