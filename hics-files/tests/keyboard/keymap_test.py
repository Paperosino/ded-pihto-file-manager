"""Mutation tests for the map itself. No window or application required."""
import sys
import tempfile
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

    def test_confirmation_requires_each_independent_outcome(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            folder = root / "danger-confirm"
            folder.mkdir()
            for mode in ("enter", "return", "swap", "cancel"):
                (folder / (mode + ".log")).write_text(f"PASS danger-confirm {mode}\n")
            keymap.check_confirmation(root)
            for log in folder.iterdir():
                original = log.read_text()
                for bad in ("", original * 2, original + "FAIL stale\n",
                            original + "Ambiguous shortcut\n", "PASS danger-confirm other\n"):
                    log.write_text(bad)
                    with self.assertRaises(ValueError):
                        keymap.check_confirmation(root)
                log.write_text(original)

    def test_partition(self):
        cases = keymap.manifest()
        self.assertEqual(len(cases), 126)
        self.assertEqual({i for i, (_, kind, _) in cases.items() if kind == "route"},
                         set(keymap.ROUTES) | set(keymap.DEDICATED))
        keymap.window_source([result.split("/")[0] for _, kind, result in cases.values()
                              if kind == "window"])
        keymap.view_source()

    def test_tab_range_and_contexts(self):
        cases = keymap.manifest()
        tabs = [(key, code) for i, key, _, code in keymap.gestures(cases) if i == 51]
        self.assertEqual(tabs, [(f"Alt+{i}", f"numberedTab{i}") for i in range(1, 10)])
        for region, view in [(57, 61), (58, 62), (59, 63)]:
            row, kind, expected = cases[region]
            self.assertEqual(kind, "region")
            self.assertEqual(row[1], cases[view][0][1])
            self.assertEqual(expected.split("/")[0], cases[view][2])

    def test_portable_key_names(self):
        from PySide6.QtGui import QKeySequence
        for i, key, kind, _ in keymap.gestures(keymap.manifest()):
            if kind not in {"gap", "route"}:
                self.assertTrue(QKeySequence(key).toString(), i)

    def test_deletion(self):
        self.mutate("CASES.md", lambda s: s.rsplit("\n", 2)[0])
        self.mutate("CASES.md", lambda s: s.replace("keyboard-terminal", "external"))

    def test_duplicate(self):
        self.mutate("CASES.md", lambda s: s + s.splitlines()[-1])

    def test_incomplete_exception(self):
        tested, gaps = (keymap.TESTS / name for name in ("CASES.md", "EXCEPTIONS.md"))
        first = next(line for line in tested.read_text().splitlines() if line.startswith("| 1 |"))
        bad = first.rsplit("|", 3)[0] + "| gap | TODO |"
        files = {tested: tested.read_text().replace(first, ""), gaps: gaps.read_text() + bad + "\n"}
        read = Path.read_text
        with patch.object(Path, "read_text", lambda p: files[p] if p in files else read(p)):
            with self.assertRaises(ValueError) as error:
                keymap.manifest()
            self.assertEqual(str(error.exception), bad)

    def test_repeated_exception(self):
        # Keep the duplicate-reason check meaningful even with zero or one open gap.
        keymap.validate_gaps({1: "first", 2: "second"}, {1, 2})
        with self.assertRaisesRegex(ValueError, "repeated reasons"):
            keymap.validate_gaps({1: "first", 2: "first"}, {1, 2})

    def test_unreviewed_exception(self):
        files = {path: path.read_text() for path in keymap.TESTS.glob("*.md")}
        tested, gaps = (keymap.TESTS / name for name in ("CASES.md", "EXCEPTIONS.md"))
        first = next(line for line in files[tested].splitlines() if line.startswith("| 1 |"))
        files[tested] = files[tested].replace(first, "")
        files[gaps] += first.rsplit("|", 3)[0] + "| gap | This invented reason should not silently replace coverage. |\n"
        read = Path.read_text
        with patch.object(Path, "read_text", lambda p: files[p] if p in files else read(p)):
            with self.assertRaisesRegex(ValueError, "Review changed"):
                keymap.manifest()

    def test_wrong_context_or_key(self):
        for replacement in ("| окно | 2 |", "| вид | 1 |"):
            self.mutate("CASES.md", lambda s: s.replace("| вид | 2 |", replacement, 1))
        self.mutate("CASES.md", lambda s: s.replace("`Ctrl+Enter`", "`Ctrl+Space`", 1))


if __name__ == "__main__":
    unittest.main()
