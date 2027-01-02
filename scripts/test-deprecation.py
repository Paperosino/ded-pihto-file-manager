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

    def test_alias_or_repeated_version(self):
        for alias in ("1.0", "1.0.0", "0.9"):
            with self.subTest(alias=alias):
                self.assertTrue(gate.errors(history(("1.0", ""), (alias, ""))))

    def test_full_identifier(self):
        for key in ("api::open", "api—open", "`api: open`"):
            with self.subTest(key=key):
                entry = f"### Deprecated\n- {key}: migrate"
                text = history(("1.0", entry), ("1.1", entry), ("2.0", f"### Removed\n- {key}"))
                self.assertEqual(gate.errors(text), [])
                self.assertTrue(gate.errors(text.replace("Removed\n- " + key, "Removed\n- api")))

    def test_reintroduction_resets_warnings(self):
        entry = "### Deprecated\n- old"
        removal = "### Removed\n- old"
        self.assertTrue(gate.errors(history(("1.0", entry), ("1.1", entry),
                                            ("2.0", removal), ("3.0", removal))))

    def test_other_items_do_not_authorize_removal(self):
        text = history(("1.0", "### Deprecated\n- other\n"), ("1.1", "### Deprecated\n- other\n"), ("2.0", "### Removed\n- old-widget\n"))
        self.assertTrue(gate.errors(text))


if __name__ == "__main__":
    unittest.main()
