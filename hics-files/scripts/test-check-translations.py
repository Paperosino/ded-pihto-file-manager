#!/usr/bin/env python3
"""Narrow regression fixtures for catalog integrity; not an lrelease replacement."""
import importlib.util
from pathlib import Path
import shutil
import subprocess
import tempfile
import xml.etree.ElementTree as ET
import unittest

spec = importlib.util.spec_from_file_location("check_translations", Path(__file__).with_name("check-translations.py"))
gate = importlib.util.module_from_spec(spec)
spec.loader.exec_module(gate)


def message(source="Open", translation="Open", attrs="", comment=""):
    return (f'<message {attrs}><source>{source}</source>{comment}'
            f'<translation>{translation}</translation></message>')


def forms(count, text="%n files"):
    return "".join(f"<numerusform>{text}</numerusform>" for _ in range(count))


class CatalogGateTests(unittest.TestCase):
    def test_untranslated_diagnostics_and_fragments(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            qml = root / "qml/Hics/Files"
            rust = root / "crates/hics-fm-qt/src"
            for path in (qml, rust):
                path.mkdir(parents=True)
            (qml / "Example.qml").write_text(
                'text: name + qsTr("Copy")\ntext: qsTr("Copy") + name\ntext: qsTr("Copy %1").arg(name)\n')
            (rust / "example.rs").write_text(
                '#[cfg(test)]\nmod tests {\n    format!("тест");\n}\n'
                'Err("Ошибка".into());\nself.set_error(QString::from(&error.to_string()));\n'
                'self.set_error(QString::from("Bad location"));\n')
            problems = []
            gate.check_message_construction(root, problems)
            self.assertEqual(len(problems), 5, problems)
            self.assertTrue(all("REQ-I18N-003" in problem for problem in problems))

    def test_stale_entries_and_untranslated_visible_labels(self):
        for state in ("vanished", "obsolete"):
            xml = message().replace("<translation>", f'<translation type="{state}">')
            self.assertTrue(any("ENG-167" in issue for issue in self.check(xml)), state)
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            qml = root / "qml/Hics/Files"
            qml.mkdir(parents=True)
            (qml / "Pane.qml").write_text(
                'Label { text: "Copy here" }\nToolTip.text: "Paste"\nAccessible.name: "Rename"\n'
                'Label { text: qsTr("New folder") }\nTextMetrics {\ntext: "folder"\n}\n')
            problems = []
            gate.check_message_construction(root, problems)
            self.assertEqual(len(problems), 3, problems)
            self.assertTrue(all("ENG-168" in problem for problem in problems))
            glossary = root / "bad.md"
            glossary.write_text("| File | Файл |\n| File | Документ |\n")
            with self.assertRaises(ValueError):
                gate.read_glossary(glossary)

    def test_cut_state_and_action_are_not_interchangeable(self):
        for role, correct, wrong in (("state", "Вырезано", "Вырезать"), ("verb", "Вырезать", "Вырезано")):
            comment = f"<comment>{role}</comment>"
            self.assertEqual(self.check(message("Cut", correct, comment=comment), "ru_RU"), [], role)
            self.assertTrue(self.check(message("Cut", wrong, comment=comment), "ru_RU"), role)

    def test_extracted_source_language_and_notes(self):
        with tempfile.TemporaryDirectory() as work:
            path = Path(work) / "notes.ts"
            path.write_text("<TS>" + message("Открыть") + message("File %1") +
                            message("Path %1", comment="<extracomment>%1 is a path.</extracomment>") + "</TS>")
            problems = []
            gate.check_source_notes(path, problems)
            self.assertEqual([item.split()[-1] for item in problems], ["(REQ-ENG-165)", "(REQ-I18N-005)"])


    def test_pseudo_preserves_all_qt_placeholders(self):
        spec = importlib.util.spec_from_file_location("make_pseudo", Path(__file__).with_name("make-pseudolocale.py"))
        generator = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(generator)
        samples = ["Selected: %1 of %Ln", "%L99 %L1 %n %% %10 %2 %Ln"]
        root = Path(__file__).resolve().parents[1]
        catalog = ET.parse(root / "i18n/hics-files_ru.ts")
        samples.extend(node.text or "" for node in catalog.iterfind(".//source"))
        for text in samples:
            self.assertEqual(gate.placeholders(generator.pseudo(text)), gate.placeholders(text), text)

    def check(self, messages, language="en_US", other_context=""):
        # Keep fixture files on the repository's required disk scratch location.
        with tempfile.TemporaryDirectory(dir="/var/tmp/dpfm", prefix="catalog-test-") as directory:
            path = Path(directory) / "fixture.ts"
            path.write_text(f'<TS language="{language}"><context><name>Fixture</name>{messages}</context><context><name>Other</name>{other_context}</context></TS>')
            problems = []
            gate.check_catalog(path, "", problems)
            return problems

    def test_live_qml_lookup_keys_and_counter_forms(self):
        root = Path(__file__).resolve().parents[1]
        tool = shutil.which("lupdate6") or shutil.which("lupdate", path="/usr/lib/qt6/bin")
        self.assertIsNotNone(tool, "Qt 6 lupdate is required to verify QML translations")

        def keys(path):
            return {(context.findtext("name"), msg.findtext("source"),
                     msg.findtext("comment", ""), msg.get("numerus", "no"))
                    for context in ET.parse(path).iter("context")
                    for msg in context.findall("message")}

        with tempfile.TemporaryDirectory(dir="/var/tmp/dpfm", prefix="catalog-test-") as directory:
            generated = Path(directory) / "qml.ts"
            subprocess.run([tool, root / "qml/Hics/Files", "-extensions", "qml",
                            "-locations", "none", "-no-obsolete", "-ts", generated],
                           check=True, capture_output=True, timeout=30)
            actual = keys(generated)
        self.assertTrue(actual, "empty extraction cannot validate the application")
        for language in ("en", "ru"):
            missing = actual - keys(root / f"i18n/hics-files_{language}.ts")
            self.assertFalse(missing, f"{language} missing QML lookup keys {sorted(missing)}")
        for context, source, _, numerus in actual:
            if source.startswith(("Selected:", "Processed", "Page ", "Tree steps completed:",
                                  "Sources checked:", "Items:", "Remaining name conflicts:")):
                self.assertEqual(numerus, "yes", f"{context} counter lost plural forms: {source}")

    def test_glossary(self):
        for source, wrong in (("Open folder", "Открыть каталог"), ("Copy…", "Скопировать…"),
                              ("Merge", "Слить"), ("Location", "Локация")):
            self.assertTrue(self.check(message(source, wrong), "ru_RU"))
        self.assertEqual(self.check(message("Open folder", "Открыть папку"), "ru_RU"), [])

    def test_media_and_archive_commands_have_distinct_infinitives(self):
        good = message("Eject", "Извлечь") + message("Extract here", "Распаковать сюда")
        self.assertEqual(self.check(good, "ru_RU"), [])
        for source, wrong in (("Eject device", "Распаковать устройство"),
                              ("Extract…", "Извлечь…"), ("Extract", "Распакуй")):
            self.assertTrue(self.check(message(source, wrong), "ru_RU"))

    def test_wrong_qml_owner_cannot_pass_by_matching_text(self):
        with tempfile.TemporaryDirectory(dir="/var/tmp/dpfm", prefix="qml-lookup-") as scratch:
            root = Path(scratch)
            qml = root / "qml/Hics/Files"
            qml.mkdir(parents=True)
            (qml / "View.qml").write_text('import QtQuick\nText { text: qsTr("Open") }\n')
            directory = root / "i18n"
            directory.mkdir()
            for lang, owner in [("en", "View"), ("ru", "Other")]:
                (directory / f"hics-files_{lang}.ts").write_text(
                    f"<TS><context><name>{owner}</name>{message()}</context></TS>")
            problems = []
            gate.check_qml_contexts(directory, problems)
            self.assertEqual(len(problems), 1, problems)
            self.assertIn("View", problems[0])
            self.assertIn("_ru.ts", problems[0])

    def test_compiled_catalog_freshness_uses_lookup_contents(self):
        with tempfile.TemporaryDirectory(dir="/var/tmp/dpfm", prefix="catalog-test-") as directory:
            path = Path(directory) / "fixture.ts"
            path.write_text('<TS version="2.1" language="ru_RU"><context><name>NewFolderEditor</name>'
                            + message("Undo", "Отменить") + '</context></TS>')
            tool = gate.shutil.which("lrelease6") or gate.shutil.which("lrelease", path="/usr/lib/qt6/bin")
            self.assertIsNotNone(tool, "Qt 6 lrelease is required")
            problems = []
            gate.check_compiled_catalog(path, problems)
            self.assertTrue(any("missing compiled" in p for p in problems))
            gate.subprocess.run([tool, str(path), "-qm", str(path.with_suffix(".qm"))],
                                capture_output=True, check=True)
            problems = []
            gate.check_compiled_catalog(path, problems)
            self.assertEqual([], problems)
            # Same identity with an outdated value must fail, not just missing keys.
            path.write_text(path.read_text().replace("Отменить", "Отмена"))
            problems = []
            gate.check_compiled_catalog(path, problems)
            self.assertTrue(any("stale compiled" in p for p in problems))
            path.write_text(path.read_text().replace("<name>NewFolderEditor</name>", "<name>OtherEditor</name>"))
            problems = []
            gate.check_compiled_catalog(path, problems)
            self.assertTrue(any("stale compiled" in p for p in problems))

    def test_plural_counts_and_empty_forms(self):
        for language, count in (("en_US", 2), ("ru_RU", 3)):
            with self.subTest(language=language):
                self.assertEqual([], self.check(message("%n files", forms(count), 'numerus="yes"'), language))
                self.assertTrue(any("needs" in p for p in self.check(
                    message("%n files", forms(3 if count == 2 else 2), 'numerus="yes"'), language)))
                self.assertTrue(any("empty plural form" in p for p in self.check(
                    message("%n files", forms(count - 1) + "<numerusform> </numerusform>", 'numerus="yes"'), language)))
                self.assertTrue(any("needs" in p for p in self.check(
                    message("%n files", "%n files", 'numerus="yes"'), language)))

    def test_missing_numerus_metadata(self):
        self.assertTrue(any("without numerus=yes" in p for p in self.check(message("%n files", forms(2)))))

    def test_plural_does_not_require_visible_count(self):
        self.assertEqual([], self.check(message("Files", forms(2, "Files"), 'numerus="yes"')))

    def test_duplicate_content_and_disambiguation(self):
        self.assertTrue(any("duplicate" in p for p in self.check(message() * 2)))
        self.assertEqual([], self.check(message(comment="<comment>verb</comment>")
                                       + message(comment="<comment>adjective</comment>")))
        self.assertTrue(any("duplicate" in p for p in self.check(
            message(comment="<extracomment>verb</extracomment>") + message())))
        # Numerus is metadata, not another lookup key.
        self.assertTrue(any("duplicate" in p for p in self.check(
            message() + message(translation=forms(2, "Open"), attrs='numerus="yes"'))))

    def test_context_and_global_id(self):
        self.assertEqual([], self.check(message(), other_context=message()))
        self.assertTrue(any("duplicate" in p for p in self.check(
            message(attrs='id="same"'),
            other_context=message(source="Different", attrs='id="same"'))))

    def test_id_identity(self):
        self.assertEqual([], self.check(message(attrs='id="one"') + message(attrs='id="two"')))
        self.assertTrue(any("duplicate" in p for p in self.check(
            message(attrs='id="one"') + message(source="Other", attrs='id="one"'))))
        self.assertTrue(any("duplicate" in p for p in self.check(message(attrs='id="one"') + message())))

    def test_placeholders_preserve_full_token_order_and_count(self):
        self.assertEqual(["%10", "%1", "%L1", "%Ln", "%99"], gate.placeholders("%10 %1 %L1 %Ln %99"))
        for translation in ("%1", "%10 %10", "%L10", "%2 %10"):
            with self.subTest(translation=translation):
                self.assertTrue(any("placeholder mismatch" in p for p in self.check(message("%10 %2", translation))))
        self.assertEqual([], self.check(message("%L1 %10", "%L1 %10")))
        self.assertEqual([], self.check(message("%Ln files", forms(2, "%Ln files"), 'numerus="yes"')))

    def test_unfinished_and_empty_translation(self):
        for translation in ("", " "):
            self.assertTrue(any("unfinished" in p for p in self.check(message(translation=translation))))
        self.assertTrue(any("unfinished" in p for p in self.check(
            '<message><source>Open</source><translation type="unfinished">Open</translation></message>')))

    def test_nul_byte_nodes_and_corrupt_markup_are_rejected(self):
        for value in ('<byte value="x0"/>HH', '&lt;byte value="x0"/&gt;HH'):
            with self.subTest(value=value):
                self.assertTrue(any('NUL' in p for p in self.check(message('Byte name: ' + value))))
                self.assertTrue(any('NUL' in p for p in self.check(message(translation=value))))
        self.assertEqual([], self.check(message(r'Byte name: \xHH', r'Byte name: \xHH')))


if __name__ == "__main__":
    unittest.main()
