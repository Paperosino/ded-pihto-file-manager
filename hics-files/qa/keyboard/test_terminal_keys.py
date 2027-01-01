"""REQ-KBD-001 #71/#72. Run the shipped JS handlers with Qt's portable chord parser."""
import json
import re
import unittest

from PySide6.QtCore import QCoreApplication, QObject, Slot
from PySide6.QtGui import QKeySequence
from PySide6.QtQml import QJSEngine

from test_handlers import QML, handler


class Portable(QObject):
    @Slot("QStringList", "QStringList", result="QStringList")
    def portableKeys(self, keys, fallback):
        result = []
        for text in keys:
            seq = QKeySequence.fromString(text, QKeySequence.PortableText)
            key = seq.toString(QKeySequence.PortableText)
            if seq.count() != 1 or not key:
                return fallback
            if key not in result:
                result.append(key)
        return result


class TerminalKeys(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.app = QCoreApplication.instance() or QCoreApplication([])
        cls.format = Portable(cls.app)
        manager = (QML / "HicsFileManager.qml").read_text()
        configured = re.search(r"readonly property var configuredKeys: (.*?)(?=\n    readonly property)", manager, re.S).group(1)
        functions = [handler("KeyEditor", "function " + name + "(")
                     for name in ("identity", "normalized", "reserved", "schemeKeys", "issue", "apply")]
        cls.program = "\n".join([
            (QML / "TerminalKeys.js").read_text(),
            *functions, handler("HicsFileManager", "function keysFor("),
            "const TerminalKeys = {migrate}, keyEditor = {identity,schemeKeys};",
            "const configuredKeys = " + configured + ";",
            """
            const schemes = ["default"];
            const entries = [{binding:"terminalPanel", defaults:["Ctrl+Alt+T"], title:"panel"},
                             {binding:"view.terminal", defaults:["Shift+F4", "Alt+T"], title:"external"}];
            let message = "", saved = null;
            function resetState() {}
            function request(op, body) { saved = JSON.parse(body).bindings; }
            const p = {version:1, scheme:"default", bindings:JSON.parse(hicsPreferences.bindingsJson)};
            const keys = entries.map(a => Array.from(keysFor(a.binding, a.defaults)));
            if (editing) apply(p); else message = issue(p);
            JSON.stringify([keys, message, editing ? saved : p.bindings]);
            """])

    def run_profile(self, bindings, edit=False):
        engine = QJSEngine()
        engine.globalObject().setProperty("Format", engine.newQObject(self.format))
        body = json.dumps({"bindingsJson": json.dumps(bindings)})
        result = engine.evaluate(f"const hicsPreferences={body}, editing={json.dumps(edit)};\n" + self.program)
        self.assertFalse(result.isError(), result.toString())
        return json.loads(result.toString())

    def test_legacy_split_and_import_round_trip(self):
        for spelling in ("CTRL+ALT+T", "Alt+Ctrl+T", "Ctrl+Alt+T"):
            with self.subTest(spelling=spelling):
                expected = [["Ctrl+Alt+T"], ["Shift+F4", "F12"]]
                keys, error, profile = self.run_profile({"view.terminal": ["Shift+F4", spelling, "F12"]})
                self.assertEqual((keys, error), (expected, ""))
                self.assertEqual(profile, {"terminalPanel": expected[0], "view.terminal": expected[1]})
                self.assertEqual(self.run_profile(profile), [expected, "", profile])

    def test_default_and_panel_only(self):
        self.assertEqual(self.run_profile({}), [[["Ctrl+Alt+T"], ["Shift+F4", "Alt+T"]], "", {}])
        keys, error, profile = self.run_profile({"view.terminal": ["CTRL+ALT+T"]})
        self.assertEqual((keys, error), ([["Ctrl+Alt+T"], []], ""))
        self.assertEqual(profile["view.terminal"], [])

    def test_alternatives_and_mc_thumbnail_owner(self):
        keys, error, _ = self.run_profile({"terminalPanel": ["Alt+T"]})
        self.assertEqual(keys, [["Alt+T"], ["Shift+F4"]])
        self.assertIn("panel · external", error)
        engine = QJSEngine()
        result = engine.evaluate(handler("KeyEditor", "function schemeKeys(") +
                                 '\nschemeKeys("mc", "view.rename", ["F2", "Alt+R"])')
        self.assertEqual(result.toVariant(), ["Shift+F6", "Alt+R"])

    def test_disabled_and_independent_overrides(self):
        for old in ([], ["Shift+F4"]):
            keys, error, profile = self.run_profile({"view.terminal": old})
            self.assertEqual((keys, error, profile["terminalPanel"]), ([[], old], "", []))
        keys, error, _ = self.run_profile({"view.terminal": ["CTRL+ALT+T"], "terminalPanel": ["F12"]})
        self.assertEqual((keys, error), ([["F12"], ["Ctrl+Alt+T"]], ""))
        _, error, saved = self.run_profile({"view.terminal": []}, edit=True)
        self.assertEqual((error, saved), ("", {"view.terminal": [], "terminalPanel": ["Ctrl+Alt+T"]}))

    def test_explicit_conflict_rejected_and_no_duplicate_dispatch(self):
        keys, error, _ = self.run_profile({"terminalPanel": ["Alt+Ctrl+T"],
                                           "view.terminal": ["CTRL+ALT+T", "Shift+F4"]})
        self.assertEqual(keys, [["Ctrl+Alt+T"], ["Shift+F4"]])
        self.assertIn("panel · external", error)


if __name__ == "__main__":
    unittest.main()
