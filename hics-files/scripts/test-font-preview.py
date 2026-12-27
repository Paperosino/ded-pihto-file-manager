"""Check rendered glyph coverage and fail-closed decoding on the installed preview helper."""
import io
from pathlib import Path
import subprocess
import sys
import tempfile

from PIL import Image, ImageChops

helper = Path(sys.argv[1]).resolve().with_name("hics-fm-preview")
font = Path(__file__).resolve().parents[1] / "data/fonts/GoogleSansFlex.ttf"
command = ["bwrap", "--unshare-all", "--die-with-parent", "--new-session",
           "--ro-bind", "/usr", "/usr", "--ro-bind-try", "/lib", "/lib",
           "--ro-bind-try", "/lib64", "/lib64", "--proc", "/proc", "--dev", "/dev",
           "--ro-bind", helper, "/decoder", "--clearenv", "--setenv", "HICS_FM_PREVIEW_BWRAP",
           "1", "--", "/decoder"]


def render(stream, small=True, invalid=False):
    result = subprocess.run(command + (["--thumbnail-source"] if small else []),
                            stdin=stream, stdout=subprocess.PIPE, timeout=5)
    isolation, reply = result.stdout.split(b"\n", 1)
    if isolation != b"S:bwrap+seccomp+landlock":
        raise RuntimeError(isolation)
    if invalid:
        if not reply.startswith(b"E:") or b"\x89PNG" in reply:
            raise RuntimeError("invalid font produced pixels")
        return
    result.check_returncode()
    dims, tag, body = (reply if small else b"\n" + reply).split(b"\n", 2)
    width = 256 if small else 1600
    if tag != b"P" or (small and dims != b"D:256:128"):
        raise RuntimeError((dims, tag))
    image = Image.open(io.BytesIO(body)).convert("RGB")
    if image.size != (width, width // 2):
        raise RuntimeError(image.size)
    ink = ImageChops.invert(image).getbbox()
    if not ink or not 0.6 * width < ink[2] - ink[0] < 0.96 * width:
        raise RuntimeError(("missing or clipped glyphs", ink))
    return image


for small in (True, False):
    with font.open("rb") as stream:
        render(stream, small)
print("PASS variable font thumbnail and preview")
with tempfile.TemporaryFile() as stream:
    for signature in (b"\x00\x01\x00\x00", b"OTTO", b"ttcf"):
        stream.seek(0)
        stream.write(signature + bytes(60))
        stream.seek(0)
        render(stream, invalid=True)
    stream.truncate(33 << 20)
    stream.seek(0)
    render(stream, invalid=True)
print("PASS truncated and oversized font refusal")
