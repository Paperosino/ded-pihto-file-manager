"""Synthetic parser tests only. No desktop or application is launched."""
import io
import json
from pathlib import Path
import sys
import tarfile
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "qa/keyboard"))
import command_effects as effects


LAYOUT = """<pdf2xml><page width="2380" height="3368">
<fontspec id="0" size="27"/>
<text left="10" top="5" width="100" height="42" font="0">Home</text>
<text left="1210" top="5" width="100" height="42" font="0">Back</text>
</page></pdf2xml>"""


class Effects(unittest.TestCase):
    def test_print_bounds(self):
        for bad in (LAYOUT.replace('size="27"', 'size="26"'),
                    LAYOUT.replace('left="10"', 'left="1150"'),
                    LAYOUT.replace('top="5"', 'top="3350"'),
                    LAYOUT.replace('left="1210"', 'left="120"')):
            with self.assertRaisesRegex(ValueError, "sheet"):
                effects.sheet_layout(bad)

    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.base = Path(temp.name)
        for directory in ("config/hics-fm", "home", "data/Trash/files", "data/Trash/info"):
            (self.base / directory).mkdir(parents=True)
        self.log = self.base / "preview.log"
        self.log.write_text("\n".join(effects.EVENTS))
        self.config = self.base / "config/hics-fm/config.toml"
        self.config.write_text('''[a11y]
theme_mode = 1
density = 1
[kbd]
scheme = "dolphin"
[kbd.bindings]
fullscreen = ["Ctrl+Shift+Y"]
''')
        self.export = self.config.with_name("shortcuts.json")
        self.export.write_text(json.dumps(dict(version=1, scheme="dolphin", bindings=effects.BINDINGS)))
        (self.base / "home/source.txt").write_bytes(effects.SOURCE)
        self.archive("source.txt")

    def archive(self, *names, content=effects.SOURCE):
        with tarfile.open(self.base / "home/source.txt.tar", "w") as archive:
            for name in names:
                member = tarfile.TarInfo(name)
                member.size = len(content)
                archive.addfile(member, io.BytesIO(content))

    def verify(self, info="Pages: 1\nPage size: 595 x 842 pts (A4)",
               text="Ctrl+Shift+Y Ctrl+Alt+E Ctrl+F1 Alt+Down"):
        with patch.object(effects.subprocess, "check_output", side_effect=[info, text, LAYOUT]):
            effects.verify(self.base)

    def test_artifacts(self):
        self.verify()
        for directory in ("files", "info"):
            leftover = self.base / "data/Trash" / directory / "discard"
            leftover.touch()
            with self.assertRaisesRegex(ValueError, "trash"):
                self.verify()
            leftover.unlink()
        (self.base / "home/source.txt").write_bytes(b"changed")
        with self.assertRaisesRegex(ValueError, "source"):
            self.verify()

    def test_archive(self):
        for names in [("../source.txt",), ("source.txt", "extra"), ()]:
            self.archive(*names)
            with self.assertRaises(ValueError):
                self.verify()
        self.archive("source.txt", content=effects.SOURCE.upper())
        with self.assertRaisesRegex(ValueError, "TAR"):
            self.verify()

    def test_events(self):
        events = effects.EVENTS
        for malformed in (events[:-1], events[::-1], events + events):
            self.log.write_text("\n".join(malformed))
            with self.assertRaisesRegex(ValueError, "keyboard effects"):
                self.verify()

    def test_profile(self):
        original = self.config.read_text()
        for bad in (original.replace("density = 1", "density = 0"),
                    original.replace("density = 1", "density = true"),
                    original.replace("density = 1", "compact_rows = true"),
                    original.replace("density = 1", "density = 1\ncompact_rows = true"), original.replace("= 1", "= true"),
                    original.replace("dolphin", "default"), original + "[kbd.disabled]\nrefresh=true"):
            self.config.write_text(bad)
            with self.assertRaises(ValueError):
                self.verify()
        self.config.write_text(original)
        valid = self.export.read_text()
        for bad in (valid.replace("1", "true"), valid.replace("Shift", "Alt"),
                    '{"version": 1,' + valid[1:]):
            self.export.write_text(bad)
            with self.assertRaises(ValueError):
                self.verify()

    def test_sheet(self):
        for info in ("Pages: 2\nPage size: 595 x 842 pts (A4)", "Pages: 1\nTitle: (A4)"):
            with self.assertRaisesRegex(ValueError, "sheet"):
                self.verify(info=info)
        with self.assertRaisesRegex(ValueError, "sheet"):
            self.verify(text="Ctrl+Shift+Y Ctrl+Alt+E Ctrl+F11 Alt+Down")


if __name__ == "__main__":
    unittest.main()
