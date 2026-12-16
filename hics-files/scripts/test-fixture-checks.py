#!/usr/bin/env python3
"""Exercise failure paths without dumping filenames, config or file content."""
import unittest
from fixture_checks import expect_equal, fixture_check


class Diagnostics(unittest.TestCase):
    def test_relation_keeps_input_and_evaluates_once(self):
        values = iter([149, 151])
        with self.assertRaises(AssertionError) as failure:
            fixture_check(next(values), "<=", 137)
        self.assertIn("invariant next(values)", str(failure.exception))
        self.assertIn("expected <= 137, actual 149", str(failure.exception))
        self.assertEqual(next(values), 151)

    def test_named_predicate_keeps_dynamic_context_without_payloads(self):
        token = b"private-marker"
        with self.assertRaises(AssertionError) as failure:
            fixture_check(token.endswith(b"suffix"), invariant="fixture trailer")
        report = str(failure.exception)
        for expected in ("fixture trailer", "token=redacted", "expected truthy, actual false"):
            self.assertIn(expected, report)
        self.assertNotIn("private-marker", report)
        self.assertNotIn("suffix", report)

    def test_private_predicate(self):
        secret = b"do-not-log"
        with self.assertRaises(AssertionError) as failure:
            fixture_check(secret.startswith(b"not-for-log"))
        message = str(failure.exception)
        self.assertIn("secret=redacted", message)
        self.assertIn("expected truthy, actual false", message)
        self.assertNotIn("do-not-log", message)
        self.assertNotIn("not-for-log", message)

    def test_relations(self):
        fixture_check(self, "is", self)
        for relation in ("==", "<=", ">="):
            fixture_check(1, relation, 1)
        for relation in ("!=", "<", "is not"):
            fixture_check(1, relation, 2)
        fixture_check(2, ">", 1)
        fixture_check(1, "in", [1])
        fixture_check(1, "not in", [2])

    def test_equal_nested_data_passes(self):
        expect_equal([{"value": b"data"}], [{"value": b"data"}], case="inventory")

    def test_mismatch_reports_expected_then_actual(self):
        with self.assertRaisesRegex(AssertionError, "width: expected 137, actual 149"):
            expect_equal(149, 137, case="width")

    def test_binary_diff_is_distinguishable_and_private(self):
        with self.assertRaises(AssertionError) as failure:
            expect_equal(b"secret-a", b"secret-b", case="content")
        message = str(failure.exception)
        self.assertNotIn("secret", message)
        self.assertEqual(message.count("bytes[8] sha256="), 2)
        expected, actual = message.split(", actual ")
        self.assertFalse(expected.endswith(actual), "digest must distinguish equal-length payloads")

    def test_nested_config_stays_private(self):
        with self.assertRaises(AssertionError) as failure:
            expect_equal([{"secret": "secret-a"}], [{"secret": "secret-b"}], case="config")
        self.assertNotIn("secret", str(failure.exception))


if __name__ == "__main__":
    unittest.main()
