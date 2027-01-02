"""Synthetic negative controls for the M-10 pixel oracle."""
import sys
import unittest
from pathlib import Path

from PIL import Image

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "scripts"))
from grid_pixels import thumbnail_ink


class GridPixels(unittest.TestCase):
    def test_rounding_at_boundary(self):
        for ink in [(255, 255, 0), (254, 254, 0), (254, 255, 1)]:
            with self.subTest(ink=ink):
                crop = Image.new("RGB", (16, 16), ink)
                self.assertEqual(thumbnail_ink(crop, (255, 255, 0)), 256)
                crop.putpixel((0, 0), (0, 0, 0))
                self.assertEqual(thumbnail_ink(crop, (255, 255, 0)), 255)

    def test_wrong_cache_page_original_and_color_drift(self):
        for ink in [(0, 255, 0), (0, 255, 255), (255, 0, 0), (253, 255, 0), (255, 255, 2)]:
            with self.subTest(ink=ink):
                crop = Image.new("RGB", (32, 32), ink)
                self.assertEqual(thumbnail_ink(crop, (255, 255, 0)), 0)
