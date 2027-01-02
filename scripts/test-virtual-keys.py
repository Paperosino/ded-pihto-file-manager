"""K-06, K-07 and K-09 predicate tests. No accessibility bus or application is started."""
import unittest
from pathlib import Path
from unittest.mock import Mock, patch

import gi
gi.require_version("Atspi", "2.0")
from virtual_keys import Atspi, all_selected, exact_selection, match_rows, trash_transition


class TrashTransition(unittest.TestCase):
    def setUp(self):
        self.source = Path("/fixture/from here")
        self.trash = Path("/fixture/Trash")
        self.files = {"one": b"1", "two": b"2"}
        self.identities = {"one": 31, "two": 32}
        self.stored = {self.trash / "files" / n: value for n, value in self.files.items()}
        self.receipts = {self.trash / "info" / (n + ".trashinfo"):
                         "[Trash Info]\nPath=/fixture/from%20here/" + n for n in self.files}
        self.entries = {**self.stored, **self.receipts}
        self.links = set()
        self.enterContext(patch.object(Path, "iterdir", lambda p: (f for f in self.entries if f.parent == p)))
        self.enterContext(patch.object(Path, "exists", lambda p: p in self.entries))
        self.enterContext(patch.object(Path, "is_file", lambda p: p in self.entries))
        self.enterContext(patch.object(Path, "is_symlink", lambda p: p in self.links))
        self.enterContext(patch.object(Path, "read_bytes", lambda p: self.entries[p]))
        self.enterContext(patch.object(Path, "read_text", lambda p: self.entries[p]))
        self.enterContext(patch.object(Path, "stat", lambda p: Mock(st_ino=self.identities[p.name])))

    def matches(self, restored=False):
        return trash_transition(self.source, self.trash, self.files, {"one": 31, "two": 32},
                                restored=restored)

    def test_receipt_must_identify_exact_source(self):
        self.assertTrue(self.matches())
        receipt = self.trash / "info/two.trashinfo"
        for value in ("Path=/wrong/two", self.receipts[receipt] + "\nPath=/other"):
            self.entries[receipt] = value
            self.assertFalse(self.matches())
        self.entries.pop(receipt)
        self.assertFalse(self.matches())

    def test_moved_file_identity_and_contents(self):
        self.identities["two"] = 99
        self.assertFalse(self.matches())
        self.identities["two"] = 32
        self.entries[self.trash / "files/two"] = b"wrong"
        self.assertFalse(self.matches())

    def test_undo_rejects_leftovers(self):
        self.entries = {self.source / n: value for n, value in self.files.items()}
        self.assertTrue(self.matches(restored=True))
        for path in (*self.stored, *self.receipts, self.source / "stray"):
            self.entries[path] = b"leftover"
            self.assertFalse(self.matches(restored=True))
            self.entries.pop(path)
        self.links.add(self.trash / "files/two")
        self.assertFalse(self.matches(restored=True))


class Listing(unittest.TestCase):
    def setUp(self):
        self.paths = (Path("draft"), Path("copy"))
        self.table = Mock()
        self.table.get_child_count.return_value = 2
        self.rows = [Mock(), Mock()]
        self.table.get_child_at_index.side_effect = self.rows.__getitem__
        for row, name in zip(self.rows, ("copy", "draft")):
            row.get_role.return_value = Atspi.Role.LIST_ITEM
            row.get_name.return_value = f"\u2068{name}\u2069"
            row.get_state_set.return_value.contains.return_value = name == "draft"

    def test_exact_selection_one_pass(self):
        self.assertTrue(match_rows(self.table, self.paths, self.paths[:1]))
        self.table.get_child_count.assert_called_once_with()
        self.assertEqual(self.table.get_child_at_index.call_count, 2)
        for row in self.rows:
            row.get_name.assert_called_once_with()
            row.get_role.assert_called_once_with()
            row.get_state_set.assert_called_once_with()
        self.assertFalse(match_rows(self.table, self.paths, ()))
        self.assertFalse(match_rows(self.table, self.paths, self.paths))
        self.rows[1].get_state_set.return_value = None
        self.assertFalse(match_rows(self.table, self.paths, self.paths[:1]))
        self.assertTrue(match_rows(self.table, self.paths))

    def test_transient_and_duplicate_rows(self):
        self.assertFalse(match_rows(self.table, self.paths[:1]))
        self.assertFalse(match_rows(self.table, (Path("a/copy"), Path("b/copy"))))
        for name in ("copy", "unexpected", None):
            self.rows[1].get_name.return_value = name
            self.assertFalse(match_rows(self.table, self.paths))
        self.rows[1].get_name.return_value = "draft"
        self.rows[1].get_role.return_value = Atspi.Role.LABEL
        self.assertFalse(match_rows(self.table, self.paths))
        self.rows[1] = None
        self.assertFalse(match_rows(self.table, self.paths))


class FilterSelection(unittest.TestCase):
    def setUp(self):
        self.table = Mock()
        self.table.get_child_count.return_value = 121
        self.rows = [Mock() for _ in range(121)]
        self.table.get_child_at_index.side_effect = self.rows.__getitem__
        for row in self.rows:
            row.get_state_set.return_value.contains.side_effect = {Atspi.StateType.SELECTED}.__contains__

    def test_one_state_read_per_row(self):
        self.rows[-1].get_state_set.return_value.contains.side_effect = {
            Atspi.StateType.SELECTED, Atspi.StateType.FOCUSED
        }.__contains__
        self.assertTrue(all_selected(self.table, require_focus=True))
        self.assertEqual(self.table.get_child_at_index.call_count, 121)
        for row in self.rows:
            row.get_state_set.assert_called_once_with()

    def test_fresh_state_and_selection_beyond_focus(self):
        self.assertTrue(all_selected(self.table))
        self.assertFalse(all_selected(self.table, require_focus=True))
        self.rows[0].get_state_set.return_value.contains.side_effect = {
            Atspi.StateType.SELECTED, Atspi.StateType.FOCUSED
        }.__contains__
        self.assertTrue(all_selected(self.table, require_focus=True))
        self.rows[-1].get_state_set.return_value.contains.side_effect = lambda state: False
        self.assertFalse(all_selected(self.table, require_focus=True))

    def test_range_rejects_stray_offscreen_selection(self):
        expected = (2, 3, 4, 5)
        for i, row in enumerate(self.rows):
            row.get_state_set.return_value.contains.side_effect = lambda state, i=i: i in expected
        self.assertTrue(exact_selection(self.table, expected))
        self.assertFalse(exact_selection(self.table, (*expected, 121)))
        self.rows[120].get_state_set.return_value.contains.side_effect = lambda state: True
        self.assertFalse(exact_selection(self.table, expected))
        self.rows[120].get_state_set.return_value.contains.side_effect = lambda state: False
        self.rows[3].get_state_set.return_value.contains.side_effect = lambda state: False
        self.assertFalse(exact_selection(self.table, expected))
        self.rows[3].get_state_set.return_value.contains.side_effect = lambda state: True
        self.rows[7] = None
        self.assertFalse(exact_selection(self.table, expected))

    def test_pending_table(self):
        self.table.get_child_count.return_value = 120
        self.assertFalse(all_selected(self.table))
        self.table.get_child_count.return_value = 121
        self.rows[0].get_state_set.return_value = None
        self.assertFalse(all_selected(self.table))
        self.rows[0] = None
        self.assertFalse(all_selected(self.table))


if __name__ == "__main__":
    unittest.main()
