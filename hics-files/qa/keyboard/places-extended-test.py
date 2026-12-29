"""Mutation tests for the Places artifacts only. Never starts the product."""
from pathlib import Path
import re
import runpy
import tempfile
import unittest

SOURCE = Path(__file__).with_name("places-extended.py")
probe = runpy.run_path(str(SOURCE))
GOOD = '''version = 1
[[bookmark]]
id = "alpha"
uri = "file:///work/home/middle"
label = "Amber"
order = 10
[[bookmark]]
id = "beta"
uri = "file:///work/home/other"
label = "Violet"
order = 20
'''


class Results(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        probe["prepare"](self.root)
        self.saved = self.root / "config/hics-fm/bookmarks.toml"
        self.saved.parent.mkdir()
        self.saved.write_text(GOOD)
        self.log = self.root / "places-extended.log"
        self.log.write_text("\n".join(probe["EVENTS"]) + "\n")

    def verify(self):
        probe["verify"](self.root)

    def test_contract(self):
        self.verify()
        cpp = SOURCE.with_suffix(".cpp").read_text()
        self.assertEqual(re.findall(r'fprintf\(stderr, "(PASS [^"]+)\\n"', cpp), probe["EVENTS"])
        with self.assertRaises(FileExistsError):
            probe["prepare"](self.root)

    def test_events(self):
        log = self.log.read_text()
        for bad in (log + log, log.split("\n", 1)[1], "\n".join(reversed(log.splitlines())),
                    log + "Ambiguous shortcut", log + "hics-fm-qml: warning"):
            self.log.write_text(bad)
            with self.assertRaises(ValueError):
                self.verify()

    def test_import(self):
        for before, after in (("beta", "alpha"), ("other", "middle"), ("Amber", "Duplicate"),
                              ("20", "10"), ("20", "5"), ("version = 1", "version = true")):
            self.saved.write_text(GOOD.replace(before, after))
            with self.assertRaises(ValueError):
                self.verify()

    def test_inputs(self):
        for name, data in probe["INPUTS"].items():
            path = self.root / name
            path.write_bytes(b"changed")
            with self.assertRaisesRegex(ValueError, "modified input"):
                self.verify()
            path.write_bytes(data)


if __name__ == "__main__":
    unittest.main()
