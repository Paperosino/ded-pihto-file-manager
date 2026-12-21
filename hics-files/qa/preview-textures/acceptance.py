"""Check the production provider implementation and delegate source policy."""
import os
from pathlib import Path
import re
import subprocess
import tempfile

root = Path(__file__).resolve().parents[2]
qml = root / "qml/Hics/Files"
for name in ("FileDelegate", "ColumnsView", "GalleryView", "QuickView", "CopyDialog", "ViewportImage"):
    source = (qml / (name + ".qml")).read_text()
    images = re.split(r"(?m)^\s*Image\s*\{", source)[1:]
    if not images:
        raise SystemExit(f"missing image consumer in {name}")
    for block in images:
        body = block.split("}", 1)[0]
        if "asynchronous: true" not in body or "cache: false" not in body:
            raise SystemExit(f"invalid image lifecycle in {name}")
    if re.search(r'(?:source|thumbnailSource)\s*[:=]\s*["\'](?:file|data):', source):
        raise SystemExit(f"direct image source in {name}")
print("PASS delegate image routes", flush=True)
with tempfile.TemporaryDirectory() as tmp:
    binary = Path(tmp) / "probe"
    flags = subprocess.check_output(["pkg-config", "--cflags", "--libs", "Qt6Quick"], text=True)
    subprocess.run(["c++", "-O2", "-fPIC", "-std=c++17", "-pthread", "-I",
                    root / "crates/hics-fm-qt/cpp", Path(__file__).with_name("probe.cpp"),
                    root / "crates/hics-fm-qt/cpp/preview_texture.cpp", "-o", binary, *flags.split()], check=True)
    subprocess.run([binary], check=True, timeout=30, cwd=tmp,
                   env=dict(os.environ, HOME=tmp, XDG_RUNTIME_DIR=tmp, QT_QPA_PLATFORM="offscreen"))
