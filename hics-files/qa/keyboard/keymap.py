"""REQ-TEST-073. Exercise the chapter 14 summary with isolated Qt key events."""
import argparse
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
TESTS = ROOT / "tests/keyboard"
QML = ROOT / "qml/Hics/Files"
MANAGER = (QML / "HicsFileManager.qml").read_text()
VIEW = (QML / "FileView.qml").read_text()


def rows():
    table = (ROOT / "docs/spec/14-keyboard.md").read_text().split("## 13. ", 1)[1].split("## 14. ", 1)[0]
    lines = [line.strip() for line in table.splitlines() if line.strip().startswith("|")][2:]
    return [tuple(part.strip() for part in line.strip("|").split("|")) for line in lines]


def manifest():
    cases = {}
    for filename in ("CASES.md", "EXCEPTIONS.md"):
        for line in (TESTS / filename).read_text().splitlines():
            if not line.startswith("| "):
                continue
            cells = [s.strip() for s in line.strip("|").split("|")]
            if cells[0] == "№":
                continue
            number, *spec, kind, expected = cells
            i = int(number)
            if i in cases or len(spec) != 5 or not expected:
                raise ValueError(line)
            if filename == "EXCEPTIONS.md":
                if kind != "gap" or len(expected) < 40:
                    raise ValueError(line)
            elif kind not in {"window", "region", "view", "vim", "field", "route"}:
                raise ValueError(line)
            cases[i] = (tuple(spec), kind, expected)
    spec = rows()
    if sorted(cases) != list(range(1, len(spec)+1)):
        raise ValueError("Missing or extra §13 rows")
    for i, row in enumerate(spec, 1):
        if row != cases[i][0]:
            raise ValueError(f"Changed §13 row {i}: {row}")
    # Moving coverage into EXCEPTIONS requires a deliberate review. A count
    # alone would accept a swap between a tested row and an unrelated gap.
    approved = set()
    gaps = {i: reason for i, (_, kind, reason) in cases.items() if kind == "gap"}
    validate_gaps(gaps, approved)
    for i, stage in DEDICATED.items():
        if cases[i][1:] != ("route", stage):
            raise ValueError(f"{i}: missing dedicated application stage")
    return cases


def validate_gaps(gaps, approved):
    if set(gaps) != approved or len(set(gaps.values())) != len(gaps):
        raise ValueError("Review changed §13 exceptions or repeated reasons")


def view_source():
    template = (TESTS / "view.qml.in").read_text()
    handlers = []
    for prefix in ("function addressGesture(event)", "function selectAllVisible()", "function vimKey(event)", "Keys.onPressed: event =>", "Keys.onReturnPressed: event =>", "Keys.onEnterPressed: event =>"):
        block, = re.findall(r"^    " + re.escape(prefix) + r" \{.*?^    }", VIEW, re.M | re.S)
        handlers.append(block)
    for name in ("contextMenuKey", "contextMenuKeyAlt", "typeAheadPreviousKey", "typeAheadNextKey"):
        line, = re.findall(r"^    readonly property int " + name + ": .*", MANAGER, re.M)
        handlers.append(line)
    return template.replace("// HANDLERS", "\n".join(handlers))


def window_source(actions):
    # Keep both the production shortcut expression and its activation callback.
    source = """import QtQuick
Item {
    id: window
    focus: true
    property string observed: ""
    property bool navigationKeysEnabled: true
    property bool inView: true
    property bool splitOpen: false
    property bool defaultPaneChord: true
    property bool canReceiveTab: true
    property var tabLocations: Array(9)
    property var registry: ({dispatch: name => observed=name})
    property var activeFileView: ({
        activeFocus: window.inView, selectionCount: 2,
        navigateUp: () => observed="up", navigateForward: () => observed="forward",
        navigateBack: () => observed="back"
    })
    function focusPrimary() { observed="focusPrimary" }
    function focusSecondary() { observed="focusSecondary" }
    function focusPlaces() { observed="focusPlaces" }
    function showProperties() { observed="properties" }
    function keysFor(action, defaults) { return defaults }
"""
    source += "\n".join(re.findall(r"^    readonly property var \w+Keys: \[.*?\]$", MANAGER, re.M))
    for action in actions:
        if action == "numberedTab":
            block, = re.findall(r"^    Instantiator \{\n        model: 9\n.*?^    }", MANAGER, re.M | re.S)
            source += "\n" + block + "\n"
            continue
        # Keep wrapped callback arguments, stopping at the next member.
        pairs = re.findall(
            r'^        onActivated: [^\n]+(?:\n {9,}\S[^\n]*)*\n        sequences: window.keysFor\("'
            + re.escape(action) + r'", [^\n]+\)$', MANAGER, re.M)
        if len(pairs) != 1:
            raise ValueError(f"{action}: expected one shortcut, found {len(pairs)}")
        context = ""
        if action == "batchRename" and "batchContext ?" in pairs[0]:
            context, = re.findall(r"^        readonly property bool batchContext: activeFileView\.activeFocus\s+&&\s+activeFileView\.selectionCount > 1\n", MANAGER, re.M)
        source += "\nShortcut {\n" + context + pairs[0] + "\n}\n"
    return source + "\n}"


def chord(row):
    key = (row[1] if row[1] != "—" else row[2]).strip("`")
    for mark, name in zip("↑↓←→", ("Up", "Down", "Left", "Right")):
        key = key.replace(mark, name)
    return key.replace("PageDown", "PgDown").replace("PageUp", "PgUp")


def gestures(cases):
    for i, (row, kind, expected) in sorted(cases.items()):
        if i == 51:
            if row[1] != "`Alt+1`…`Alt+9`" or expected != "numberedTab":
                raise ValueError("unexpected numbered tab range")
            for n in range(1, 10):
                yield i, f"Alt+{n}", kind, f"{expected}{n}"
        else:
            yield i, chord(row), kind, expected


def run(cases):
    import os
    os.environ["QSG_RENDER_LOOP"] = "basic"
    os.environ["QT_QPA_PLATFORM"] = "offscreen"
    os.environ["QT_QUICK_BACKEND"] = "software"
    from PySide6.QtCore import Property, QUrl, Qt, Slot
    from PySide6.QtGui import QGuiApplication, QKeySequence
    from PySide6.QtQml import QQmlComponent
    from PySide6.QtQuick import QQuickView
    from PySide6.QtTest import QTest

    class Host(QQuickView):
        vimMode = Property(bool, lambda self: self.vim, lambda self, v: setattr(self, "vim", v))
        vim = False

        @Slot(int)
        def revisit(self, delta):
            self.rootObject().setProperty("observed", f"jump:{delta}")

    app = QGuiApplication([])
    executed = []
    failures = []
    messages = []
    actions = [result.split("/")[0] for _, kind, result in cases.values() if kind == "window"]
    for group, source in (("window", window_source(actions)), ("view", view_source()),
                          ("field", 'import QtQuick\nTextInput { focus: true; text: "start" }')):
        win = Host()
        win.engine().warnings.connect(lambda errors: messages.extend(e.toString() for e in errors))
        component = QQmlComponent(win.engine())
        url = QUrl.fromLocalFile(str(TESTS / (group + ".qml")))
        component.setData(source.encode(), url)
        if not component.isReady():
            raise ValueError(component.errorString())
        item = component.create()
        win.setContent(url, component, item)
        win.resize(400, 200)
        win.show()
        win.requestActivate()
        if not QTest.qWaitForWindowActive(win):
            raise RuntimeError("Qt focus unavailable")
        win.setProperty("vimMode", False)
        for i, key, kind, expected in gestures(cases):
            if group == "window":
                if kind not in ("window", "region"):
                    continue
                item.setProperty("inView", kind == "window")
            elif kind != group and not (group == "view" and kind == "vim"):
                continue
            if group == "field":
                item.setProperty("text", "start")
                item.selectAll()
                app.clipboard().setText("paste")
                if key == "Ctrl+Z":
                    QTest.keyClick(win, Qt.Key_X)
                    if item.property("text") == "start":
                        raise ValueError("Undo needs a real preceding edit")
                if key == "Ctrl+A":
                    item.deselect()
            else:
                item.setProperty("observed", "")
            if group == "view":
                item.setProperty("typeInput", {"text": "a" if key.endswith("F3") else "", "inputMethodComposing": False})
                win.setProperty("vimMode", kind == "vim")
            executed.append((i, key))
            if group == "window" and key == "Alt+Enter":
                key = "Alt+Return"
            sequence = QKeySequence(key)
            if not sequence.toString():
                raise ValueError(f"{i}: unmapped Qt key {key}")
            QTest.keySequence(win, sequence)
            app.processEvents()
            if group == "field":
                got = app.clipboard().text() if key == "Ctrl+C" else item.property(
                    "selectedText" if key == "Ctrl+A" else "text")
            elif kind == "vim" and key == "v":
                got = str(item.property("vimRange"))
            else:
                got = item.property("observed")
            if str(got) != expected.split("/")[-1]:
                failures.append(f"{i} {key}: {got!r} != {expected}")
        win.close()
    planned = [(i, key) for i, key, kind, _ in gestures(cases) if kind not in ("gap", "route")]
    if sorted(executed) != sorted(planned):
        raise ValueError("Missing or repeated isolated Qt gesture")
    if failures or messages:
        raise RuntimeError("\n".join(failures + messages))


DEDICATED = {71: "keyboard-terminal"}
ROUTES = {
    4: ("split/across", "split/split.log", "PASS split Enter and Return open across with source focus"),
    14: ("navigation/modes", "navigation/preview.log", "PASS paste modes cancel copy focus"),
    15: ("navigation/destination", "navigation/preview.log", "PASS paste destination cancel child focus"),
    28: ("projections/3", "projections/3.log", "PASS 3 columns keyboard traversal and return"),
    29: ("projections/3", "projections/3.log", "PASS 3 columns keyboard traversal and return"),
    39: ("history/default", "history/preview.log", "PASS history default cancel seek forward back focus"),
    60: ("preview-context/region", "preview-context/1100x760/region/probe.log", "side-preview verified 1100x760 region"),
    67: ("grouping/menu", "grouping/grouping.log", "PASS grouping shortcut context cancel extension focus"),
    70: ("side-preview/toggle", "side-preview/1100x760/reference/probe.log", "side-preview verified 1100x760 reference"),
    86: ("history/help", "history/preview.log", "PASS element help Ctrl+F1 address name focus"),
    87: ("history/app-menu", "history/preview.log", "PASS application menu Ctrl+M F10 cancel Go forward back focus"),
    103: ("side-preview/vim", "side-preview/1100x760/keyboard/probe.log", "side-preview verified 1100x760 keyboard"),
    104: ("template/1", "template/home/new.md", None),
    105: ("surfaces/12", "surfaces/12.log", "PASS 12 properties closed after three Tabs, view focused"),
    106: ("surfaces/12", "surfaces/12.log", "PASS 12 properties closed after three Tabs, view focused"),
    112: ("regex/1", "regex/regex.log", "PASS regex alp -> alp[ retained alpha,alpine -> alph matched alpha -> Escape restored all rows and focus"),
    97: ("vim-ex", "vim-ex/vim-ex.log", "PASS vim-ex fields ime reject mkdir cd touch rename trash undo"),
    107: ("danger-confirm", "danger-confirm/enter.log", "PASS danger-confirm enter"),
    113: ("tree-walk/expand", "tree-walk/tree-walk.log", "CHECK tree-walk Vim star five directories eight rows"),
    114: ("tree-walk/collapse", "tree-walk/tree-walk.log", "PASS tree-walk Escape subtree all hidden collapse cursor"),
    116: ("projections/4", "projections/4.log", "PASS tree Ctrl+Alt+Space a/b expanded collapsed focus a"),
    117: ("projections/117", "projections/117.log", "PASS 117 Ctrl+Alt+S allocated bytes visible Escape focus"),
    122: ("ops-extended/errors", "ops-extended/errors.log", "PASS keyboard ops errors"),
    76: ("create-link", "create-link/create-link.log", "PASS keyboard Ctrl+Alt+L four literal link targets"),
    96: ("vim-keys/block", "vim-keys/vim-keys.log", "PASS vim-keys rectangle shrink mark local return"),
    98: ("vim-keys/mark", "vim-keys/vim-keys.log", "PASS vim-keys rectangle shrink mark local return"),
    99: ("vim-keys/jump", "vim-keys/vim-keys.log", "PASS vim-keys rectangle shrink mark local return"),
    102: ("vim-dot", "vim-dot/vim-dot.log", "PASS vim-dot copy rename trash autorepeat undo"),
    45: ("hard-reload", "hard-reload.log", "PASS keyboard 45 hard reload empty single and batch separation"),
    118: ("refresh-thumbnails", "refresh-thumbnails.log", "PASS refresh visible thumbnails with Ctrl+Alt+R"),
}


def check_preview(directory):
    sizes = ("1100x760", "640x480")
    for suite, phases, effect in (
        ("side-preview", ("reference", "keyboard"), "Ctrl+Alt+O Home Down Home focus pixels Vim zi"),
        ("preview-context", ("region", "tree", "address", "rename"), "Ctrl+4 region Escape tree address rename"),
    ):
        summary = (directory / f"{suite}.log").read_text().splitlines()
        if summary != [f"PASS side-preview {size} {effect}" for size in sizes]:
            raise ValueError(f"{suite}: missing, changed or repeated preview results")
        for size in sizes:
            for phase in phases:
                log = directory / suite / size / phase / "probe.log"
                lines = log.read_text().splitlines()
                markers = [line for line in lines if line.startswith("side-preview verified")]
                if markers != [f"side-preview verified {size} {phase}"] or any(
                    line.startswith("FAIL ") or "Ambiguous shortcut" in line or "hics-fm-qml:" in line
                    for line in lines
                ):
                    raise ValueError(f"{log}: unexpected preview evidence")


def check_confirmation(directory):
    for mode in ("enter", "return", "swap", "cancel"):
        lines = (directory / "danger-confirm" / (mode + ".log")).read_text().splitlines()
        if [line for line in lines if line.startswith("PASS danger-confirm ")] != [
                f"PASS danger-confirm {mode}"] or any(
                "Ambiguous shortcut" in line or "hics-fm-qml:" in line or line.startswith("FAIL ")
                for line in lines):
            raise ValueError(f"Invalid confirmation route {mode}")


def check_routes(cases, directory, basic):
    actual = {i: result for i, (_, kind, result) in cases.items() if kind == "route"}
    if actual != ({i: spec[0] for i, spec in ROUTES.items()} | DEDICATED):
        raise ValueError("Unexpected route coverage")
    if not basic:
        check_preview(directory)
        check_confirmation(directory)
    checked = []
    for i, (name, path, marker) in ROUTES.items():
        if name.startswith("surfaces/") != basic:
            continue
        file = directory / path
        if marker is None:
            original = directory / "template/original"
            if not original.stat().st_size or original.samefile(file) or original.read_bytes() != file.read_bytes():
                raise ValueError(f"{i}: missing template copy")
        elif file.read_text().splitlines().count(marker) != 1:
            raise ValueError(f"{i}: expected one {marker}")
        if i == 76:
            hard = directory / "hard-link/create-link.log"
            if hard.read_text().splitlines().count("PASS keyboard copyTo hard link and inode") != 1:
                raise ValueError("Missing or repeated hard link proof")
        if i == 39:
            columns = directory / "history-columns/preview.log"
            if columns.read_text().splitlines().count("PASS history columns cancel seek forward back focus") != 1:
                raise ValueError("Missing or repeated Columns history route")
        if i == 106:
            tabs = [line for line in file.read_text().splitlines() if line.startswith("PASS properties Tab ")]
            if tabs != [f"PASS properties Tab {n} moved inside dialog" for n in range(1, 4)]:
                raise ValueError("Missing or repeated Tab movement in properties")
        checked.append(i)
    return checked


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--basic", type=Path)
    parser.add_argument("--extended", type=Path)
    parser.add_argument("--qt", action="store_true")
    args = parser.parse_args()
    if not any(vars(args).values()):
        args.qt = True
    cases = manifest()
    if args.basic:
        print("PASS §13 application routes", *check_routes(cases, args.basic, True))
    if args.extended:
        print("PASS §13 application routes", *check_routes(cases, args.extended, False))
    if args.qt:
        run(cases)
        print(qt_marker(cases))


def qt_marker(cases):
    count = sum(kind not in ("gap", "route") for _, kind, _ in cases.values())
    gaps = sum(kind == "gap" for _, kind, _ in cases.values())
    keys = sum(kind not in ("gap", "route") for _, _, kind, _ in gestures(cases))
    return f"PASS §13 isolated Qt rows={count}, keys={keys}, separate application rows={len(ROUTES)}, dedicated=71, exceptions={gaps}"


if __name__ == "__main__":
    main()
