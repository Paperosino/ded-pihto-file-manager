#!/usr/bin/env python3
"""Exercise failure paths without dumping filenames, config or file content."""
import unittest
from fixture_checks import expect_equal


class Diagnostics(unittest.TestCase):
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
