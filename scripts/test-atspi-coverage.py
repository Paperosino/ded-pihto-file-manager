"""Offline completeness controls for the two real AT-SPI entry points."""
import ast
from pathlib import Path
import re
import unittest

from atspi_coverage import Coverage, KEYBOARD, MOUSE, STARTUP

HERE = Path(__file__).resolve().parent


class Journeys(unittest.TestCase):
    def test_contract(self):
        spec = (HERE.parent/"docs/spec/22-testing-qa.md").read_text()
        section = spec.split("### 9.1.", 1)[1].split("### 9.3.", 1)[0]
        self.assertCountEqual(re.findall(r"^\| ([KM]-\d+) \|", section, re.M), KEYBOARD | MOUSE)

    def test_entry_points(self):
        for keys, filename in ((False, "test-virtual-rows.py"), (True, "virtual_keys.py")):
            tree = ast.parse((HERE/filename).read_text())
            record = Coverage()
            for node in ast.walk(tree):
                if isinstance(node, ast.Call) and ast.unparse(node.func) == "coverage.mark":
                    self.assertEqual(ast.unparse(node.args[0]), "rtl")
                    for direction in (0, 1):
                        record.mark(direction, *map(ast.literal_eval, node.args[1:]))
            record.verify(keys)

    def test_each_direction_required(self):
        for keys, cases in ((True, KEYBOARD - STARTUP), (False, MOUSE | STARTUP)):
            record = Coverage()
            for direction in (0, 1):
                record.mark(direction, *cases)
            record.verify(keys)
            for pair in tuple(record.done):
                record.done.remove(pair)
                with self.subTest(pair=pair), self.assertRaises(RuntimeError):
                    record.verify(keys)
                record.mark(*pair)
                with self.assertRaises(ValueError):
                    record.mark(*pair)
            with self.assertRaises(RuntimeError):
                record.verify(not keys)

    def test_invalid_markers(self):
        for direction, case in ((False, "M-01"), (2, "K-07"), (0, "K-16"), (1, "M-1")):
            with self.assertRaises(ValueError):
                Coverage().mark(direction, case)


if __name__ == "__main__":
    unittest.main()
