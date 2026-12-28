"""Positive and adversarial checks for the REQ-ENG-016 item reorder helper."""
import importlib.util
from collections import Counter
from pathlib import Path
import sys
import unittest

ROOT = Path(__file__).resolve().parents[1]
SPEC = importlib.util.spec_from_file_location(
    "rust_order_reorder", ROOT / "scripts/rust-order-reorder.py")
if SPEC is None or SPEC.loader is None:
    raise ImportError(f"cannot load reorder helper from {ROOT / 'scripts'}")
reorder = importlib.util.module_from_spec(SPEC)
sys.modules[SPEC.name] = reorder
SPEC.loader.exec_module(reorder)


class Order(unittest.TestCase):
    def lines(self, text):
        return [line for line in text.splitlines() if line.strip()]

    def test_moves_whole_groups_stably(self):
        source = (
            "//! module\nuse std::fmt;\nfn free() {}\nconst LIMIT: u8 = 1;\n"
            "struct Holder;\nimpl Holder { fn method(&self) {} }\n"
            "#[cfg(test)]\nmod tests {}\n")
        result, items, residual = reorder.reorder(source)
        self.assertEqual(residual, 0)
        self.assertEqual(reorder.inversions(result), 0)
        self.assertLess(result.index("const LIMIT"), result.index("struct Holder"))
        self.assertLess(result.index("struct Holder"), result.index("impl Holder"))
        self.assertLess(result.index("impl Holder"), result.index("fn free"))
        self.assertLess(result.index("fn free"), result.index("#[cfg(test)]"))
        self.assertIn("//! module", result)

    def test_attributes_docs_and_comments_travel_with_the_item(self):
        source = (
            "fn free() {}\nconst FIRST: u8 = 1; // remains with FIRST\n"
            "/// Documentation for the type.\n#[derive(Debug)]\nstruct Later;\n")
        result, _, residual = reorder.reorder(source)
        self.assertEqual(residual, 0)
        line = next(line for line in result.splitlines() if "const FIRST" in line)
        self.assertTrue(line.endswith("// remains with FIRST"), line)
        block = result[result.index("/// Documentation"):result.index("struct Later") + len("struct Later")]
        self.assertIn("#[derive(Debug)]", block)
        self.assertLess(result.index("const FIRST"), result.index("struct Later"))

    def test_macro_barrier_is_not_crossed(self):
        source = (
            "fn before() {}\nmacro_rules! define { () => {} }\n"
            "struct After;\nfn after() {}\n")
        result, _, residual = reorder.reorder(source)
        self.assertEqual(residual, 1)
        self.assertLess(result.index("macro_rules! define"), result.index("struct After"))
        self.assertLess(result.index("fn before"), result.index("macro_rules! define"))
        self.assertEqual(reorder.inversions(result), 1)

    def test_macro_definition_order_is_preserved(self):
        source = (
            "macro_rules! first { () => {} }\nmacro_rules! second { () => {} }\n"
            "fn free() {}\nstruct Later;\n")
        result, _, residual = reorder.reorder(source)
        self.assertEqual(residual, 0)
        self.assertLess(result.index("macro_rules! first"), result.index("macro_rules! second"))
        self.assertLess(result.index("struct Later"), result.index("fn free"))

    def test_only_whole_items_are_permuted(self):
        source = (
            "use std::fmt;\nfn free() {}\nconst LIMIT: u8 = 1;\n"
            "/// docs\nstruct Holder;\nimpl Holder { fn method(&self) {} }\n")
        before, _, _ = reorder.parse_items(source)
        result, _, _ = reorder.reorder(source)
        after, _, _ = reorder.parse_items(result)
        self.assertEqual(Counter(item.chunk for item in before),
                         Counter(item.chunk for item in after))
        self.assertEqual(Counter(self.lines(source)), Counter(self.lines(result)))

    def test_reordering_is_idempotent(self):
        source = (
            "use std::fmt;\nfn free() {}\nconst LIMIT: u8 = 1;\n"
            "struct Holder;\nimpl Holder {}\n")
        once, _, _ = reorder.reorder(source)
        twice, _, _ = reorder.reorder(once)
        self.assertEqual(once, twice)

    def test_same_line_doc_comment_is_not_stolen(self):
        source = "const A: u8 = 1; /// doc for B\nstruct B;\n"
        result, _, _ = reorder.reorder(source)
        self.assertIn("/// doc for B", result)
        self.assertEqual(source, result)

    def test_missing_closing_brace_is_rejected(self):
        with self.assertRaises(ValueError):
            reorder.reorder("fn broken() {\n")


if __name__ == "__main__":
    unittest.main(verbosity=0)
