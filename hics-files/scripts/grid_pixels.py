"""Pixel oracle for externally cached grid thumbnails (M-10)."""


def thumbnail_ink(crop, color):
    # Qt software scaling can round solid 255 channels down to 254.
    return sum(count for count, rgb in crop.getcolors(crop.width * crop.height)
               if all(abs(a - b) <= 1 for a, b in zip(rgb, color, strict=True)))
