#!/usr/bin/env python3
"""Round-trip batch-copy messages through the actual Qt dispatcher and compiled catalogs."""
from fixture_checks import fixture_check
from pathlib import Path
import re
import subprocess
import tempfile
import xml.etree.ElementTree as ET

qt = Path("crates/hics-fm-qt")
rust = (qt / "src/copy_batch.rs").read_text()
fixture_check(not re.search("[А-Яа-яЁё]", rust), invariant="batch copy contains a literal Russian message")
keys = set(re.findall(r'"(copy_[a-z_]+)"', rust))
controller = (qt / "src/copy_controller.rs").read_text()
keys.update(re.findall(r'message\(\s*"(copy_[a-z_]+)"', controller))
bridge = (qt / "cpp/messages.cpp").read_text()
messages = dict(re.findall(r'QLatin1String\("(copy_[a-z_]+)"\)\)\s*return tr\("([^"]+)"\)', bridge))
contexts = {}
for key, context, source in re.findall(
        r'QLatin1String\("(copy_[a-z_]+)"\)\)\s*return QCoreApplication::translate\("([^"]+)", "([^"]+)"\)',
        bridge):
    contexts[key] = context
    messages[key] = source
assert keys == messages.keys() and len(keys) >= 32, keys.symmetric_difference(messages)
# Exercise all report, selection and refresh diagnostics through the same ABI.
sources = ("copy_job", "copy_controller", "copy_sources", "paste_job", "report_store", "report_pages",
           "refresh", "watch_model", "model", "model/mutations", "trash_model",
           "operations", "recovery", "activation", "batch_rename", "model/navigation", "model/ordering",
           "model/type_ahead", "model/namespace_edits")
for module in sources:
    text = (qt / "src" / (module + ".rs")).read_text()
    for key in re.findall(r'crate::model::message\(\s*"([a-z_]+)"', text):
        if not (key.startswith(("action_", "report_", "source_", "watch_", "refresh_", "job_")) or key in {
            "paste_folder", "paste_identity", "paste_size", "paste_list", "paste_runtime",
            "paste_path", "selection_duplicate", "folder_trash_only", "trash_home_missing",
            "recovery_invalid", "journal_incomplete", "operation_cancelled", "activation_limit", "batch_parent_missing",
            "batch_parent_identity", "batch_name_missing", "batch_selection_changed",
            "batch_settings_limit", "batch_no_undo", "batch_no_receipt"}):
            continue
        match = re.search(r'QLatin1String\("' + key + r'"\)\)\s*(?:\{\s*)?return tr\("([^"]+)"\)', bridge)
        if not match:
            match = re.search(r'\{"' + key + r'", QT_TRANSLATE_NOOP\("hics", "([^"]+)"\)', bridge)
        assert match, (module, key, "missing translation dispatcher")
        messages[key] = match[1]
assert len(messages) >= 140, len(messages)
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
    for (int i = 3; i < argc; ++i) {
        const auto key = QString::fromUtf8(argv[i]);
        auto argument = QString::fromUtf8(argv[2]);
        if (key == "job_partial") argument.prepend(QStringLiteral("17") + QChar(31));
        puts(hics::hics_message(key, argument).toUtf8().toHex().constData());
    }
}
""")
    flags = subprocess.check_output(["pkg-config", "--cflags", "--libs", "Qt6Core"], text=True).split()
    subprocess.run(["c++", "-std=c++20", "-fPIC", "-I", qt / "cpp", src, qt / "cpp/messages.cpp",
                    "-o", binary, *flags], check=True)
    for lang in ("ru", "en", "qps-ploc"):
        ts = Path(f"i18n/hics-files_{lang}.ts")
        catalog = {(ctx.findtext("name"), m.findtext("source")): m.findtext("translation")
                   for ctx in ET.parse(ts).findall("./context") for m in ctx.findall("message")}
        rows = subprocess.check_output([binary, ts.with_suffix(".qm"), sample, *messages], text=True)
        for key, row in zip(messages, rows.splitlines(), strict=True):
            actual = bytes.fromhex(row).decode()
            expected = catalog[contexts.get(key, "hics"), messages[key]].replace("%2", "17").replace("%1", sample)
            assert actual == expected and actual, (lang, key, actual, expected)
            if key.startswith("copy_renamed") or key == "copy_backup":
                assert "\u2068" + sample + "\u2069" in actual, (lang, key, actual)
        print("PASS", lang, len(messages), "localized messages")
