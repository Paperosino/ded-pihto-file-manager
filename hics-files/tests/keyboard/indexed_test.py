"""Cross-check dynamically generated actions against real window shortcuts."""
from pathlib import Path
import sys
import unittest

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "qa/keyboard"))
import acceptance


class IndexedBindings(unittest.TestCase):
    def test_tab_bindings_and_collision(self):
        text = (ROOT / "qml/Hics/Files/HicsFileManager.qml").read_text()
        expanded = acceptance.expand_indexed_bindings(text)
        actions, variables, _ = acceptance.parse_registry(expanded)
        shortcuts = acceptance.parse_shortcuts(expanded, variables)
        expected = [(f"Alt+{i}", f"numberedTab{i}") for i in range(1, 10)]
        self.assertEqual([(k, a["code"]) for a in actions if a["code"].startswith("numberedTab")
                          for k in a["keys"]], expected)
        self.assertEqual([(k, c) for s in shortcuts for c in s["codes"]
                          if c.startswith("numberedTab") for k in s["chords"]], expected)
        conflict = 'Shortcut { sequence: "Alt+7"; onActivated: registry.dispatch("back") }'
        shortcuts.extend(acceptance.parse_shortcuts(conflict, variables))
        entries, _, _ = acceptance.resolve_action_entries(actions, shortcuts)
        self.assertIn(("window", "Alt+7", ["back", "numberedTab7"]),
                      acceptance.duplicate_bindings(entries))
