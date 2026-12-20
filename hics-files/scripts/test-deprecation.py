#!/usr/bin/env python3
import unittest
import check_deprecation as gate


def history(*releases):
    return "\n".join(f"## {v}\n{body}" for v, body in releases)


class DeprecationHistory(unittest.TestCase):
    def test_two_warning_releases_allow_removal(self):
        text = history(("1.0", "### Deprecated\n- old-widget\n"), ("1.1", "### Deprecated\n- old-widget\n"), ("2.0", "### Removed\n- old-widget\n"))
        self.assertEqual(gate.errors(text), [])

    def test_one_or_zero_warning_releases_block_removal(self):
        for releases in (
            (("1.0", "### Deprecated\n- old-widget\n"), ("2.0", "### Removed\n- old-widget\n")),
            (("1.0", "### Removed\n- old-widget\n"),),
        ):
            self.assertTrue(gate.errors(history(*releases)))

    def test_warnings_after_removal_do_not_count(self):
        text = history(("2.0", "### Removed\n- old-widget\n"), ("2.1", "### Deprecated\n- old-widget\n"), ("2.2", "### Deprecated\n- old-widget\n"))
        self.assertTrue(gate.errors(text))

    def test_same_release_duplicates_do_not_count_as_two_releases(self):
        text = history(("1.0", "### Deprecated\n- old-widget\n- old-widget\n"), ("2.0", "### Removed\n- old-widget\n"))
        self.assertTrue(gate.errors(text))

    def test_other_items_do_not_authorize_removal(self):
        text = history(("1.0", "### Deprecated\n- other\n"), ("1.1", "### Deprecated\n- other\n"), ("2.0", "### Removed\n- old-widget\n"))
        self.assertTrue(gate.errors(text))


if __name__ == "__main__":
    unittest.main()
