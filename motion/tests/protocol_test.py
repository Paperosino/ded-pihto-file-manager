"""Negative controls on disposable copies of a successful protocol."""
import json
from pathlib import Path
import shutil
import sys
import tempfile

from protocol import digest, identity, verify

build, bundle, stand, pin = sys.argv[1:]
expected = identity(Path(build).resolve(), stand)
verify(Path(bundle), expected, pin)
with tempfile.TemporaryDirectory() as temp:
    root = Path(temp) / "bundle"
    shutil.copytree(bundle, root)

    def rejected(name, profile=expected, trusted=pin):
        try:
            verify(root, profile, trusted)
        except ValueError:
            print("detected", name)
            return
        raise AssertionError(name)

    rejected("stand", dict(expected, stand=stand + "-other"))
    rejected("profile", dict(expected, profile=dict(expected["profile"], backend="opengl")))
    rejected("binary", dict(expected, build={}))
    rejected("changed qt.conf", dict(expected, build={**expected["build"], "bin/qt.conf": "changed"}))
    rejected("test-version", dict(expected, versions={}))
    manifest = root / "manifest.json"
    original = manifest.read_bytes()
    for path in ("capture/frames/4.png", "results.xml", "capture/report.json"):
        file = root / path
        raw = file.read_bytes()
        file.unlink()
        rejected("missing " + path)
        file.write_bytes(raw + b" ")
        rejected("corrupt " + path)
        altered = json.loads(original)
        altered["artifacts"][path] = digest(file)
        manifest.write_text(json.dumps(altered))
        rejected("replaced manifest " + path)
        manifest.write_bytes(original)
        file.write_bytes(raw)
    xml = root / "results.xml"
    xml.write_bytes(xml.read_bytes().replace(b'status="run"', b'status="skipped"', 1))
    altered = json.loads(original)
    altered["artifacts"]["results.xml"] = digest(xml)
    manifest.write_text(json.dumps(altered))
    rejected("skipped even with updated pin", trusted=digest(manifest))
