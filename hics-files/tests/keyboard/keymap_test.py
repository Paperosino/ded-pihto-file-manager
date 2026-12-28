"""Mutation tests for the map itself. No window or application required."""
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "qa/keyboard"))
import keymap


class MapTests(unittest.TestCase):
    def mutate(self, filename, change):
        target = keymap.TESTS / filename
        read = Path.read_text
        old = read(target)
        new = change(old)
        self.assertNotEqual(old, new)
        with patch.object(Path, "read_text", lambda p: new if p == target else read(p)):
            with self.assertRaises(ValueError):
                keymap.manifest()

    def test_partition(self):
        cases = keymap.manifest()
        self.assertEqual(len(cases), 126)
        self.assertEqual({i for i, (_, kind, _) in cases.items() if kind == "route"},
                         set(keymap.ROUTES))
        keymap.window_source([result.split("/")[0] for _, kind, result in cases.values()
                              if kind == "window"])
        keymap.view_source()

    def test_portable_key_names(self):
        from PySide6.QtGui import QKeySequence
        for i, (row, kind, _) in keymap.manifest().items():
            if kind not in {"gap", "route"}:
                self.assertTrue(QKeySequence(keymap.chord(row)).toString(), i)

    def test_deletion(self):
        for name in ("CASES.md", "EXCEPTIONS.md"):
            self.mutate(name, lambda s: s.rsplit("\n", 2)[0])

    def test_duplicate(self):
        self.mutate("CASES.md", lambda s: s + s.splitlines()[-1])

    def test_incomplete_exception(self):
        self.mutate("EXCEPTIONS.md", lambda s: s.rsplit("|", 2)[0] + "| TODO |")

    def test_wrong_context_or_key(self):
        for replacement in ("| окно | 2 |", "| вид | 1 |"):
            self.mutate("CASES.md", lambda s: s.replace("| вид | 2 |", replacement, 1))
        self.mutate("CASES.md", lambda s: s.replace("`Ctrl+Enter`", "`Ctrl+Space`", 1))


if __name__ == "__main__":
    unittest.main()
