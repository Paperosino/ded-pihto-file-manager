"""REQ-KBD-131. Headless checks of the panel's own key routing, not PTY evidence."""
import json
import unittest

from PySide6.QtCore import QCoreApplication
from PySide6.QtQml import QJSEngine
from test_handlers import handler


class TerminalFocus(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.app = QCoreApplication.instance() or QCoreApplication([])
        cls.alive = handler("TerminalPanel", "function sessionAlive(")
        cls.press = handler("TerminalPanel", "function routeKey(")

    def dispatch(self, key, *, keys=("Ctrl+Alt+T",), modifiers=0, pid=42, repeat=False):
        event = dict(key=key, modifiers=modifiers, accepted=False, isAutoRepeat=repeat)
        engine = QJSEngine()
        result = engine.evaluate(self.alive + """
            const Qt = {Key_F6:"F6", NoModifier:0, TabFocusReason:1};
            const Format = {chord:key=>key};
            let effect = "none";
            const hideButton = {forceActiveFocus:()=>effect="focus"};
            const launched = true, display = {sessionAlive};
            const panel = {sessionEnded:()=>effect="release", hideRequested:()=>effect="hide"};
        """ + f"""
            const shell = {{getShellPID:()=>{pid}}};
            panel.toggleKeys = {json.dumps(keys)};
            const event = {json.dumps(event)};
            const press = {self.press};
            press(event, display.sessionAlive());
            JSON.stringify([event.accepted, effect]);
        """)
        self.assertFalse(result.isError(), result.toString())
        return json.loads(result.toString())

    def test_terminal_ownership(self):
        for key in ("F6", "Esc", "Tab", "Ctrl+L", "Ctrl+W", "Ctrl+D"):
            self.assertEqual(self.dispatch(key), [False, "none"], key)
        self.assertEqual(self.dispatch("Ctrl+Alt+T"), [True, "hide"])
        self.assertEqual(self.dispatch("Ctrl+Alt+T", repeat=True), [True, "none"])

    def test_unbound_palette_session(self):
        self.assertEqual(self.dispatch("F6", keys=[]), [True, "focus"])
        self.assertEqual(self.dispatch("F6", keys=[], modifiers=1), [False, "none"])
        self.assertEqual(self.dispatch("Ctrl+Alt+T", keys=[]), [False, "none"])

    def test_dead_session_consumes_first_input(self):
        for key in ("Esc", "F6", "Ctrl+Alt+T", "X"):
            self.assertEqual(self.dispatch(key, pid=0), [True, "release"], key)


if __name__ == "__main__":
    unittest.main()
