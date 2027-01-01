"""Prove the worker crops original oriented pixels without downsampling."""
import io
import subprocess
import sys
import tempfile

from PIL import Image, ImageChops


def main():
    pattern = Image.effect_noise((2420, 1380), 90).convert("RGB")
    with tempfile.TemporaryFile() as source:
        pattern.save(source, "PNG")
        source.flush()
        for x, y in ((0, 0), (5000, 5000), (10000, 10000), (10000, 0)):
            source.seek(0)
            output = subprocess.check_output(
                [sys.argv[1], "--photo-region", "5000000", "460", "300", str(x), str(y)],
                stdin=source, timeout=5)
            level, kind, pixels = output.split(b"\n", 2)
            if not level.endswith(b"seccomp+landlock") or kind != b"P":
                raise RuntimeError("region not decoded")
            actual = Image.open(io.BytesIO(pixels)).convert("RGB")
            left, top = 1960*x//10000, 1080*y//10000
            expected = pattern.crop((left, top, left+460, top+300))
            if actual.size != expected.size or ImageChops.difference(actual, expected).getbbox():
                raise RuntimeError("native pixels differ")
        source.seek(0)
        denied = subprocess.run(
            [sys.argv[1], "--photo-region", "10000", "460", "300", "0", "0"],
            stdin=source, timeout=5, stdout=subprocess.PIPE)
        if denied.returncode != 1 or not denied.stdout.endswith(b"E:image_too_large\n"):
            raise RuntimeError("pixel budget bypassed")
    print("PASS four native RGB regions and original pixel limit")


if __name__ == "__main__":
    main()
