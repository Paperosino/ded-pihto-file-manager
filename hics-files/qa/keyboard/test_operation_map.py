"""REQ-TEST-073. Compare §13 operation rows with the default core bindings.

This covers the portable keyboard chords only. Vim, mouse, Esc routing and
focus precedence need their own interaction tests. No Cargo or GUI required.
"""
from pathlib import Path
import re
import unittest


ROOT = Path(__file__).resolve().parents[2]
VIEW = {
    "Быстрый просмотр": "QuickView", "Переименовать": "Rename",
    "В корзину": "Trash", "Удалить безвозвратно": "DeletePermanently",
    "Копировать": "Copy", "Вырезать": "Cut", "Вставить": "Paste",
    "Вставить как": "PasteAs", "Вставить в папку…": "PasteIntoFolder",
    "Выделить всё": "SelectAll", "Инвертировать": "InvertSelection",
    "Снять выделение": "ClearSelection", "К родителю": "GoUp",
    "Свойства": "Properties", "Новая папка": "NewFolder", "Новый файл": "NewFile",
}
WINDOW = {
    "Назад": "GoBack", "Вперёд": "GoForward", "Фильтр": "Filter",
    "Обновить": "Refresh", "Скрытые файлы": "ToggleHidden",
    "Отменить": "Undo", "Повторить": "Redo", "Палитра команд": "Palette",
}
# Chords handled elsewhere. Keep the literal §13 suffix so a newly added
# alternative cannot disappear silently.
OTHER_INPUT = {
    "Rename": "`R` (vim)", "Trash": "`dd`", "Copy": "`yy`", "Paste": "`p`",
    "PasteAs": "`P`", "ClearSelection": "`Esc`", "GoUp": "`-`",
    "GoBack": "кнопка мыши", "GoForward": "кнопка мыши", "Filter": "`/` (vim)",
}
BINDING = re.compile(
    r'Binding\s*\{\s*command:\s*Command::(\w+),\s*primary:\s*Chord::new\("([^"]+)"\),'
    r'\s*alternative:\s*(?:None|Some\(Chord::new\("([^"]+)"\)\)),?\s*\}\s*,'
)


def parse_defaults(source):
    table = source.split("pub const DEFAULT_BINDINGS: &[Binding] = &[", 1)[1].split("];", 1)[0]
    bindings = {}
    while table.strip():
        match = BINDING.match(table.lstrip())
        if not match or match[1] in bindings:
            raise ValueError("unparsed or duplicate default binding")
        bindings[match[1]] = (match[2], match[3])
        table = table.lstrip()[match.end():]
    return bindings


def check(spec, source):
    section = spec.split("\n## 13. ", 1)[1].split("\n## 14. ", 1)[0]
    rows = {}
    for line in section.splitlines():
        if line.startswith("| "):
            label, *cells = (cell.strip() for cell in line[1:-1].split("|"))
            if label in rows or len(cells) != 4:
                raise ValueError(f"duplicate or malformed row {label}")
            rows[label] = cells
    bindings = parse_defaults(source)
    spelling = {"Del": "Delete", "Return": "Enter", "Up": "↑", "Left": "←", "Right": "→"}

    def chord(value):
        return "`" + "+".join(spelling.get(k, k) for k in value.split("+")) + "`"

    for commands, scope, priority in ((VIEW, "вид", "2"), (WINDOW, "окно", "1")):
        for label, command in commands.items():
            if command not in bindings:
                raise ValueError(f"missing {command}")
            primary, alternative = bindings[command]
            if command == "PasteIntoFolder":
                # §13 lists the service shortcut. REQ-KBD-007 keeps Ctrl+Alt secondary.
                if primary != "Ctrl+Shift+Insert" or not alternative:
                    raise ValueError("missing primary or service chord for PasteIntoFolder")
                primary, alternative = alternative, None
            alternatives = [chord(alternative)] if alternative else []
            if command in OTHER_INPUT:
                alternatives.append(OTHER_INPUT[command])
            expected = [chord(primary), ", ".join(alternatives) or "—", scope, priority]
            if rows.get(label) != expected:
                raise ValueError(f"{label} vs {command}: {rows.get(label)} != {expected}")


class OperationMap(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.spec = (ROOT / "docs/spec/14-keyboard.md").read_text(encoding="utf-8")
        cls.source = (ROOT / "crates/hics-fm-core/src/keymap.rs").read_text(encoding="utf-8")

    def test_operations(self):
        check(self.spec, self.source)

    def test_map_drift(self):
        line = next(s for s in self.spec.split("\n## 13. ", 1)[1].splitlines()
                    if s.startswith("| В корзину |"))
        for changed in ("", line + "\n" + line, line.replace("вид", "поле"),
                        line.replace("2", "1"), line.replace("F8", "F9"),
                        line.replace("Delete", "Shift+Delete")):
            with self.subTest(changed=changed), self.assertRaises(ValueError):
                check(self.spec.replace(line, changed), self.source)

    def test_binding_drift(self):
        for old, new in (('new("Shift+Del")', 'new("Del")'),
                         ('new("Ctrl+Insert")', 'new("Ctrl+X")'),
                         ('new("Ctrl+Alt+V")', 'new("Alt+V")'),
                         ("Command::PasteAs,", "Command::Copy,"),
                         ("Command::SelectAll,", "Command::Unknown,")):
            with self.subTest(old=old), self.assertRaises(ValueError):
                check(self.spec, self.source.replace(old, new))


if __name__ == "__main__":
    unittest.main()
