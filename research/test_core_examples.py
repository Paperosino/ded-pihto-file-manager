"""Static sanity checks only. Execution of rustdoc examples is separate."""
import unittest
from core_examples import inventory, reexports


class Examples(unittest.TestCase):
    def test_owner_attributes_and_comments(self):
        src = """impl<T: Clone + Eq> Container<T> {
    /// ```
    /// value.clear();
    /// ```
    #[must_use]
    // PERF: probe.
    pub fn clear(&self) {}
    pub fn other(&self) {}
}"""
        self.assertEqual(list(inventory(src)), [("Container::clear", True), ("Container::other", False)])

    def test_aliases_are_module_scoped(self):
        aliases = reexports("pub use names::{ Parse as Reader, X };")
        src = "/// ```\n/// use api::Reader;\n/// ```\npub struct Parse;"
        self.assertEqual(list(inventory(src, "names", aliases)), [("Parse", True)])
        self.assertEqual(list(inventory(src, "other", aliases)), [("Parse", False)])

    def test_no_pass_for_unrelated_ignored_or_comment(self):
        for tag, text in [("ignore", "run();"), ("no_run", "run();"), ("", "rerun();"), ("", "// run();")]:
            source = f"/// ```{tag}\n/// {text}\n/// ```\npub fn run() {{}}"
            self.assertEqual(list(inventory(source)), [("run", False)])

    def test_error_example(self):
        src = "/// ```compile_fail,E0061\n/// skipped();\n/// ```\npub fn skipped(x: i32) {}"
        self.assertEqual(list(inventory(src)), [("skipped", True)])


if __name__ == "__main__":
    unittest.main()
