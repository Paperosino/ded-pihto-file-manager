import os
from pathlib import Path
import tempfile
import unittest

from PIL import Image, ImageDraw

from audit import compare, contrast, inspect, outside
from fields import scan
from screenshot import regions


class VisualTest(unittest.TestCase):
    def setUp(self):
        self.image = Image.new("RGB", (800, 600), "#211c20")
        self.field = dict(input=True, label=False, button=False, popup=False, opacity=1,
                          visible=[10, 10, 100, 30], box=[10, 10, 100, 30],
                          surface=[0, 0, 200, 200], clip=[0, 0, 800, 600], enabled=True,
                          part="Test.qml", ink="#ffefefef", text=False, px=16, bold=False)

    def test_mixed_resize_and_settled_popup_overflow_are_both_rejected(self):
        root = self.field | dict(type="QQuickRootItem", input=False, box=[0, 0, 1100, 600])
        findings = inspect(self.image, [root])["findings"]
        self.assertIn("scene and window sizes disagree", [f["reason"] for f in findings])
        popup = self.field | dict(popup=True, input=False, box=[130, 50, 840, 440])
        findings = inspect(self.image, [root | dict(box=root["clip"]), popup])["findings"]
        self.assertIn("popup outside window", [f["reason"] for f in findings])

    def test_screenshot(self):
        self.assertEqual(regions(self.image)["review"], [])
        ImageDraw.Draw(self.image).rectangle((192, 304, 308, 330), fill="white")
        self.assertEqual(regions(self.image)["review"], [[192, 304, 308, 330]])

    def test_polarity(self):
        ImageDraw.Draw(self.image).rectangle((10, 10, 110, 40), fill="white")
        self.assertEqual(inspect(self.image, [self.field])["findings"][0]["level"], "fail")
        self.assertFalse(inspect(self.image, [self.field | dict(input=False)])["findings"])

    def test_contrast(self):
        self.assertEqual(contrast([0]*3, [255]*3), 21)
        ImageDraw.Draw(self.image).rectangle((12, 12, 20, 20), fill="#555555")
        row = self.field | dict(text=True, ink="#ff555555", content=[20, 20])
        result = inspect(self.image, [row])
        self.assertLess(result["samples"][0]["ratio"], 4.5)
        self.assertIn("contrast", result["findings"][0]["reason"])

    def test_menu_does_not_supply_underlying_field_background(self):
        ImageDraw.Draw(self.image).rectangle((42,10,110,40),fill="white")
        popup = self.field | dict(popup=True, input=False, visible=[42,10,70,30])
        self.assertTrue(inspect(self.image,[self.field])["findings"])
        self.assertFalse(inspect(self.image,[self.field,popup])["findings"])

    def test_geometry(self):
        self.assertTrue(outside([610,424,145,40], [16,16,608,448]))
        self.assertFalse(outside([16,16,608,448], [16,16,608,448]))
        clipped = self.field | dict(visible=[0,0,0,0], box=[0,700,60,30])
        self.assertFalse(inspect(self.image, [clipped])["findings"])

    def test_local_regression(self):
        with tempfile.TemporaryDirectory(dir=os.environ.get("TMPDIR", "/var/tmp")) as tmp:
            out = Path(tmp)/"diff.png"
            changed = self.image.copy()
            self.assertFalse(compare(changed, self.image, out)["error"])
            ImageDraw.Draw(changed).rectangle((0,0,12,12), fill="#231c20")
            self.assertFalse(compare(changed, self.image, out)["error"])
            ImageDraw.Draw(changed).rectangle((0,0,12,12), fill="#ff0000")
            self.assertTrue(compare(changed, self.image, out)["error"])
            self.assertTrue(compare(changed, self.image.resize((20,20)), out)["error"])

    def test_qml(self):
        field = 'TextField { placeholderText: "color: red"; background: Rectangle { color: "red" } }'
        self.assertEqual(list(scan(field))[0][2], ["color", "placeholderTextColor"])
        self.assertFalse(list(scan("// "+field)))
        self.assertFalse(list(scan("TextInput {\n opacity: 0\n}")))


if __name__ == "__main__":
    unittest.main()
