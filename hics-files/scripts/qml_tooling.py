"""Generate tooling modules from the exact moc metadata of a Cargo build."""
import json
from pathlib import Path
import re
import subprocess
import tempfile


def exports(path):
    blocks = re.findall(r"^\s*exports:\s*(\[[^\]]*\])", path.read_text(), re.M)
    return sorted(item for block in blocks for item in json.loads(block))


def generate(out, destination, registrar, version):
    qt = out / "qt-build-utils"
    source = qt / "qml_modules/Hics/Files"
    files = destination / "Hics/Files"
    files.mkdir(parents=True, exist_ok=True)
    # Tooling must not load a second runtime plugin. The application links it.
    (files / "qmldir").write_text("module Hics.Files\ntypeinfo plugin.qmltypes\n")
    (files / "plugin.qmltypes").write_bytes((source / "plugin.qmltypes").read_bytes())
    # Match the embedded module, including its QML composites. Never install a plugin.
    motion = out / "motion/lib/qt6/qml/Hics/Motion"
    imports = destination / "Hics/Motion"
    imports.mkdir(parents=True, exist_ok=True)
    for name in ["qmldir", "MotionQuick.qmltypes", *(p.name for p in motion.glob("*.qml"))]:
        (imports / name).write_bytes((motion / name).read_bytes())
    for module, release, stems in (
        ("Blobs", (1, 0), ["blobgroup", "blobshape", "blobinvertedrect"]),
        ("Native", version, ["thumbnail_item", "menu_control", "passive_tap_observer",
                            "filename_paste_policy", "ownership_client", "batch_rename.cxxqt",
                            "index_search.cxxqt", "storage.cxxqt"]),
    ):
        folder = destination / "Hics" / module
        folder.mkdir(parents=True, exist_ok=True)
        major, minor = release
        uri = "Hics." + module
        with tempfile.TemporaryDirectory(dir=destination) as tmp:
            inputs = []
            for stem in stems:
                name = f"moc_{stem}.h.cpp.json"
                inputs.append(out / "moc" / name)
            subprocess.run([registrar, "--generate-qmltypes", folder / "plugin.qmltypes",
                            "--import-name", uri, "--major-version", str(major),
                            "--minor-version", str(minor), "-o", Path(tmp) / "unused.cpp",
                            *inputs], check=True)
        if module == "Native":
            # qmltyperegistrar emits the major's default minor for manually
            # registered classes. Match the actual qmlRegisterType calls.
            types = folder / "plugin.qmltypes"
            types.write_text(re.sub(r'("Hics\.Native/\w+ )' + str(major) + r'\.0"',
                                    lambda m: m[1] + f'{major}.{minor}"', types.read_text()))
        (folder / "qmldir").write_text(f"module {uri}\ntypeinfo plugin.qmltypes\n")
