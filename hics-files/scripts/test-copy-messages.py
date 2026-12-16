#!/usr/bin/env python3
"""Round-trip batch-copy messages through the actual Qt dispatcher and compiled catalogs."""
from pathlib import Path
import re
import subprocess
import tempfile
import xml.etree.ElementTree as ET

qt = Path("crates/hics-fm-qt")
rust = (qt / "src/copy_batch.rs").read_text()
assert not re.search("[А-Яа-яЁё]", rust), "batch copy contains a literal Russian message"
keys = set(re.findall(r'"(copy_[a-z_]+)"', rust))
messages = dict(re.findall(r'QLatin1String\("(copy_[a-z_]+)"\)\) return tr\("([^"]+)"\)',
                           (qt / "cpp/messages.cpp").read_text()))
assert keys == messages.keys() and len(keys) >= 32, keys.symmetric_difference(messages)
sample = "ملف%1\x1f%2.txt"
with tempfile.TemporaryDirectory() as work:
    src = Path(work) / "dispatch.cpp"
    binary = src.with_suffix("")
    src.write_text("""
#include "messages.h"
#include <QCoreApplication>
#include <QTranslator>
#include <cstdio>
int main(int argc, char **argv) {
    QCoreApplication app(argc, argv);
    QTranslator translator;
    if (!translator.load(QString::fromUtf8(argv[1])) || !app.installTranslator(&translator)) return 2;
    for (int i = 3; i < argc; ++i)
        puts(hics::hics_message(QString::fromUtf8(argv[i]), QString::fromUtf8(argv[2])).toUtf8().toHex().constData());
}
""")
    flags = subprocess.check_output(["pkg-config", "--cflags", "--libs", "Qt6Core"], text=True).split()
    subprocess.run(["c++", "-std=c++20", "-fPIC", "-I", qt / "cpp", src, qt / "cpp/messages.cpp",
                    "-o", binary, *flags], check=True)
    for lang in ("ru", "en", "qps-ploc"):
        ts = Path(f"i18n/hics-files_{lang}.ts")
        catalog = {m.findtext("source"): m.findtext("translation") for m in
                   ET.parse(ts).findall("./context[name='hics']/message")}
        rows = subprocess.check_output([binary, ts.with_suffix(".qm"), sample, *messages], text=True)
        for key, row in zip(messages, rows.splitlines(), strict=True):
            actual = bytes.fromhex(row).decode()
            expected = catalog[messages[key]].replace("%1", sample)
            assert actual == expected and actual, (lang, key, actual, expected)
            if key.startswith("copy_renamed"):
                assert "\u2068" + sample + "\u2069" in actual, (lang, key, actual)
        print("PASS", lang, len(messages), "copy messages")
