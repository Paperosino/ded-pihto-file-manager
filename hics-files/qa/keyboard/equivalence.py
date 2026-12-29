#!/usr/bin/env python3
"""Independent mouse/keyboard parity audit for REQ-KBD-001 and REQ-KBD-131.

The audit reads all QML files under qml/Hics/Files (the inventory currently
contains 67 files), extracts pointer/menu/dialog handlers, and matches their
targets against keyboard routes declared in QML:

* ActionRegistry action keys and the command-palette route (Ctrl+Shift+P /
  Ctrl+K) to every registered action;
* Shortcut sequences and Keys.on*Pressed / onAccepted / onRejected handlers;
* standard-control activation is reported in a separate STANDARD_CONTROL
  category after checking focusPolicy, activeFocusOnTab and enabled; it is
  never silently mixed into proven keyboard routes;
* the 18 §13 rows from tests/keyboard/EXCEPTIONS.md are known GAPS, not
  coverage.  They are printed as GAP EXCEPTION and are not counted as
  approved.

The output is a static audit report, not a met claim for REQ-KBD-001 or
REQ-KBD-131.  The script performs its own positive, negative, palette,
standard-control and exception-gap self-tests on embedded QML fragments.
It writes nothing and does not import the existing keyboard acceptance code.

Usage:
    python3 -B qa/keyboard/equivalence.py [--root DIR] [--self-test]
Exit:
    0 every self-test passed and the static report has no gaps or unverified
      standard-control routes;
    1 a self-test failed, an action is uncovered, a §13 gap matched, a
      standard control is not statically proven, or a dialog lacks a keyboard
      dismissal route;
    2 bad arguments or missing input files.
"""
from __future__ import annotations

import argparse
import re
import sys
from collections import Counter
from dataclasses import dataclass
from pathlib import Path

QML_DIR = Path("qml/Hics/Files")
EXCEPTIONS_FILE = Path("tests/keyboard/EXCEPTIONS.md")
EXPECTED_QML_FILES = 67
EXPECTED_EXCEPTIONS = 18

KEYWORDS = {
    "if", "for", "while", "switch", "catch", "function", "return", "typeof",
    "new", "delete", "void", "in", "of", "do", "else", "try", "with", "throw",
    "yield", "await", "instanceof", "case", "default", "break", "continue",
}

BUILTIN_METHODS = {
    "parse", "stringify", "from", "keys", "values", "entries", "max", "min",
    "abs", "floor", "ceil", "round", "pow", "sqrt", "isNaN", "parseInt",
    "parseFloat", "toString", "valueOf", "toFixed", "slice", "splice", "split",
    "replace", "replaceAll", "trim", "trimStart", "trimEnd", "includes",
    "indexOf", "lastIndexOf", "startsWith", "endsWith", "toLowerCase",
    "toUpperCase", "toLocaleLowerCase", "toLocaleUpperCase", "charAt",
    "charCodeAt", "substring", "substr", "concat", "push", "pop", "shift",
    "unshift", "map", "filter", "reduce", "forEach", "find", "findIndex",
    "some", "every", "sort", "reverse", "join", "fill", "flat", "flatMap",
    "then", "catch", "finally", "bind", "call", "apply", "hasOwnProperty",
    "get", "set", "delete", "has", "add", "clear", "size",
}

IGNORED_METHODS = {
    # Focus, painting and other UI mechanics rather than user commands.
    "forceActiveFocus", "focus", "focusContent", "focusSidebar",
    "focusAfterError", "clearTypeAhead", "cancelPendingOpen", "dismissHover",
    "selectionModifiers", "setCursor", "moveSelectionCursor",
    "positionViewAtIndex", "positionViewAtBeginning", "forceLayout",
    "updatePreview", "syncPreview", "invalidatePreview", "scheduleUpdate",
    "requestPaint", "update", "invalidate", "notify", "isBackground",
    "bandMayStartAt", "bandPointerRelease", "armOutsideRenamePress",
    "outsideRenameCurrent", "containsEditingPoint", "hitsSelectionBox",
    "interacted", "cancelFlick",
    # Qt / JavaScript mechanics and signal plumbing.  User commands such as
    # open/close/show/popup/drop/start/launch are intentionally NOT ignored:
    # they must be matched explicitly or reported.
    "mapFromItem", "mapToItem", "indexAt", "rowAt", "contains", "itemAt",
    "valueAt", "callLater", "binding", "point", "rect", "font", "formatDate",
    "dispatch", "showPanel", "setProperty", "nextId", "updateRange",
    # Pure queries / formatting helpers.
    "isDirectoryRow", "isFileRow", "rowIdentity", "rowUri", "rowForIdentity",
    "rowForSourceSnapshot", "rowSourceSnapshot", "readTags", "appendTags",
    "updateRows", "reconcile", "positionOf", "labelFor", "iconFor",
    "sectionBit", "collapsed", "currentRow", "ancestorLocation",
    "childLocation", "parentLocation", "homeLocation", "canonicalLocation",
    "localDestination", "indexOfUri", "treeIndex", "qsTr", "qsTranslate",
    "qsTrId", "arg", "pair", "displayName", "displayPath", "number",
    "dataSizeText", "sizeUnitName", "shortcutSheet", "webHost", "webDrop",
    "dragModifiers", "dragClockMs", "chord", "formatDate",
}

# No gesture aliases.  A matching method name does not prove the same effect;
# pointer gestures are reported unless an explicit keyboard route or action
# code is found in the same file.

STANDARD_FOCUSABLE_TYPES = {
    "Button", "ToolbarButton", "ActionButton", "NoticeButton", "CheckBox", "Switch",
    "RadioButton", "MenuItem", "HicsMenuItem", "MenuOption", "TabButton",
    "HeaderCell", "ItemDelegate", "ComboBox", "SpinBox", "Slider",
    "TextField", "TextArea", "TextInput",
}
MENU_ITEM_TYPES = {"MenuItem", "HicsMenuItem", "MenuOption"}
POINTER_STATE_HANDLERS = {
    "onActiveChanged", "onPressedChanged", "onGrabChanged",
    "onCentroidChanged", "onCanceled",
}
MOUSE_SIGNAL_HANDLERS = {
    "onContextMenuRequested", "onContextOpenRequested", "onNewTabUriRequested",
    "onNewTabRequested", "onActivationRequested", "onPropertiesRequested",
    "onQuickViewRequested", "onPreviewRequested", "onPrimaryRequested",
    "onSecondaryRequested", "onRequested", "onInteracted",
    "onCopyToRequested", "onMoveToRequested", "onDropped", "onEntered",
    "onExited",
}
CONTROL_CHANGES = {"onActivated", "onToggled", "onValueModified"}
MOUSE_HANDLERS = {
    *CONTROL_CHANGES,
    "onClicked", "onDoubleClicked", "onPressed", "onReleased", "onTapped",
    "onDoubleTapped", "onWheel", "onTriggered", "onPositionChanged",
    *POINTER_STATE_HANDLERS,
    *MOUSE_SIGNAL_HANDLERS,
}
HANDLER_KINDS = {
    "onClicked": "click",
    "onDoubleClicked": "double-click",
    "onPressed": "press",
    "onReleased": "release",
    "onTapped": "tap",
    "onDoubleTapped": "double-tap",
    "onWheel": "wheel",
    "onTriggered": "menu-trigger",
    "onPositionChanged": "drag",
    "onActiveChanged": "pointer-drag",
    "onPressedChanged": "pointer-drag",
    "onGrabChanged": "pointer-drag",
    "onCentroidChanged": "pointer-drag",
    "onCanceled": "pointer-drag",
    **{name: "mouse-signal" for name in MOUSE_SIGNAL_HANDLERS},
}
DIALOG_STANDARD_METHODS = {
    "accept", "reject", "close", "cancel", "dismiss", "submit",
}

# Numbered §13 exceptions mapped to the mouse-handler targets they describe.
# The first entry is used by the self-test; the remaining entries cover the
# concrete QML spellings found in the current tree.
EXCEPTION_METHODS: dict[int, tuple[str, ...]] = {
    45: ("hardRefresh", "reloadHard", "requestHardRefresh", "refreshHard"),
    60: ("focusPreview", "previewFocus", "showPreviewPanel"),
    70: ("previewPanel", "togglePreviewPanel"),
    71: ("terminalPanel", "showTerminal", "toggleTerminal"),
    76: ("createLink", "linkSelected", "makeLink"),
    96: ("blockSelection", "visualBlock"),
    97: ("commandLine", "exCommand"),
    98: ("setMark", "markDocument"),
    99: ("gotoMark", "jumpMark"),
    102: ("repeatLast", "repeatAction"),
    103: ("previewToggle", "togglePreview"),
    107: ("dangerousConfirm", "confirmDangerous", "confirmDanger"),
    113: ("expandAll", "expandAllTree", "expandAllGroups"),
    114: ("collapseAll", "collapseAllTree"),
    116: ("toggleNode", "toggleExpanded", "toggleTree"),
    117: ("folderSize", "calculateFolderSize", "measureFolder"),
    118: ("refreshThumbnails", "recalculateThumbnails"),
    122: ("copyErrorList", "copyReportErrors", "copyErrors"),
}
EXTRA_EXCEPTION_ALIASES: dict[int, tuple[str, ...]] = {
    70: ("quickView", "showQuickView"),
    103: ("previewToggle", "togglePreview"),
}


@dataclass
class ExceptionRow:
    number: int
    action: str
    reason: str


@dataclass
class Block:
    type: str
    start: int
    open: int
    close: int
    line: int


@dataclass
class FileInfo:
    name: str
    text: str
    masked: str
    pairs: dict[int, int]
    blocks: list[Block]


@dataclass
class Action:
    code: str
    keys: list[str]
    run: str
    file: str


@dataclass
class KeyboardHandler:
    file: str
    line: int
    methods: set[str]
    codes: set[str]


@dataclass
class Entry:
    file: str
    line: int
    handler: str
    kind: str
    methods: set[str]
    codes: set[str]
    block_type: str
    standard_status: str
    standard_detail: str
    in_dialog: bool


@dataclass
class Finding:
    file: str
    line: int
    handler: str
    target: str
    detail: str


@dataclass
class Analysis:
    entries: int
    findings: list[Finding]
    exception_gaps: list[tuple[Finding, int]]
    standard_controls: list[tuple[Finding, str]]
    counts: Counter
    dialogs: int
    dialog_issues: list[Finding]
    shortcuts: int
    actions: int


def mask_qml(text: str, mask_strings: bool = True) -> str:
    """Blank QML comments (and optionally string bodies), preserving offsets."""
    out: list[str] = []
    i = 0
    n = len(text)
    state = ""
    while i < n:
        c = text[i]
        if state == "line":
            if c == "\n":
                state = ""
                out.append(c)
            else:
                out.append(" ")
            i += 1
            continue
        if state == "block":
            if text.startswith("*/", i):
                state = ""
                out.extend((" ", " "))
                i += 2
                continue
            out.append(c if c == "\n" else " ")
            i += 1
            continue
        if state in ('"', "'", "`"):
            if c == "\\":
                if mask_strings:
                    out.extend((" ", " "))
                else:
                    out.extend(text[i:i + 2])
                i += 2
                continue
            if c == state:
                state = ""
                out.append(" " if mask_strings else c)
                i += 1
                continue
            out.append(("\n" if c == "\n" else " ") if mask_strings else c)
            i += 1
            continue
        if text.startswith("//", i):
            state = "line"
            out.extend((" ", " "))
            i += 2
            continue
        if text.startswith("/*", i):
            state = "block"
            out.extend((" ", " "))
            i += 2
            continue
        if c in "\"'`":
            state = c
            out.append(" " if mask_strings else c)
            i += 1
            continue
        out.append(c)
        i += 1
    return "".join(out)


def brace_pairs(masked: str) -> dict[int, int]:
    stack: list[int] = []
    pairs: dict[int, int] = {}
    for index, char in enumerate(masked):
        if char == "{":
            stack.append(index)
        elif char == "}" and stack:
            pairs[stack.pop()] = index
    return pairs


def matching_delimiter(text: str, open_index: int, opener: str, closer: str):
    depth = 0
    for index in range(open_index, len(text)):
        char = text[index]
        if char == opener:
            depth += 1
        elif char == closer:
            depth -= 1
            if depth == 0:
                return index
    return None


def split_top_level(original: str, masked: str) -> list[str]:
    parts: list[str] = []
    start = 0
    depth = 0
    for index, char in enumerate(masked):
        if char in "([{":
            depth += 1
        elif char in ")]}":
            depth = max(0, depth - 1)
        elif char == "," and depth == 0:
            parts.append(original[start:index])
            start = index + 1
    parts.append(original[start:])
    return parts


def line_of(text: str, index: int) -> int:
    return text.count("\n", 0, index) + 1


def line_indent(text: str, index: int) -> int:
    start = text.rfind("\n", 0, index) + 1
    end = start
    while end < len(text) and text[end] in " \t":
        end += 1
    return end - start


def property_value_end(masked: str, start: int) -> int:
    depth = 0
    index = start
    while index < len(masked):
        char = masked[index]
        if char in "([{":
            depth += 1
        elif char in ")]}":
            if depth == 0:
                break
            depth -= 1
        elif char in ";\n" and depth == 0:
            break
        index += 1
    return index


def build_info(name: str, text: str) -> FileInfo:
    masked = mask_qml(text, True)
    pairs = brace_pairs(masked)
    blocks: list[Block] = []
    for match in re.finditer(r"\b([A-Z][A-Za-z0-9_.]*)\s*\{", masked):
        open_index = match.end() - 1
        close_index = pairs.get(open_index)
        if close_index is not None:
            blocks.append(Block(match.group(1), match.start(), open_index,
                                close_index, line_of(text, match.start())))
    return FileInfo(name, text, masked, pairs, blocks)


def enclosing_chain(info: FileInfo, offset: int) -> list[Block]:
    candidates = [block for block in info.blocks
                  if block.open < offset < block.close]
    candidates.sort(key=lambda block: (block.close - block.open, -block.open))
    return candidates


def capture_handler(original: str, masked: str, pairs: dict[int, int],
                    position: int, base_indent: int) -> str:
    n = len(masked)
    start = position
    while start < n and masked[start] in " \t\r\n":
        start += 1
    if start < n and masked[start] == "{":
        close = pairs.get(start)
        if close is not None:
            return original[start + 1:close]
    newline = masked.find("\n", start)
    if newline < 0:
        newline = n
    head = masked[start:newline]
    if "=>" in head or head.lstrip().startswith("function"):
        brace = masked.find("{", start, newline)
        if brace >= 0 and brace in pairs:
            return original[brace + 1:pairs[brace]]
    end = newline
    line_start = newline + 1
    while line_start < n:
        line_end = masked.find("\n", line_start)
        if line_end < 0:
            line_end = n
        line = masked[line_start:line_end]
        if not line.strip():
            end = line_end
            line_start = line_end + 1
            continue
        indent = len(line) - len(line.lstrip(" \t"))
        if indent <= base_indent:
            break
        end = line_end
        line_start = line_end + 1
    if end < start:
        end = start
    return original[start:end]


def method_names(expression: str) -> set[str]:
    masked = mask_qml(expression, True)
    names: set[str] = set()
    for match in re.finditer(
        r"(?<![\w$.])((?:[A-Za-z_$][\w$]*\s*\.\s*)*[A-Za-z_$][\w$]*)\s*\(",
        masked,
    ):
        callee = re.sub(r"\s+", "", match.group(1))
        parts = callee.split(".")
        # Namespace/helper calls (Qt.callLater, Format.pair, Drag.cancel,
        # Theme.scaled, PointerDevice.*) are mechanisms, not user actions.
        if len(parts) >= 2 and parts[-2] in {
            "Qt", "Format", "Theme", "Drag", "PointerDevice", "Math", "JSON",
            "Object", "Array", "String", "Number",
        }:
            continue
        name = parts[-1]
        if name in KEYWORDS or name in BUILTIN_METHODS:
            continue
        if name in IGNORED_METHODS:
            continue
        names.add(name)
    return names


def extract_codes(expression: str) -> set[str]:
    clean = mask_qml(expression, False)
    codes: set[str] = set()
    for match in re.finditer(r"\bdispatch\s*\(\s*\"([^\"]+)\"", clean):
        codes.add(match.group(1))
    for match in re.finditer(r"\.(?:launch|showPanel)\s*\(\s*\"([^\"]+)\"", clean):
        argument = match.group(1)
        if argument == "commands":
            argument = "palette"
        codes.add(argument)
    for match in re.finditer(r"\.chooseMode\s*\(\s*\"([^\"]+)\"", clean):
        codes.add(match.group(1))
    return codes


def decode_qml_string(expression: str):
    expression = expression.strip()
    if len(expression) >= 2 and expression[0] == expression[-1] == '"':
        inner = expression[1:-1]
        inner = inner.replace('\\"', '"').replace("\\\\", "\\")
        return inner
    return None


def parse_key_properties(info: FileInfo) -> dict[str, list[str]]:
    clean = mask_qml(info.text, False)
    result: dict[str, list[str]] = {}
    for match in re.finditer(
        r"readonly\s+property\s+var\s+(\w+Keys)\s*:\s*\[([^\]]*)\]",
        clean,
        re.S,
    ):
        result[match.group(1)] = re.findall(
            r'"((?:[^"\\]|\\.)*)"', match.group(2)
        )
    return result


def keys_from_expression(expression: str, key_props: dict[str, list[str]],
                         numbered_count: int = 0) -> list[str]:
    expr = expression.strip()
    reference = re.fullmatch(r"window\.(\w+)", expr)
    if reference:
        return list(key_props.get(reference.group(1), []))
    if numbered_count and "index" in expr and "Alt+" in expr:
        return [f"Alt+{number}" for number in range(1, numbered_count + 1)]
    if "[" in expr and "]" in expr:
        inside = expr[expr.find("[") + 1:expr.rfind("]")]
        return re.findall(r'"((?:[^"\\]|\\.)*)"', inside)
    return []


def parse_actions(info: FileInfo, key_props: dict[str, list[str]]) -> list[Action]:
    marker = re.search(
        r"\bcomponent\s+ActionRegistry\s*:\s*QtObject\s*\{",
        info.masked,
    )
    if not marker:
        return []
    open_index = marker.end() - 1
    close_index = info.pairs.get(open_index)
    if close_index is None:
        return []

    group_count = 10
    group_match = re.search(
        r"readonly\s+property\s+var\s+groupTitles\s*:\s*\[",
        info.masked,
    )
    if group_match:
        array_open = group_match.end() - 1
        array_close = matching_delimiter(info.masked, array_open, "[", "]")
        if array_close is not None:
            content_masked = info.masked[array_open + 1:array_close]
            depth = 0
            commas = 0
            for char in content_masked:
                if char in "([{":
                    depth += 1
                elif char in ")]}":
                    depth = max(0, depth - 1)
                elif char == "," and depth == 0:
                    commas += 1
            group_count = commas + 1 if content_masked.strip() else 0
    numbered_count = 9
    numbered_match = re.search(
        r"Array\.from\(\s*\{\s*length:\s*(\d+)",
        info.masked,
    )
    if numbered_match:
        numbered_count = int(numbered_match.group(1))

    actions: list[Action] = []
    for match in re.finditer(r"\baction\s*\(", info.masked):
        if not (open_index < match.start() < close_index):
            continue
        if re.search(r"function\s*$", info.masked[max(0, match.start() - 20):match.start()]):
            continue
        paren_open = match.end() - 1
        paren_close = matching_delimiter(info.masked, paren_open, "(", ")")
        if paren_close is None or paren_close > close_index:
            continue
        original = info.text[paren_open + 1:paren_close]
        masked = info.masked[paren_open + 1:paren_close]
        args = split_top_level(original, masked)
        if len(args) != 6:
            continue
        code_expr = args[0].strip()
        keys_expr = args[3].strip()
        run_expr = args[5]
        literal = decode_qml_string(code_expr)
        codes: list[str] = []
        if literal is not None:
            codes = [literal]
        elif "groupBy-" in code_expr and "criterion" in code_expr:
            codes = [f"groupBy-{number}" for number in range(group_count)]
        elif "numberedTab" in code_expr and "index" in code_expr:
            codes = [f"numberedTab{number}"
                     for number in range(1, numbered_count + 1)]
        else:
            continue
        keys = keys_from_expression(
            keys_expr,
            key_props,
            numbered_count if "numberedTab" in code_expr else 0,
        )
        for code in codes:
            actions.append(Action(code, list(keys), run_expr, info.name))
    return actions


def parse_functions(info: FileInfo) -> dict[str, tuple[set[str], set[str]]]:
    """Named local functions and the methods/codes their bodies invoke."""
    functions: dict[str, tuple[set[str], set[str]]] = {}
    for match in re.finditer(r"\bfunction\s+([A-Za-z_$][\w$]*)\s*\(", info.masked):
        paren_open = match.end() - 1
        paren_close = matching_delimiter(info.masked, paren_open, "(", ")")
        if paren_close is None:
            continue
        brace = paren_close + 1
        while brace < len(info.masked) and info.masked[brace] in " \t\r\n":
            brace += 1
        if brace >= len(info.masked) or info.masked[brace] != "{":
            continue
        close = info.pairs.get(brace)
        if close is None:
            continue
        body = info.text[brace + 1:close]
        name = match.group(1)
        methods, codes = functions.get(name, (set(), set()))
        methods |= method_names(body)
        codes |= extract_codes(body)
        functions[name] = (methods, codes)
    return functions


def expand_route(methods: set[str], codes: set[str],
                 functions: dict[str, tuple[set[str], set[str]]]):
    """Close a keyboard route over calls to named functions in the same file."""
    methods = set(methods)
    codes = set(codes)
    changed = True
    while changed:
        changed = False
        for name in list(methods):
            if name not in functions:
                continue
            extra_methods, extra_codes = functions[name]
            new_methods = extra_methods - methods
            new_codes = extra_codes - codes
            if new_methods or new_codes:
                methods |= new_methods
                codes |= new_codes
                changed = True
    return methods, codes


def has_nonempty_sequences(expression: str,
                           key_props: dict[str, list[str]]) -> bool:
    expr = expression.strip()
    if not expr:
        return False
    if "keysFor(" in expr:
        comma = expr.find(",", expr.find("keysFor("))
        tail = expr[comma + 1:].strip() if comma >= 0 else expr
        reference = re.match(r"window\.(\w+)", tail)
        if reference:
            return bool(key_props.get(reference.group(1), []))
        bracket = re.search(r"\[(.*)\]", tail, re.S)
        if not bracket:
            return False
        return bool(re.search(r'"[^"]+"', bracket.group(1)))
    reference = re.match(r"window\.(\w+)", expr)
    if reference:
        return bool(key_props.get(reference.group(1), []))
    return bool(re.search(r'"[^"]+"', expr))


def iter_shortcuts(info: FileInfo, key_props: dict[str, list[str]]):
    for block in info.blocks:
        if block.type != "Shortcut":
            continue
        segment_masked = info.masked[block.open:block.close]
        sequence_match = re.search(r"\bsequences?\s*:", segment_masked)
        if not sequence_match:
            continue
        sequence_start = block.open + sequence_match.end()
        sequence_end = property_value_end(info.masked, sequence_start)
        sequence_expr = info.text[sequence_start:sequence_end].strip()
        if not has_nonempty_sequences(sequence_expr, key_props):
            continue
        activation = re.search(r"\bonActivated\s*:", segment_masked)
        if not activation:
            continue
        activation_start = block.open + activation.end()
        base = line_indent(info.text, block.open + activation.start())
        body = capture_handler(info.text, info.masked, info.pairs,
                               activation_start, base)
        yield KeyboardHandler(
            info.name,
            line_of(info.text, block.open + activation.start()),
            method_names(body),
            extract_codes(body),
        )


def iter_key_handlers(info: FileInfo):
    for match in re.finditer(r"\bKeys\.on(?:[A-Za-z]+)?Pressed\s*:", info.masked):
        base = line_indent(info.text, match.start())
        body = capture_handler(info.text, info.masked, info.pairs,
                               match.end(), base)
        yield KeyboardHandler(
            info.name,
            line_of(info.text, match.start()),
            method_names(body),
            extract_codes(body),
        )
    for match in re.finditer(r"(?<![\w.])on(?:Accepted|Rejected)\s*:", info.masked):
        base = line_indent(info.text, match.start())
        body = capture_handler(info.text, info.masked, info.pairs,
                               match.end(), base)
        yield KeyboardHandler(
            info.name,
            line_of(info.text, match.start()),
            method_names(body),
            extract_codes(body),
        )


def direct_block_lines(info: FileInfo, block: Block) -> str:
    """Direct properties of a control block, excluding deeper child blocks."""
    raw = info.masked[block.open + 1:block.close]
    lines = raw.splitlines()
    entries = []
    for line in lines:
        if not line.strip():
            continue
        indent = len(line) - len(line.lstrip(" \t"))
        entries.append((indent, line))
    if not entries:
        return raw
    minimum = min(indent for indent, _ in entries)
    return "\n".join(line for indent, line in entries if indent == minimum)


def standard_control_status(info: FileInfo, chain: list[Block],
                            handler: str) -> tuple[str, str]:
    """Classify a standard-control handler without pretending a runtime proof.

    focusPolicy, activeFocusOnTab and enabled are inspected explicitly.  A
    conditional enabled binding is kept in the separate STANDARD_CONTROL
    category; it is not counted as an explicit keyboard route.
    """
    if not chain or handler not in ("onClicked", "onTapped", "onTriggered", *CONTROL_CHANGES):
        return "", ""
    block = chain[0]
    if handler == "onTriggered":
        if block.type not in MENU_ITEM_TYPES:
            return "", ""
    elif block.type not in STANDARD_FOCUSABLE_TYPES:
        return "", ""
    direct = direct_block_lines(info, block)
    focus = re.search(r"focusPolicy\s*:\s*Qt\.(\w+)", direct)
    if focus and focus.group(1) not in {"StrongFocus", "TabFocus", "WheelFocus"}:
        return "focus-gap", f"focusPolicy=Qt.{focus.group(1)}"
    if re.search(r"activeFocusOnTab\s*:\s*false", direct):
        return "focus-gap", "activeFocusOnTab=false"
    enabled = re.search(r"(?<![\w.])enabled\s*:\s*([^\n;}]*)", direct)
    visible = re.search(r"(?<![\w.])visible\s*:\s*([^\n;}]*)", direct)
    if visible and visible.group(1).strip() == "false":
        return "inactive", "visible=false"
    if enabled:
        expression = enabled.group(1).strip()
        if expression == "false":
            return "inactive", "enabled=false"
        if expression != "true":
            return "conditional", f"enabled={expression or 'expression'}"
    detail = (f"focusPolicy=Qt.{focus.group(1)}" if focus
              else "default focusPolicy")
    return "proven", detail


def parse_entries(info: FileInfo) -> list[Entry]:
    entries: list[Entry] = []
    pattern = r"(?<![\w.])(on[A-Z][A-Za-z0-9_]*)\s*:"
    for match in re.finditer(pattern, info.masked):
        handler = match.group(1)
        if handler not in MOUSE_HANDLERS:
            continue
        chain = enclosing_chain(info, match.start())
        if not chain:
            continue
        block_type = chain[0].type
        # Choice, HeaderCell, FileView and ComboBox can originate from a
        # pointer. Shortcut.onActivated is keyboard evidence only.
        if handler == "onActivated" and block_type.split(".")[-1] == "Shortcut":
            continue
        if handler == "onTriggered":
            if block_type not in MENU_ITEM_TYPES:
                continue
        elif handler == "onPositionChanged":
            if block_type != "MouseArea":
                continue
        elif handler in POINTER_STATE_HANDLERS:
            if block_type not in ("MouseArea", "TapHandler", "DragHandler"):
                continue
        elif handler == "onWheel":
            if block_type not in ("WheelHandler", "MouseArea", "Flickable"):
                continue
        base = line_indent(info.text, match.start())
        body = capture_handler(info.text, info.masked, info.pairs,
                               match.end(), base)
        methods = method_names(body)
        codes = extract_codes(body)
        for block in chain:
            if block.type in MENU_ITEM_TYPES:
                segment = mask_qml(info.text[block.open:block.close], False)
                action_id = re.search(r'\bactionId\s*:\s*"([^"]+)"', segment)
                if action_id:
                    codes.add(action_id.group(1))
                break
        status, detail = standard_control_status(info, chain, handler)
        entries.append(Entry(
            file=info.name,
            line=line_of(info.text, match.start()),
            handler=handler,
            kind=HANDLER_KINDS.get(handler, handler),
            methods=methods,
            codes=codes,
            block_type=block_type,
            standard_status=status,
            standard_detail=detail,
            in_dialog=any(block.type == "Dialog" for block in chain),
        ))
    return entries


def parse_exceptions(path: Path) -> dict[int, ExceptionRow]:
    rows: dict[int, ExceptionRow] = {}
    text = path.read_text(encoding="utf-8")
    for line in text.splitlines():
        if not line.startswith("| "):
            continue
        cells = [cell.strip() for cell in line.strip("|").split("|")]
        if len(cells) < 8 or cells[0] == "№":
            continue
        try:
            number = int(cells[0])
        except ValueError:
            continue
        if cells[6] != "gap":
            continue
        if number in rows:
            raise ValueError(f"duplicate exception row {number}")
        rows[number] = ExceptionRow(number, cells[1], cells[7])
    return rows


def exception_for(target: str, exceptions: dict[int, ExceptionRow]):
    for number in sorted(exceptions):
        if target in EXCEPTION_METHODS.get(number, ()):
            return number
        if target in EXTRA_EXCEPTION_ALIASES.get(number, ()):
            return number
    return None


def meaningful_method(name: str) -> bool:
    if name in IGNORED_METHODS or name in BUILTIN_METHODS or name in KEYWORDS:
        return False
    if re.match(r"^(?:is|has|can)[A-Z]", name):
        return False
    return True


def scan_dialogs(infos: dict[str, FileInfo]):
    dialogs = 0
    issues: list[Finding] = []
    without_keyboard = 0
    for info in infos.values():
        for block in info.blocks:
            if block.type != "Dialog":
                continue
            dialogs += 1
            segment = info.text[block.open:block.close]
            masked = info.masked[block.open:block.close]
            ident_match = re.search(r"\bid\s*:\s*(\w+)", segment)
            identifier = ident_match.group(1) if ident_match else f"Dialog@{block.line}"
            has_policy = bool(re.search(r"\bclosePolicy\s*:", masked))
            has_escape = bool(
                re.search(
                    r"CloseOnEscape|Key_Escape|onEscapePressed|onRejected|"
                    r'sequence(?:s)?\s*:[^\n]*"Escape"',
                    segment,
                )
            )
            if has_policy and not has_escape:
                without_keyboard += 1
                issues.append(Finding(
                    info.name,
                    block.line,
                    "Dialog",
                    identifier,
                    "dialog has closePolicy without an Escape or rejection route",
                ))
    return dialogs, without_keyboard, issues


def analyze_sources(sources: dict[str, str],
                    exceptions: dict[int, ExceptionRow]) -> Analysis:
    infos = {name: build_info(name, text) for name, text in sorted(sources.items())}
    key_props: dict[str, list[str]] = {}
    for info in infos.values():
        for name, keys in parse_key_properties(info).items():
            key_props.setdefault(name, keys)

    functions = {name: parse_functions(info) for name, info in infos.items()}
    actions: list[Action] = []
    for info in infos.values():
        actions.extend(parse_actions(info, key_props))

    # Method-name coverage is deliberately file-local.  Only action codes and
    # palette dispatches are shared identifiers across files.
    keyboard_methods: dict[str, set[str]] = {name: set() for name in infos}
    keyboard_codes: set[str] = set()
    shortcuts = 0
    for info in infos.values():
        file_functions = functions.get(info.name, {})
        target = keyboard_methods.setdefault(info.name, set())
        for shortcut in iter_shortcuts(info, key_props):
            shortcuts += 1
            methods, codes = expand_route(
                shortcut.methods, shortcut.codes, file_functions
            )
            target |= methods
            keyboard_codes |= codes
        for handler in iter_key_handlers(info):
            methods, codes = expand_route(
                handler.methods, handler.codes, file_functions
            )
            target |= methods
            keyboard_codes |= codes

    actions_by_code: dict[str, Action] = {}
    for action in actions:
        actions_by_code.setdefault(action.code, action)
    palette_available = bool(
        (actions_by_code.get("palette") and actions_by_code["palette"].keys)
        or "palette" in keyboard_codes
    )

    entries: list[Entry] = []
    for info in infos.values():
        entries.extend(parse_entries(info))

    reachable_actions: set[str] = set()
    for code, action in actions_by_code.items():
        if action.keys or palette_available or code in keyboard_codes:
            reachable_actions.add(code)
            methods, codes = expand_route(
                method_names(action.run), extract_codes(action.run),
                functions.get(action.file, {})
            )
            keyboard_methods.setdefault(action.file, set()).update(methods)
            keyboard_codes |= codes

    findings: list[Finding] = []
    exception_gaps: list[tuple[Finding, int]] = []
    standard_controls: list[tuple[Finding, str]] = []
    counts: Counter = Counter()

    for entry in entries:
        status = entry.standard_status
        if status == "proven":
            counts["standard-control"] += 1
            continue
        if status == "inactive":
            counts["ui-only"] += 1
            continue

        local_methods = keyboard_methods.get(entry.file, set())
        meaningful = False
        uncovered: list[Finding] = []
        for code in sorted(entry.codes):
            meaningful = True
            if code in reachable_actions:
                action = actions_by_code.get(code)
                if action is not None and action.keys:
                    counts["shortcut-route"] += 1
                elif action is not None and palette_available:
                    counts["palette-route"] += 1
                else:
                    counts["key-handler-route"] += 1
                continue
            exception = exception_for(code, exceptions)
            if exception is not None:
                counts["exception-gap"] += 1
                exception_gaps.append((
                    Finding(entry.file, entry.line, entry.handler, code,
                            f"known §13 gap #{exception}: "
                            f"{exceptions[exception].action}"),
                    exception,
                ))
                continue
            uncovered.append(Finding(
                entry.file, entry.line, entry.handler, code,
                "registered/menu action has no keyboard route",
            ))
        for method in sorted(entry.methods):
            if not meaningful_method(method):
                continue
            meaningful = True
            if method in local_methods:
                counts["keyboard-route"] += 1
                continue
            if entry.in_dialog and method in DIALOG_STANDARD_METHODS:
                counts["dialog-keys"] += 1
                continue
            exception = exception_for(method, exceptions)
            if exception is not None:
                counts["exception-gap"] += 1
                exception_gaps.append((
                    Finding(entry.file, entry.line, entry.handler, method,
                            f"known §13 gap #{exception}: "
                            f"{exceptions[exception].action}"),
                    exception,
                ))
                continue
            detail = "no declared keyboard route in the same file"
            if status == "focus-gap":
                detail += f"; {entry.standard_detail}"
            uncovered.append(Finding(
                entry.file, entry.line, entry.handler, method, detail,
            ))

        if not meaningful:
            if status == "conditional":
                counts["standard-control-unverified"] += 1
                standard_controls.append((
                    Finding(entry.file, entry.line, entry.handler,
                            f"<{entry.block_type}>", entry.standard_detail),
                    entry.standard_detail,
                ))
            elif status == "focus-gap":
                counts["uncovered"] += 1
                findings.append(Finding(
                    entry.file, entry.line, entry.handler,
                    f"<{entry.block_type}>",
                    f"standard control is not keyboard focusable: "
                    f"{entry.standard_detail}",
                ))
            elif entry.handler in CONTROL_CHANGES:
                counts["uncovered"] += 1
                findings.append(Finding(
                    entry.file, entry.line, entry.handler, f"<{entry.block_type}>",
                    "control effect requires a keyboard witness",
                ))
            else:
                counts["ui-only"] += 1
            continue

        if status == "conditional" and uncovered:
            counts["standard-control-unverified"] += len(uncovered)
            for finding in uncovered:
                standard_controls.append((
                    finding,
                    "STANDARD_CONTROL unverified: " + entry.standard_detail,
                ))
            continue

        for finding in uncovered:
            counts["uncovered"] += 1
            findings.append(finding)

    dialogs, dialog_without_keyboard, dialog_issues = scan_dialogs(infos)
    counts["dialogs"] = dialogs
    counts["dialogs-without-keyboard"] = dialog_without_keyboard
    return Analysis(
        entries=len(entries),
        findings=findings,
        exception_gaps=exception_gaps,
        standard_controls=standard_controls,
        counts=counts,
        dialogs=dialogs,
        dialog_issues=dialog_issues,
        shortcuts=shortcuts,
        actions=len(actions_by_code),
    )


GOOD_FIXTURE = """\
import QtQuick
Item {
    id: root
    function wipeEverything() {}
    MouseArea { onClicked: root.wipeEverything() }
    Shortcut {
        sequences: ["Ctrl+Shift+W"]
        onActivated: root.wipeEverything()
    }
}
"""

BAD_FIXTURE = """\
import QtQuick
Item {
    id: root
    function wipeEverything() {}
    MouseArea { onClicked: root.wipeEverything() }
}
"""

PALETTE_FIXTURE = """\
import QtQuick
Item {
    id: root
    component ActionRegistry: QtObject {
        readonly property var actions: [
            action("palette", "Palette", "search", ["Ctrl+K"], "", () => root.openPalette()),
            action("wipe", "Wipe", "delete", [], "", () => root.wipeEverything())
        ]
        function action(code, title, symbol, keys, reason, run) {
            return {code: code, keys: keys, run: run};
        }
    }
    function openPalette() {}
    function wipeEverything() {}
    MouseArea { onClicked: root.registry.dispatch("wipe") }
}
"""

PALETTE_BAD_FIXTURE = PALETTE_FIXTURE.replace('["Ctrl+K"]', '[]')

STANDARD_GOOD_FIXTURE = """\
import QtQuick
Item {
    id: root
    function wipe() {}
    Button { focusPolicy: Qt.StrongFocus; onClicked: root.wipe() }
}
"""

STANDARD_FOCUS_GAP_FIXTURE = """\
import QtQuick
Item {
    id: root
    function wipe() {}
    Button { focusPolicy: Qt.NoFocus; onClicked: root.wipe() }
}
"""

STANDARD_CONDITIONAL_FIXTURE = """\
import QtQuick
Item {
    id: root
    property bool ready: true
    function wipe() {}
    Button {
        focusPolicy: Qt.StrongFocus
        enabled: root.ready
        onClicked: root.wipe()
    }
}
"""


def run_self_tests(exceptions: dict[int, ExceptionRow]) -> list[str]:
    errors: list[str] = []
    controls = build_info("Controls.qml", """
Item {
    Choice { onActivated: owner.selectPreset() }
    Toggle { onToggled: owner.setMode() }
    Counter { onValueModified: owner.setNumber() }
    Basic.ComboBox { onActivated: owner.selectFilter() }
    Shortcut { onActivated: owner.onlyKeyboard() }
    Controls.Shortcut { onActivated: owner.aliasOnly() }
    Timer { onTriggered: owner.poll() }
    // Toggle { onToggled: owner.fake() }
}
""")
    observed = Counter(entry.handler for entry in parse_entries(controls))
    if len(exceptions) != EXPECTED_EXCEPTIONS:
        errors.append(
            f"§13 exception inventory: expected {EXPECTED_EXCEPTIONS}, "
            f"found {len(exceptions)}"
        )
    if sorted(exceptions) != sorted(EXCEPTION_METHODS):
        errors.append(
            "§13 exception numbers differ from the reviewed audit mapping: "
            f"missing={sorted(set(EXCEPTION_METHODS) - set(exceptions))} "
            f"extra={sorted(set(exceptions) - set(EXCEPTION_METHODS))}"
        )

    def check(name: str, condition: bool, detail: str) -> None:
        print(f"SELF-TEST {name}: {'PASS' if condition else 'FAIL'} ({detail})")
        if not condition:
            errors.append(f"{name}: {detail}")

    check("control-handlers", observed == Counter(onActivated=2, onToggled=1, onValueModified=1),
          str(observed))
    assignment = analyze_sources({"Only.qml": "Toggle { onToggled: root.flag = checked }"}, exceptions)
    check("control-assignment", len(assignment.findings) == 1, str(assignment.findings))
    good = analyze_sources({"Good.qml": GOOD_FIXTURE}, exceptions)
    bad = analyze_sources({"Bad.qml": BAD_FIXTURE}, exceptions)
    good_uncovered = {(item.handler, item.target) for item in good.findings}
    bad_uncovered = {(item.handler, item.target) for item in bad.findings}
    check(
        "positive-fragment",
        not good.findings and not good.exception_gaps
        and not good.standard_controls and not good.dialog_issues,
        f"uncovered={len(good.findings)}",
    )
    check(
        "negative-fragment",
        not good.findings
        and any(target == "wipeEverything" for _, target in bad_uncovered)
        and bad_uncovered != good_uncovered,
        f"uncovered={sorted(bad_uncovered)}",
    )

    palette = analyze_sources({"Palette.qml": PALETTE_FIXTURE}, exceptions)
    palette_bad = analyze_sources({"BadPalette.qml": PALETTE_BAD_FIXTURE},
                                  exceptions)
    palette_bad_targets = {item.target for item in palette_bad.findings}
    check(
        "palette-fragment",
        not palette.findings and not palette.exception_gaps
        and any(target == "wipe" for target in palette_bad_targets)
        and len(palette_bad_targets) > 0,
        f"negative_uncovered={sorted(palette_bad_targets)}",
    )

    standard_good = analyze_sources({"StandardGood.qml": STANDARD_GOOD_FIXTURE},
                                    exceptions)
    standard_focus = analyze_sources(
        {"StandardFocusGap.qml": STANDARD_FOCUS_GAP_FIXTURE}, exceptions
    )
    standard_conditional = analyze_sources(
        {"StandardConditional.qml": STANDARD_CONDITIONAL_FIXTURE}, exceptions
    )
    focus_targets = {item.target for item in standard_focus.findings}
    conditional_targets = {
        item[0].target for item in standard_conditional.standard_controls
    }
    check(
        "standard-control-fragment",
        not standard_good.findings
        and standard_good.counts.get("standard-control", 0) == 1
        and "wipe" in focus_targets
        and "wipe" in conditional_targets
        and not standard_conditional.findings,
        f"focus_gap={sorted(focus_targets)} "
        f"conditional={sorted(conditional_targets)}",
    )

    exception_failures: list[str] = []
    exception_gap_count = 0
    for number in sorted(exceptions):
        patterns = EXCEPTION_METHODS.get(number, ())
        if not patterns:
            exception_failures.append(f"#{number} missing pattern")
            continue
        token = patterns[0]
        source = (
            "import QtQuick\nItem {\n    id: root\n"
            f"    MouseArea {{ onClicked: root.{token}() }}\n}}\n"
        )
        result = analyze_sources({f"Exception{number}.qml": source}, exceptions)
        gaps = {item[0].target for item in result.exception_gaps}
        if (token not in gaps or result.findings
                or result.counts.get("keyboard-route", 0) != 0):
            exception_failures.append(
                f"#{number} {token}: gaps={sorted(gaps)} "
                f"uncovered={sorted(item.target for item in result.findings)}"
            )
        else:
            exception_gap_count += 1
    check(
        f"exceptions-{EXPECTED_EXCEPTIONS}-gap",
        not exception_failures and exception_gap_count == EXPECTED_EXCEPTIONS,
        f"gap={exception_gap_count}/{EXPECTED_EXCEPTIONS}"
        + (f"; failures={exception_failures}" if exception_failures else ""),
    )
    return errors


def format_report(analysis: Analysis, qml_count: int,
                  exceptions: dict[int, ExceptionRow],
                  root: Path) -> None:
    print(f"QML_FILES scanned={qml_count} expected={EXPECTED_QML_FILES}")
    print(
        "ACTIONS "
        f"entries={analysis.entries} "
        f"shortcuts={analysis.shortcuts} "
        f"registry={analysis.actions} "
        f"standard_control_proven={analysis.counts.get('standard-control', 0)} "
        f"standard_control_unverified="
        f"{analysis.counts.get('standard-control-unverified', 0)} "
        f"keyboard_routes={analysis.counts.get('keyboard-route', 0)} "
        f"shortcut_routes={analysis.counts.get('shortcut-route', 0)} "
        f"palette_routes={analysis.counts.get('palette-route', 0)} "
        f"key_handler_routes={analysis.counts.get('key-handler-route', 0)} "
        f"dialog_routes={analysis.counts.get('dialog-keys', 0)} "
        f"ui_only={analysis.counts.get('ui-only', 0)} "
        f"exceptions_loaded={len(exceptions)} "
        f"exception_gaps={len(analysis.exception_gaps)} "
        f"uncovered={len(analysis.findings)}"
    )
    print(
        "DIALOGS "
        f"total={analysis.dialogs} "
        f"without_keyboard_dismissal={len(analysis.dialog_issues)}"
    )
    print(
        "STANDARD_CONTROL "
        f"proven={analysis.counts.get('standard-control', 0)} "
        f"unverified={len(analysis.standard_controls)}"
    )
    for finding, number in sorted(
        analysis.exception_gaps,
        key=lambda pair: (pair[0].file, pair[0].line, pair[0].handler,
                          pair[0].target, pair[1]),
    ):
        print(
            f"GAP EXCEPTION #{number} {finding.file}:{finding.line} "
            f"{finding.handler} target={finding.target} [{finding.detail}]"
        )
    for finding, detail in sorted(
        analysis.standard_controls,
        key=lambda pair: (pair[0].file, pair[0].line, pair[0].handler,
                          pair[0].target, pair[1]),
    ):
        print(
            f"STANDARD_CONTROL {finding.file}:{finding.line} "
            f"{finding.handler} target={finding.target} ({detail})"
        )
    for issue in sorted(
        analysis.dialog_issues,
        key=lambda item: (item.file, item.line, item.target),
    ):
        print(
            f"UNCOVERED {issue.file}:{issue.line} {issue.handler} "
            f"target={issue.target} ({issue.detail})"
        )
    for finding in sorted(
        analysis.findings,
        key=lambda item: (item.file, item.line, item.handler, item.target),
    ):
        print(
            f"UNCOVERED {finding.file}:{finding.line} {finding.handler} "
            f"target={finding.target} ({finding.detail})"
        )
    print(
        "SUMMARY REQ-KBD-001/REQ-KBD-131 static equivalence: "
        f"files={qml_count} entries={analysis.entries} "
        f"uncovered={len(analysis.findings) + len(analysis.dialog_issues)} "
        f"exception_gaps={len(analysis.exception_gaps)} "
        f"standard_control_unverified={len(analysis.standard_controls)} "
        f"total_gaps="
        f"{len(analysis.findings) + len(analysis.dialog_issues) + len(analysis.exception_gaps) + len(analysis.standard_controls)}"
    )
    print("VERDICT REQ-KBD-001/REQ-KBD-131: NOT PROVEN "
          "(static report only; runtime acceptance is still required)")


def load_sources(root: Path) -> dict[str, str]:
    directory = root / QML_DIR
    if not directory.is_dir():
        raise FileNotFoundError(f"missing QML directory: {directory}")
    sources: dict[str, str] = {}
    for path in sorted(directory.rglob("*.qml")):
        try:
            sources[str(path.relative_to(root))] = path.read_text(encoding="utf-8")
        except (OSError, UnicodeDecodeError) as error:
            raise OSError(f"cannot read {path}: {error}") from error
    if len(sources) < EXPECTED_QML_FILES:
        raise FileNotFoundError(
            f"incomplete QML inventory: {len(sources)} < {EXPECTED_QML_FILES}"
        )
    return sources


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--root",
        type=Path,
        default=Path(__file__).resolve().parents[2],
        help="checkout root to audit (default: repository containing this script)",
    )
    parser.add_argument(
        "--self-test",
        action="store_true",
        help="run only the embedded positive/negative self-tests",
    )
    args = parser.parse_args(argv)
    root = args.root.resolve()
    try:
        exceptions = parse_exceptions(root / EXCEPTIONS_FILE)
    except (OSError, ValueError) as error:
        print(f"FAIL §13 exception list: {error}", file=sys.stderr)
        return 2

    self_test_errors = run_self_tests(exceptions)
    if args.self_test:
        return 1 if self_test_errors else 0

    try:
        sources = load_sources(root)
    except OSError as error:
        print(f"FAIL QML inventory: {error}", file=sys.stderr)
        return 2

    analysis = analyze_sources(sources, exceptions)
    format_report(analysis, len(sources), exceptions, root)
    failed = bool(
        self_test_errors or analysis.findings or analysis.dialog_issues
        or analysis.exception_gaps or analysis.standard_controls
    )
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
