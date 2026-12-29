#!/usr/bin/env python3
"""Independent acceptance for the governance block (REQ-ENG-038).

Checks the real Rust, Qt/QML, C++ and translation catalog sources:
  * production error messages are English (no Cyrillic in thiserror templates or
    error-constructor/macro literals);
  * Qt/QML user-visible error strings are not raw Russian (QML sources are
    English/localized through qsTr; production Qt Rust/C++ error literals are
    Cyrillic-free);
  * move_entry's own error templates are English;
  * Rust error codes are routed through the message catalog (codes -> message()
    -> hics_message -> Qt translate -> en/ru catalogs).

Nothing is built or executed, no files are written.  ``--root`` may point at
another checkout.

Usage:  python3 -B qa/governance/eng_038.py [--root DIR] [--skip-self-test]
Exit:   0 every check passed, 1 at least one FAIL/GAP, 2 bad arguments.
"""
from __future__ import annotations

import argparse
import re
import sys
import xml.etree.ElementTree as ET
from pathlib import Path

IDS = ("REQ-ENG-038",)

CYRILLIC = re.compile(
    "[\u0400-\u052f\u1c80-\u1c8f\u2de0-\u2dff\ua640-\ua69f]"
)

ERROR_CALL_NAMES = {
    "Err", "context", "with_context", "denied", "error", "fail", "failed",
    "failure", "invalid", "not_found", "refused", "unsupported",
}

MOVE_ENTRY_TEMPLATES = (
    "target has no parent directory",
    "source identity unavailable: {from}",
    "source size unavailable; free space not checked",
    "destination filesystem is read-only",
    "destination free space too small: need {required} bytes, available {}",
    "copy verification failed: source changed, source left in place",
    "move directory across filesystems",
    "move special file",
)

REQUIRED_CATALOG_SOURCES = (
    "The immutable flag prevents removing this object.",
    "The destination folder is not valid.",
    "The move is incomplete: %1",
    "The move was refused: %1",
    "An unexpected problem occurred (%1). Please report it.",
)


class Report:
    def __init__(self) -> None:
        self.lines: list[tuple[str, str, str, str]] = []
        self.failures = 0
        self.passes = 0

    def pass_(self, rid: str, name: str, detail: str) -> None:
        self.passes += 1
        self.lines.append(("PASS", rid, name, detail))

    def fail(self, rid: str, name: str, detail: str) -> None:
        self.failures += 1
        self.lines.append(("FAIL", rid, name, detail))

    def check(self, rid: str, name: str, ok: bool, pass_detail: str,
              fail_detail: str) -> bool:
        if ok:
            self.pass_(rid, name, pass_detail)
        else:
            self.fail(rid, name, fail_detail)
        return ok

    def emit(self) -> int:
        for status, rid, name, detail in self.lines:
            print(f"{status} {rid} {name}: {detail}", flush=True)
        print(
            f"SUMMARY governance: {self.passes} PASS, {self.failures} FAIL/GAP; "
            f"{len(IDS)} ids covered",
            flush=True,
        )
        return 1 if self.failures else 0


def read_text(path: Path) -> str:
    try:
        return path.read_text(encoding="utf-8")
    except (OSError, UnicodeDecodeError):
        return ""


def has_cyrillic(text: str) -> bool:
    if CYRILLIC.search(text):
        return True
    for match in re.finditer(r"\\u\{([0-9a-fA-F]{1,6})\}", text):
        code = int(match.group(1), 16)
        if (0x0400 <= code <= 0x052F or 0x1C80 <= code <= 0x1C8F
                or 0x2DE0 <= code <= 0x2DFF or 0xA640 <= code <= 0xA69F):
            return True
    return False


def line_of(text: str, position: int) -> int:
    return text.count("\n", 0, position) + 1


def _skip_quoted(text: str, start: int, quote: str) -> int:
    """Return the index just past a quoted literal starting at ``start``."""
    i, n = start + 1, len(text)
    while i < n:
        if text[i] == "\\":
            i += 2
            continue
        if text[i] == quote:
            return i + 1
        i += 1
    return n


def rust_char_literal_end(text: str, start: int) -> int | None:
    i, n = start, len(text)
    if i + 1 >= n:
        return None
    if text[i + 1] == "\\":
        j = i + 2
        if j < n and text[j] == "u" and j + 1 < n and text[j + 1] == "{":
            end = text.find("}", j + 2)
            if end >= 0 and end + 1 < n and text[end + 1] == "'":
                return end + 2
            return None
        if j + 1 < n and text[j + 1] == "'":
            return j + 2
        return None
    if i + 2 < n and text[i + 2] == "'":
        return i + 3
    return None


def rust_raw_string_at(text: str, i: int) -> tuple[int, int, int] | None:
    """Return (content_start, content_end, next_index) for a Rust raw string."""
    n = len(text)
    if i > 0 and (text[i - 1].isalnum() or text[i - 1] == "_"):
        return None
    j = i
    if text.startswith("br", i):
        j = i + 2
    elif text[i] == "r":
        j = i + 1
    else:
        return None
    hashes = 0
    while j < n and text[j] == "#":
        hashes += 1
        j += 1
    if j >= n or text[j] != '"':
        return None
    start = j + 1
    delimiter = '"' + "#" * hashes
    end = text.find(delimiter, start)
    if end < 0:
        return start, n, n
    return start, end, end + len(delimiter)


def cpp_raw_string_at(text: str, i: int) -> tuple[int, int, int] | None:
    """Return (content_start, content_end, next_index) for a C++ R\"...\" literal."""
    n = len(text)
    if not text.startswith('R"', i):
        return None
    if i > 0 and (text[i - 1].isalnum() or text[i - 1] == "_"):
        return None
    j = i + 2
    delimiter = []
    while j < n and text[j] not in '("\n\r':
        delimiter.append(text[j])
        j += 1
    if j >= n or text[j] != "(":
        return None
    start = j + 1
    close = ")" + "".join(delimiter) + '"'
    end = text.find(close, start)
    if end < 0:
        return start, n, n
    return start, end, end + len(close)


def strip_rust_comments(text: str) -> str:
    """Blank // and nested /* */ comments while preserving positions and strings."""
    chars = list(text)
    i, n = 0, len(text)
    while i < n:
        if text.startswith("//", i):
            j = text.find("\n", i)
            if j < 0:
                j = n
            for k in range(i, j):
                if chars[k] not in "\n\r":
                    chars[k] = " "
            i = j
            continue
        if text.startswith("/*", i):
            depth, j = 1, i + 2
            while j < n and depth:
                if text.startswith("/*", j):
                    depth += 1
                    j += 2
                elif text.startswith("*/", j):
                    depth -= 1
                    j += 2
                else:
                    j += 1
            for k in range(i, j):
                if chars[k] not in "\n\r":
                    chars[k] = " "
            i = j
            continue
        raw = rust_raw_string_at(text, i)
        if raw:
            i = raw[2]
            continue
        if text[i] == '"':
            i = _skip_quoted(text, i, '"')
            continue
        if text[i] == "'":
            end = rust_char_literal_end(text, i)
            i = end if end else i + 1
            continue
        i += 1
    return "".join(chars)


def strip_c_like_comments(text: str) -> str:
    """Blank C/C++/QML comments while preserving positions and strings."""
    chars = list(text)
    i, n = 0, len(text)
    while i < n:
        if text.startswith("//", i):
            j = text.find("\n", i)
            if j < 0:
                j = n
            for k in range(i, j):
                if chars[k] not in "\n\r":
                    chars[k] = " "
            i = j
            continue
        if text.startswith("/*", i):
            j = text.find("*/", i + 2)
            j = n if j < 0 else j + 2
            for k in range(i, j):
                if chars[k] not in "\n\r":
                    chars[k] = " "
            i = j
            continue
        raw = cpp_raw_string_at(text, i)
        if raw:
            i = raw[2]
            continue
        if text[i] == '"':
            i = _skip_quoted(text, i, '"')
            continue
        if text[i] == "`":
            i = _skip_quoted(text, i, "`")
            continue
        if text[i] == "'":
            if i > 0 and (text[i - 1].isalnum() or text[i - 1] == "_"):
                i += 1
                continue
            i = _skip_quoted(text, i, "'")
            continue
        i += 1
    return "".join(chars)


def find_matching_delimiter(text: str, open_index: int,
                            single_string: bool = False) -> int:
    pairs = {"(": ")", "[": "]", "{": "}"}
    if open_index < 0 or open_index >= len(text):
        return -1
    open_ch = text[open_index]
    close_ch = pairs.get(open_ch)
    if close_ch is None:
        return -1
    depth, i, n = 0, open_index, len(text)
    while i < n:
        if text.startswith("//", i):
            j = text.find("\n", i)
            i = n if j < 0 else j + 1
            continue
        if text.startswith("/*", i):
            j = text.find("*/", i + 2)
            i = n if j < 0 else j + 2
            continue
        raw = rust_raw_string_at(text, i)
        if raw:
            i = raw[2]
            continue
        c = text[i]
        if c == '"':
            i = _skip_quoted(text, i, '"')
            continue
        if c == "`":
            i = _skip_quoted(text, i, "`")
            continue
        if c == "'":
            if single_string:
                i = _skip_quoted(text, i, "'")
            else:
                end = rust_char_literal_end(text, i)
                if end:
                    i = end
                else:
                    i += 1
            continue
        if c == open_ch:
            depth += 1
        elif c == close_ch:
            depth -= 1
            if depth == 0:
                return i
        i += 1
    return -1


def strip_test_modules(text: str) -> str:
    pattern = re.compile(
        r"#\[cfg\(test\)\]\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+\w+\s*\{"
    )
    while True:
        match = pattern.search(text)
        if not match:
            break
        open_index = text.find("{", match.start())
        close = find_matching_delimiter(text, open_index)
        if close < 0:
            break
        block = text[match.start():close + 1]
        blank = "".join("\n" if ch == "\n" else " " for ch in block)
        text = text[:match.start()] + blank + text[close + 1:]
    return text


TEST_ATTRIBUTE = re.compile(
    r"#\[\s*(?:[A-Za-z_]\w*::)*test(?:\s*\([^]]*\))?\s*\]"
)


def strip_test_functions(text: str) -> str:
    """Blank #[test]/#[tokio::test] function bodies outside cfg(test) modules."""
    out: list[str] = []
    last, i, n = 0, 0, len(text)
    while i < n:
        if text.startswith("//", i):
            j = text.find("\n", i)
            i = n if j < 0 else j + 1
            continue
        if text.startswith("/*", i):
            j = text.find("*/", i + 2)
            i = n if j < 0 else j + 2
            continue
        raw = rust_raw_string_at(text, i)
        if raw:
            i = raw[2]
            continue
        if text[i] == '"':
            i = _skip_quoted(text, i, '"')
            continue
        if text[i] == "'":
            end = rust_char_literal_end(text, i)
            i = end if end else i + 1
            continue
        if text.startswith("#[", i):
            close = find_matching_delimiter(text, i + 1)
            if close > i:
                attribute = text[i:close + 1]
                if TEST_ATTRIBUTE.fullmatch(attribute):
                    fn_match = re.search(
                        r"\b(?:async\s+)?fn\s+[A-Za-z_]\w*", text[close + 1:]
                    )
                    if fn_match:
                        signature_end = close + 1 + fn_match.end()
                        brace = text.find("{", signature_end)
                        if brace >= 0:
                            end = find_matching_delimiter(text, brace)
                            if end > brace:
                                block = text[i:end + 1]
                                out.append(text[last:i])
                                out.append("".join(
                                    "\n" if ch == "\n" else " " for ch in block
                                ))
                                last = end + 1
                                i = end + 1
                                continue
                i = close + 1
                continue
        i += 1
    out.append(text[last:])
    return "".join(out)


def production_rust(text: str) -> str:
    return strip_test_modules(
        strip_test_functions(strip_rust_comments(text))
    )


def rust_literals(text: str) -> list[tuple[int, str]]:
    literals: list[tuple[int, str]] = []
    i, n = 0, len(text)
    while i < n:
        if text.startswith("//", i):
            j = text.find("\n", i)
            i = n if j < 0 else j + 1
            continue
        if text.startswith("/*", i):
            j = text.find("*/", i + 2)
            i = n if j < 0 else j + 2
            continue
        raw = rust_raw_string_at(text, i)
        if raw:
            start, end, next_i = raw
            literals.append((i, text[start:end]))
            i = next_i
            continue
        c = text[i]
        if c == '"':
            start = i
            j = i + 1
            while j < n:
                if text[j] == "\\":
                    j += 2
                    continue
                if text[j] == '"':
                    j += 1
                    break
                j += 1
            content = text[start + 1:j - 1] if j > start + 1 and text[j - 1] == '"' else text[start + 1:j]
            literals.append((start, content))
            i = j
            continue
        if c == "'":
            end = rust_char_literal_end(text, i)
            i = end if end else i + 1
            continue
        i += 1
    return literals


def c_like_literals(text: str) -> list[tuple[int, str]]:
    literals: list[tuple[int, str]] = []
    i, n = 0, len(text)
    while i < n:
        if text.startswith("//", i):
            j = text.find("\n", i)
            i = n if j < 0 else j + 1
            continue
        if text.startswith("/*", i):
            j = text.find("*/", i + 2)
            i = n if j < 0 else j + 2
            continue
        raw = cpp_raw_string_at(text, i)
        if raw:
            start, end, next_i = raw
            literals.append((i, text[start:end]))
            i = next_i
            continue
        c = text[i]
        if c in ('"', "'", "`"):
            if c == "'" and i > 0 and (text[i - 1].isalnum() or text[i - 1] in "_'"):
                i += 1
                continue
            start = i
            j = i + 1
            while j < n:
                if text[j] == "\\":
                    j += 2
                    continue
                if text[j] == c:
                    j += 1
                    break
                j += 1
            content = text[start + 1:j - 1] if j > start + 1 and text[j - 1] == c else text[start + 1:j]
            literals.append((start, content))
            i = j
            continue
        i += 1
    return literals


def production_rust_files(root: Path) -> list[Path]:
    files: list[Path] = []
    base = root / "crates"
    if not base.is_dir():
        return files
    for path in sorted(base.rglob("*.rs")):
        rel = path.relative_to(root)
        if "tests" in rel.parts or "examples" in rel.parts:
            continue
        if path.name.endswith("_tests.rs") or path.name.endswith("_test.rs"):
            continue
        if path.name == "tests.rs":
            continue
        files.append(path)
    return files


# ---------------------------------------------------------------------------
# Rust production error messages
# ---------------------------------------------------------------------------

def rust_error_sites(text: str) -> tuple[int, list[tuple[int, str]]]:
    """Extract error templates/call literals from comment/test-stripped Rust."""
    ranges: list[tuple[int, int]] = []
    attribute_count = 0
    for match in re.finditer(r"#\[\s*error\s*\(", text):
        attribute_count += 1
        open_index = text.find("(", match.start())
        close = find_matching_delimiter(text, open_index)
        if close > open_index:
            ranges.append((open_index, close))
    for match in re.finditer(r"(?<![\w!])((?:[A-Za-z_]\w*::)*[A-Za-z_]\w*)\s*\(", text):
        callee = match.group(1)
        last = callee.split("::")[-1]
        if "Error::" in callee or last in ERROR_CALL_NAMES:
            open_index = text.find("(", match.start())
            close = find_matching_delimiter(text, open_index)
            if close > open_index:
                ranges.append((open_index, close))
    for match in re.finditer(r"\b(?:anyhow|bail)\s*!\s*\(", text):
        open_index = text.find("(", match.start())
        close = find_matching_delimiter(text, open_index)
        if close > open_index:
            ranges.append((open_index, close))
    selected: list[tuple[int, str]] = []
    seen: set[int] = set()
    for position, content in rust_literals(text):
        for start, end in ranges:
            if start <= position <= end:
                if position not in seen:
                    seen.add(position)
                    selected.append((position, content))
                break
    return attribute_count, selected


def check_rust_error_messages(root: Path, report: Report) -> None:
    findings: list[str] = []
    attributes = 0
    literals = 0
    files = production_rust_files(root)
    for path in files:
        text = production_rust(read_text(path))
        attr_count, sites = rust_error_sites(text)
        attributes += attr_count
        for position, content in sites:
            literals += 1
            if has_cyrillic(content):
                rel = str(path.relative_to(root))
                findings.append(
                    f"{rel}:{line_of(text, position)}: {content[:100]!r}"
                )
    ok = (
        not findings
        and len(files) >= 10
        and attributes >= 30
        and literals >= 40
    )
    report.check(
        "REQ-ENG-038", "rust-production-error-messages-english",
        ok,
        f"checked {len(files)} production Rust files: {attributes} #[error] "
        f"templates and {literals} error-constructor/macro/error-context literals "
        f"in thiserror attributes, VfsError/io::Error/etc., Err(...), anyhow!/bail!, "
        f"invalid/unsupported/refused helpers and error context calls contain no Cyrillic",
        f"production Rust error message language check failed: files={len(files)} "
        f"attributes={attributes} literals={literals} findings={findings[:10]}",
    )


# ---------------------------------------------------------------------------
# move_entry English templates
# ---------------------------------------------------------------------------

def check_move_entry_templates(root: Path, report: Report) -> None:
    rel = "crates/hics-fm-backend-local/src/move_entry.rs"
    text = production_rust(read_text(root / rel))
    literals = rust_literals(text)
    contents = [content for _position, content in literals]
    cyrillic = [
        content for content in contents if has_cyrillic(content)
    ]
    missing = [template for template in MOVE_ENTRY_TEMPLATES
               if template not in contents]
    test_text = read_text(root / "crates/hics-fm-backend-local/tests/move.rs")
    test_asserts = "destination free space too small" in test_text
    ok = not cyrillic and not missing and len(contents) >= len(MOVE_ENTRY_TEMPLATES)
    report.check(
        "REQ-ENG-038", "move-entry-error-templates-english",
        ok,
        f"{rel} has {len(contents)} production string literals, all Cyrillic-free, "
        f"and keeps the English templates for missing parent, source identity/size, "
        f"read-only destination, free-space shortfall, post-copy source change, "
        f"cross-filesystem directory and special-file refusals"
        f"{'; move.rs asserts the English free-space text' if test_asserts else ''}",
        f"move_entry template evidence incomplete: cyrillic={cyrillic} "
        f"missing={missing} total_literals={len(contents)} test_assert={test_asserts}",
    )


# ---------------------------------------------------------------------------
# Qt/QML raw Russian UI errors
# ---------------------------------------------------------------------------

def cpp_translation_literals(text: str) -> list[tuple[int, str]]:
    stripped = strip_c_like_comments(text)
    literals = c_like_literals(stripped)
    ranges: list[tuple[int, int]] = []
    for match in re.finditer(
            r"\b(?:tr|trn|qsTr|QT_TRANSLATE_NOOP|QT_TRANSLATE_N_NOOP|translate)\s*\(",
            stripped):
        open_index = stripped.find("(", match.start())
        close = find_matching_delimiter(stripped, open_index)
        if close > open_index:
            ranges.append((open_index, close))
    return [
        (position, content) for position, content in literals
        if any(start <= position <= end for start, end in ranges)
    ]


def cpp_translation_cyrillic(text: str) -> list[tuple[int, str]]:
    return [
        (position, content) for position, content in cpp_translation_literals(text)
        if has_cyrillic(content)
    ]


def qml_literal_cyrillic(text: str) -> list[tuple[int, str]]:
    stripped = strip_c_like_comments(text)
    return [(position, content) for position, content in c_like_literals(stripped)
            if has_cyrillic(content)]


# Only these complete statements contain non-message Cyrillic data. Keep
# checking both files, every translation call and any changed literal.
_CPP_DATA = {
    "folder_model_shim.cpp":
        r'static_assert(compactLeaf("\u2068я\u2069", "file:///я", 15).empty());',
    "font_preview.h":
        'const QString second = QStringLiteral("Съешь ещё этих мягких булок");',
}


def raw_cpp_cyrillic(filename: str, stripped: str) -> list[tuple[int, str]]:
    findings = []
    for pos, content in c_like_literals(stripped):
        if not has_cyrillic(content):
            continue
        start = stripped.rfind("\n", 0, pos) + 1
        end = stripped.find("\n", pos)
        statement = stripped[start:end if end >= 0 else None].strip()
        if statement != _CPP_DATA.get(filename):
            findings.append((pos, content))
    return findings


def check_qt_qml_no_raw_russian(root: Path, report: Report) -> None:
    findings: list[str] = []
    qml_count = 0
    qml_files = sorted((root / "qml" / "Hics" / "Files").rglob("*.qml"))
    for path in qml_files:
        text = read_text(path)
        stripped = strip_c_like_comments(text)
        literals = c_like_literals(stripped)
        qml_count += len(literals)
        for position, content in literals:
            if has_cyrillic(content):
                findings.append(
                    f"{path.relative_to(root)}:{line_of(text, position)}: {content[:80]!r}"
                )
    qt_rust_count = 0
    qt_src = root / "crates" / "hics-fm-qt" / "src"
    qt_files = [path for path in production_rust_files(root)
                if qt_src in path.parents]
    for path in qt_files:
        text = production_rust(read_text(path))
        literals = rust_literals(text)
        qt_rust_count += len(literals)
        for position, content in literals:
            if has_cyrillic(content):
                findings.append(
                    f"{path.relative_to(root)}:{line_of(text, position)}: {content[:80]!r}"
                )
    cpp_dir = root / "crates" / "hics-fm-qt" / "cpp"
    cpp_tr_count = 0
    seen_findings: set[str] = set()
    cpp_files = []
    if cpp_dir.is_dir():
        cpp_files = sorted(list(cpp_dir.glob("*.cpp")) + list(cpp_dir.glob("*.h")))
    for path in cpp_files:
        if path.name.startswith("smoke_"):
            continue
        raw = read_text(path)
        stripped = strip_c_like_comments(raw)
        for position, content in cpp_translation_literals(raw):
            cpp_tr_count += 1
            if has_cyrillic(content):
                item = f"{path.relative_to(root)}:{line_of(raw, position)}: {content[:80]!r}"
                if item not in seen_findings:
                    seen_findings.add(item)
                    findings.append(item)
        if path.name in {"application.cpp", "format.cpp"}:
            continue
        for position, content in raw_cpp_cyrillic(path.name, stripped):
            item = f"{path.relative_to(root)}:{line_of(raw, position)}: {content[:80]!r}"
            if item not in seen_findings:
                seen_findings.add(item)
                findings.append(item)
    quick = read_text(root / "qml" / "Hics" / "Files" / "QuickView.qml")
    gallery = read_text(root / "qml" / "Hics" / "Files" / "GalleryView.qml")
    columns = read_text(root / "qml" / "Hics" / "Files" / "ColumnsView.qml")
    preview = read_text(root / "crates" / "hics-fm-qt" / "src" / "preview.rs")
    preview_routing = (
        "function errorText(code)" in quick
        and "preview.errorCode" in quick
        and "qsTr(" in quick
        and "function errorText" in gallery
        and "preview.errorCode" in gallery
        and "qsTr(" in gallery
        and "function previewErrorText(code)" in columns
        and "filePreview.errorCode" in columns
        and "qsTr(" in columns
        and 'set_error_code(QString::from("invalid_uri"))' in preview
        and "set_error_code(QString::from(code))" in preview
    )
    ok = (
        not findings
        and qml_count >= 100
        and qt_rust_count >= 100
        and cpp_tr_count >= 20
        and preview_routing
    )
    report.check(
        "REQ-ENG-038", "qt-qml-no-raw-russian-errors",
        ok,
        f"scanned {len(qml_files)} QML files ({qml_count} literals), "
        f"{len(qt_files)} production Qt Rust files ({qt_rust_count} literals) and "
        f"{len(cpp_files)} Qt C++ files ({cpp_tr_count} tr()/translate literals): no "
        f"Cyrillic literal text in QML/Qt production error paths; preview errors are "
        f"identifiers routed through QuickView/GalleryView/ColumnsView qsTr() mappings "
        f"and preview.rs sets only ASCII error codes",
        f"Qt/QML raw Russian error check failed: qml_literals={qml_count} "
        f"qt_rust_literals={qt_rust_count} cpp_translation_literals={cpp_tr_count} "
        f"preview_routing={preview_routing} findings={findings[:10]}",
    )


# ---------------------------------------------------------------------------
# Message catalog routing
# ---------------------------------------------------------------------------

def hics_catalog(path: Path) -> dict[str, tuple[str, dict]] | None:
    try:
        root = ET.fromstring(read_text(path))
    except ET.ParseError:
        return None
    for context in root.findall("context"):
        name = context.find("name")
        if name is not None and (name.text or "") == "hics":
            messages: dict[str, tuple[str, dict]] = {}
            for message in context.findall("message"):
                source = message.find("source")
                translation = message.find("translation")
                if source is None:
                    continue
                text = "".join(source.itertext())
                translated = ""
                attributes: dict = {}
                if translation is not None:
                    translated = "".join(translation.itertext())
                    attributes = dict(translation.attrib)
                messages[text] = (translated, attributes)
            return messages
    return None


def move_routes_ok(messages: str) -> bool:
    """Check each key against its own translated template and diagnostic."""
    for key, source in (("move_partial", "The move is incomplete: %1"),
                        ("move_refused", "The move was refused: %1")):
        condition = (r'\bif\s*\(\s*key\s*==\s*QLatin1String\("' + key + r'"\)\s*\)')
        if len(re.findall(condition, messages)) != 1:
            return False
        expected = 'return tr("' + source + '").arg(parts.value(0));'
        if not re.search(condition + r'\s*\{\s*' + re.escape(expected) + r'\s*\}', messages):
            return False
    return True


def check_message_catalog_routing(root: Path, report: Report) -> None:
    model_path = root / "crates" / "hics-fm-qt" / "src" / "model.rs"
    model = strip_rust_comments(read_text(model_path))
    codes: dict[str, str] = {}
    module = re.search(
        r'(?m)^\s*#\[path\s*=\s*"model/codes\.rs"\]\s*pub\(crate\)\s+mod\s+codes\s*;',
        model)
    codes_path = model_path.parent / "model" / "codes.rs"
    block = strip_rust_comments(read_text(codes_path)) if module and codes_path.is_file() else ""
    declarations = re.findall(r'pub\(crate\)\s+const\b', block)
    for name, value in re.findall(
            r'pub\(crate\)\s+const\s+([A-Z][A-Z0-9_]*)\s*:\s*&str\s*=\s*"([^"]*)"\s*;',
            block):
        codes[name] = value
    code_values = list(codes.values())
    codes_ok = (
        len(codes) == len(declarations) >= 40
        and len(set(code_values)) == len(code_values)
        and all(re.fullmatch(r"[a-z0-9_.-]+", value) for value in code_values)
        and not any(has_cyrillic(value) for value in code_values)
    )
    message_fn = re.search(
        r"pub\(crate\)\s+fn\s+message\s*\(code:\s*&str,\s*arguments:\s*&\[&str\]\)\s*->\s*QString\s*\{",
        model)
    message_fn_ok = False
    if message_fn:
        open_index = model.find("{", message_fn.start())
        close = find_matching_delimiter(model, open_index)
        body = model[open_index:close + 1] if close > open_index else ""
        message_fn_ok = all(token in body for token in (
            "arguments.join", "hics_message", "QString::from(code)", "QString::from(&joined)",
        ))
    bridge_ok = bool(re.search(
        r"fn\s+hics_message\s*\(code:\s*&QString,\s*arguments:\s*&QString\)\s*->\s*QString\s*;",
        model))
    messages_path = root / "crates" / "hics-fm-qt" / "cpp" / "messages.cpp"
    messages = read_text(messages_path)
    messages = strip_c_like_comments(messages)
    message_literals = c_like_literals(messages)
    cyrillic_messages = [
        (position, content) for position, content in message_literals
        if has_cyrillic(content)
    ]
    context_ok = (
        'constexpr char kContext[] = "hics";' in messages
        and "QCoreApplication::translate(kContext, source)" in messages
    )
    fallback_ok = (
        'return tr("An unexpected problem occurred (%1). Please report it.").arg(key);'
        in messages
    )
    handler_keys: set[str] = set()
    for match in re.finditer(
            r'\{\s*"([a-z0-9_.-]+)"\s*,\s*QT_TRANSLATE_NOOP', messages):
        handler_keys.add(match.group(1))
    for match in re.finditer(r'key\s*==\s*QLatin1String\("([^"]+)"\)', messages):
        handler_keys.add(match.group(1))
    missing_codes = sorted(set(code_values) - handler_keys)
    move_ok = move_routes_ok(messages)

    en = hics_catalog(root / "i18n" / "hics-files_en.ts")
    ru = hics_catalog(root / "i18n" / "hics-files_ru.ts")
    catalog_ok = False
    catalog_missing: list[str] = []
    if en is not None and ru is not None:
        for source_text in REQUIRED_CATALOG_SOURCES:
            if source_text not in en or not en[source_text][0]:
                catalog_missing.append(f"en:{source_text}")
            if source_text not in ru or not ru[source_text][0]:
                catalog_missing.append(f"ru:{source_text}")
            elif not has_cyrillic(ru[source_text][0]):
                catalog_missing.append(f"ru-not-localized:{source_text}")
        catalog_ok = (
            not catalog_missing
            and len(en) >= 40
            and len(ru) >= 40
        )
    else:
        catalog_missing.append("hics context missing in en or ru catalog")

    ok = (
        codes_ok
        and message_fn_ok
        and bridge_ok
        and context_ok
        and fallback_ok
        and not cyrillic_messages
        and move_ok
        and not missing_codes
        and catalog_ok
        and len(message_literals) >= 40
    )
    report.check(
        "REQ-ENG-038", "error-codes-routed-through-message-catalog",
        ok,
        f"{len(codes)} stable ASCII error codes in model/codes.rs route through message() "
        f"and hics_message(QString code, arguments); messages.cpp has "
        f"{len(message_literals)} English source literals and {len(handler_keys)} code "
        f"handlers, every code constant has a handler, Qt translates under context "
        f"'hics' with a translatable unexpected-problem fallback, and en/ru catalogs "
        f"carry the required hics sources with Cyrillic Russian translations",
        f"message catalog routing incomplete: codes={len(codes)} codes_ok={codes_ok} "
        f"message_fn={message_fn_ok} bridge={bridge_ok} context={context_ok} "
        f"fallback={fallback_ok} message_literals={len(message_literals)} "
        f"cyrillic_in_cpp={cyrillic_messages[:5]} missing_codes={missing_codes[:10]} "
        f"move_routes={move_ok} catalog_missing={catalog_missing[:10]}",
    )


# ---------------------------------------------------------------------------
# Self-test negative controls
# ---------------------------------------------------------------------------

def self_tests(report: Report) -> None:
    good_rust = (
        '#[error("i/o error")]\n'
        'fn f() { let _ = VfsError::InvalidInput("bad input".into()); }\n'
        '#[test]\nfn t() { let _ = "ошибка"; }\n'
        '#[tokio::test]\nasync fn tokio_t() { let _ = "нет доступа"; }\n'
        '#[cfg(test)] mod tests { #[test] fn u() { let _ = "ошибка"; } }\n'
    )
    bad_rust = (
        '#[error("ошибка ввода")]\n'
        'fn f() { let _ = VfsError::InvalidInput("нет доступа".into()); }\n'
    )
    good_text = production_rust(good_rust)
    bad_text = production_rust(bad_rust)
    _attrs_good, good_sites = rust_error_sites(good_text)
    _attrs_bad, bad_sites = rust_error_sites(bad_text)
    good_cyr = [c for _p, c in good_sites if has_cyrillic(c)]
    bad_cyr = [c for _p, c in bad_sites if has_cyrillic(c)]
    escaped_cyrillic = has_cyrillic("\\u{41e}")
    report.check(
        "SELF-TEST", "rust-error-english-oracle",
        not good_cyr and len(bad_cyr) == 2 and escaped_cyrillic,
        "an English #[error]/InvalidInput pair with Cyrillic solely in top-level "
        "#[test]/#[tokio::test] functions or a cfg(test) module passes; Cyrillic in "
        "both production error sites is rejected, and a Unicode escape is recognized "
        "as Cyrillic",
        f"good={good_cyr} bad={bad_cyr} escape={escaped_cyrillic}",
    )
    good_qml = 'Text { text: qsTr("Could not open") }'
    bad_qml = 'Text { text: "Не удалось открыть" }'
    report.check(
        "SELF-TEST", "qml-raw-russian-oracle",
        not qml_literal_cyrillic(good_qml) and bool(qml_literal_cyrillic(bad_qml)),
        "qsTr English QML passes; a raw Cyrillic QML string is rejected",
        f"good={qml_literal_cyrillic(good_qml)} bad={qml_literal_cyrillic(bad_qml)}",
    )
    routes = (
        'if (key == QLatin1String("move_partial")) { return tr("The move is incomplete: %1").arg(parts.value(0)); }'
        'if (key == QLatin1String("move_refused")) { return tr("The move was refused: %1").arg(parts.value(0)); }'
    )
    swapped = routes.replace("move_partial", "temp").replace("move_refused", "move_partial").replace("temp", "move_refused")
    route_controls = move_routes_ok(routes) and not any(move_routes_ok(mutant) for mutant in (
        swapped, routes + routes, routes.replace("value(0)", "value(1)", 1),
        routes.replace("tr(", "QStringLiteral(", 1),
    ))
    good_cpp = 'QString a = tr("Could not open");'
    bad_cpp = 'QString a = tr("Не удалось открыть");'
    good_cpp_literals = cpp_translation_literals(good_cpp)
    bad_cpp_literals = cpp_translation_literals(bad_cpp)
    report.check(
        "SELF-TEST", "qt-translation-oracle",
        len(good_cpp_literals) == 1
        and len(bad_cpp_literals) == 1
        and not cpp_translation_cyrillic(good_cpp)
        and bool(cpp_translation_cyrillic(bad_cpp)) and route_controls,
        "an English tr() source is counted and passes; Russian source inside tr() is "
        "counted and rejected",
        f"good={cpp_translation_cyrillic(good_cpp)} bad={cpp_translation_cyrillic(bad_cpp)} "
        f"move_controls={route_controls} good_count={len(good_cpp_literals)} bad_count={len(bad_cpp_literals)}",
    )


def run(root: Path, report: Report, run_self_test: bool) -> None:
    check_rust_error_messages(root, report)
    check_move_entry_templates(root, report)
    check_qt_qml_no_raw_russian(root, report)
    check_message_catalog_routing(root, report)
    if run_self_test:
        self_tests(report)


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parents[2])
    parser.add_argument("--skip-self-test", action="store_true")
    args = parser.parse_args(argv)
    root = args.root.resolve()
    if not (root / "crates").is_dir():
        print(f"not a hics-files checkout: {root}", file=sys.stderr)
        return 2
    report = Report()
    run(root, report, not args.skip_self_test)
    return report.emit()


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
