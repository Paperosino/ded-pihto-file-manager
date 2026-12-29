#!/usr/bin/env python3
"""Independent acceptance for bounded text preview (REQ-THM-044).

The oracle reads the real Rust/C++ sources, QML preview views, Qt translation
catalogs and the existing regression tests.  It does not build, import or
mutate the product.  Comments and Rust ``#[cfg(test)]`` modules are removed
before production checks, so a comment or a test cannot supply a missing
production branch.  Negative controls deliberately break the sources in
memory and require the same oracle to reject them.  ``--skip-self-test``
disables only those in-memory mutations.

Usage:  python3 -B qa/text-preview/acceptance.py [--root DIR] [--skip-self-test]
Exit:   0 every check passed, 1 at least one FAIL/GAP, 2 bad arguments.
"""
from __future__ import annotations

import argparse
import re
import sys
import xml.etree.ElementTree as ET
from pathlib import Path

IDS = ("REQ-THM-044",)

DECODE = "crates/hics-fm-qt/cpp/preview_decode.cpp"
PREVIEW = "crates/hics-fm-qt/src/preview.rs"

TEXT_LIMIT_PHRASE = "Only the first 64 KiB or 40 lines are shown."
RU_TEXT_LIMIT_PHRASE = "Показаны только первые 64 КиБ или 40 строк."

QML_VIEWS = {
    "qml/Hics/Files/QuickView.qml":
        'visible: !quickView.directory && !preview.busy && preview.truncated && !quickView.imageFailed',
    "qml/Hics/Files/GalleryView.qml":
        'visible: preview.kind === "text" && preview.truncated',
    "qml/Hics/Files/ColumnsView.qml":
        'visible: filePreview.kind === "text" && filePreview.truncated',
}
QML_TEXT_AREAS = {
    "qml/Hics/Files/QuickView.qml": "quickViewText",
    "qml/Hics/Files/GalleryView.qml": "galleryText",
    "qml/Hics/Files/ColumnsView.qml": "columnsPreviewText",
}
CATALOGS = {
    "i18n/hics-files_en.ts": ("en_US", TEXT_LIMIT_PHRASE),
    "i18n/hics-files_ru.ts": ("ru_RU", RU_TEXT_LIMIT_PHRASE),
    "i18n/hics-files_qps-ploc.ts": ("qps-ploc", None),
}
CATALOG_CONTEXTS = ("ColumnsView", "GalleryView", "QuickView")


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
            f"SUMMARY text-preview: {self.passes} PASS, "
            f"{self.failures} FAIL/GAP; {len(IDS)} ids covered",
            flush=True,
        )
        return 1 if self.failures else 0


def read_text(path: Path) -> str:
    try:
        return path.read_text(encoding="utf-8")
    except (OSError, UnicodeDecodeError):
        return ""


def squash(text: str) -> str:
    return re.sub(r"\s+", " ", text).strip()


def strip_comments(text: str) -> str:
    """Remove line and nested block comments, preserving string literals."""
    out: list[str] = []
    i, n = 0, len(text)
    while i < n:
        if text.startswith("//", i):
            j = text.find("\n", i)
            if j < 0:
                break
            out.append("\n")
            i = j + 1
            continue
        if text.startswith("/*", i):
            depth, i = 1, i + 2
            while i < n and depth:
                if text.startswith("/*", i):
                    depth += 1
                    i += 2
                elif text.startswith("*/", i):
                    depth -= 1
                    i += 2
                else:
                    i += 1
            out.append(" ")
            continue
        c = text[i]
        if c == '"':
            out.append(c)
            i += 1
            while i < n:
                ch = text[i]
                out.append(ch)
                i += 1
                if ch == "\\" and i < n:
                    out.append(text[i])
                    i += 1
                elif ch == '"':
                    break
            continue
        if c == "'":
            if i + 1 < n and text[i + 1] == "\\" and i + 3 < n and text[i + 3] == "'":
                out.append(text[i:i + 4])
                i += 4
                continue
            if i + 2 < n and text[i + 2] == "'":
                out.append(text[i:i + 3])
                i += 3
                continue
        out.append(c)
        i += 1
    return "".join(out)


def find_matching_brace(text: str, open_index: int) -> int:
    depth = 0
    i, n = open_index, len(text)
    state = ""
    while i < n:
        c = text[i]
        if state == "line":
            if c == "\n":
                state = ""
            i += 1
            continue
        if state == "block":
            if text.startswith("*/", i):
                state = ""
                i += 2
                continue
            i += 1
            continue
        if state == '"':
            if c == "\\":
                i += 2
                continue
            if c == '"':
                state = ""
            i += 1
            continue
        if text.startswith("//", i):
            state = "line"
            i += 2
            continue
        if text.startswith("/*", i):
            state = "block"
            i += 2
            continue
        if c == '"':
            state = '"'
            i += 1
            continue
        if c == "'":
            if i + 1 < n and text[i + 1] == "\\" and i + 3 < n and text[i + 3] == "'":
                i += 4
                continue
            if i + 2 < n and text[i + 2] == "'":
                i += 3
                continue
            i += 1
            continue
        if c == "{":
            depth += 1
        elif c == "}":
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
        close = find_matching_brace(text, match.end() - 1)
        if close < 0:
            break
        text = text[:match.start()] + text[close + 1:]
    return text


def production_rust(text: str) -> str:
    return strip_test_modules(strip_comments(text))


def production_cpp(text: str) -> str:
    return strip_comments(text)


def fn_bodies(text: str, name: str) -> list[str]:
    bodies: list[str] = []
    for match in re.finditer(r"\bfn\s+" + re.escape(name) + r"\s*\(", text):
        brace = text.find("{", match.end())
        semi = text.find(";", match.end())
        if brace < 0 or (0 <= semi < brace):
            continue
        close = find_matching_brace(text, brace)
        if close > brace:
            bodies.append(text[brace:close + 1])
    return bodies


def fn_body(text: str, name: str) -> str:
    return "\n".join(fn_bodies(text, name))


def cpp_text_body(text: str) -> str:
    match = re.search(
        r"\bint\s+text\s*\(\s*QFile\s*&\s*input\s*,\s*qint64\s+size\s*\)\s*\{",
        text,
    )
    if not match:
        return ""
    open_brace = match.end() - 1
    close = find_matching_brace(text, open_brace)
    if close <= open_brace:
        return ""
    return text[open_brace:close + 1]


def block_from_marker(text: str, marker: str) -> str:
    start = text.find(marker)
    if start < 0:
        return ""
    brace = text.find("{", start + len(marker))
    if brace < 0:
        return ""
    close = find_matching_brace(text, brace)
    if close < 0:
        return ""
    return text[start:close + 1]


def missing(text: str, tokens: tuple[str, ...]) -> list[str]:
    return [token for token in tokens if token not in text]


def test_body(raw: str, name: str, tokens: tuple[str, ...],
              problems: list[str]) -> None:
    body = squash(fn_body(strip_comments(raw), name))
    if not body:
        problems.append(f"regression test {name} not found")
        return
    problems.extend(
        f"{name} missing {token!r}" for token in missing(body, tokens)
    )


# ---------------------------------------------------------------------------
# Production and regression-test checks
# ---------------------------------------------------------------------------

def helper_limits_problems(decode: str) -> list[str]:
    problems: list[str] = []
    bounded_constants = (
        (r"\bconstexpr\s+qint64\s+maxText\s*=\s*64\s*\*\s*1024\s*;",
         "helper maxText must be exactly 64 * 1024 bytes"),
        (r"\bconstexpr\s+int\s+maxLines\s*=\s*40\s*;",
         "helper maxLines must be exactly 40"),
    )
    for pattern, detail in bounded_constants:
        if not re.search(pattern, decode):
            problems.append(detail)

    body = squash(block_from_marker(decode, "bool decodeText(") + cpp_text_body(decode))
    if "!decodeText(input, size, decoded, truncated, code)" not in body:
        problems.append("text() must invoke decodeText()")
    if not body:
        problems.append("helper text() function not found")
        return problems
    problems.extend("helper text() missing " + item for item in missing(
        body,
        (
            "const auto count = std::min(size, maxText);",
            "if (count == 0) return true;",
            "auto* mapped = input.map(0, count);",
            'if (!mapped) { code = "read_failed"; return false; }',
            "QByteArray bytes(reinterpret_cast<const char*>(mapped), qsizetype(count));",
            "input.unmap(mapped);",
            "truncated = size > count;",
            "int lines = 0;",
            r"""if (bytes[i] == '\0') { code = "unsupported"; return false; }""",
            r"""if (bytes[i] == '\n' && ++lines == maxLines) {""",
            "truncated = truncated || i + 1 < bytes.size();",
            "bytes.truncate(i + 1);",
            "break;",
        ),
    ))
    maps = re.findall(r"input\.map\(([^)]*)\)", body)
    if not maps or any("count" not in arguments for arguments in maps):
        problems.append(
            f"helper maps something other than the bounded count: {maps!r}"
        )
    if "input.map(0, size)" in body or "input.map(0, before.st_size)" in body:
        problems.append("helper maps the full source size")
    return problems


def forced_wrap_problems(decode: str) -> list[str]:
    problems: list[str] = []
    body = squash(cpp_text_body(decode))
    if not body:
        problems.append("helper text() function not found")
        return problems
    problems.extend("rendered-text state missing " + item
                    for item in missing(
        body,
        (
            "QString rendered;",
            "int rendered_lines = 1;",
            "int column = 0;",
            "bool cut = false;",
            "for (auto c : decoded) {",
        ),
    ))
    loop = block_from_marker(cpp_text_body(decode), "for (auto c : decoded)")
    if not loop:
        problems.append("decoded-text render loop not found")
        return problems
    loop_clean = squash(loop)
    problems.extend("200-column render loop missing " + item
                    for item in missing(
        loop_clean,
        (
            r"if (c == '\n') {",
            r"rendered += '\n';",
            "++rendered_lines;",
            "column = 0;",
            "} else {",
            "if (column >= 200) {",
            "if (rendered_lines >= maxLines) { cut = true; break; }",
            "rendered += c;",
            "++column;",
            "}",
        ),
    ))
    wrap = squash(block_from_marker(decode, "if (column >= 200)"))
    expected_wrap = (
        "if (column >= 200) { "
        "if (rendered_lines >= maxLines) { cut = true; break; } "
        r"rendered += '\n'; "
        "++rendered_lines; column = 0; }"
    )
    if wrap != expected_wrap:
        problems.append(
            "forced wrap block must check the maxLines cap before inserting "
            "a newline at column 200, then reset the column; "
            f"found {wrap!r}"
        )
    wrap_at = loop_clean.find("if (column >= 200)")
    append_at = loop_clean.find("rendered += c;")
    column_at = loop_clean.find("++column;")
    if not (0 <= wrap_at < append_at < column_at):
        problems.append(
            "forced wrap is not applied before appending the column character "
            f"(wrap={wrap_at}, append={append_at}, column={column_at})"
        )
    if loop_clean.count("rendered += '\\n';") != 2:
        problems.append(
            "render loop must emit a newline for input newlines and forced wraps"
        )
    return problems


def rendered_line_problems(decode: str) -> list[str]:
    problems: list[str] = []
    body = squash(cpp_text_body(decode))
    if not body:
        problems.append("helper text() function not found")
        return problems
    loop = block_from_marker(cpp_text_body(decode), "for (auto c : decoded)")
    if not loop:
        problems.append("decoded-text render loop not found")
        return problems
    loop_clean = squash(loop)
    cap = "if (rendered_lines >= maxLines) { cut = true; break; }"
    if loop_clean.count(cap) != 2:
        problems.append(
            "render loop must check the 40-row cap after a newline/forced wrap "
            f"and after every character; found {loop_clean.count(cap)} checks"
        )
    reply = (
        r'''return writeAll(QByteArray(truncated ? "T1\n" : "T0\n") '''
        r'''+ rendered.toUtf8()) ? 0 : 121;'''
    )
    problems.extend("rendered-line cut missing " + item
                    for item in missing(
        body,
        (
            "int rendered_lines = 1;",
            "bool cut = false;",
            "truncated = truncated || cut;",
            reply,
        ),
    ))
    loop_at = body.find("for (auto c : decoded)")
    cut_at = body.find("truncated = truncated || cut;")
    reply_at = body.find(reply)
    if not (0 <= loop_at < cut_at < reply_at):
        problems.append(
            "rendered-line cut is not merged into truncated before the reply "
            f"(loop={loop_at}, cut={cut_at}, reply={reply_at})"
        )
    return problems


def truncated_tail_problems(decode: str, preview_raw: str) -> list[str]:
    """A truncated preview must not end in a rendered newline.

    The helper starts with one displayed row and checks the 40-row cap before
    appending either an input newline or a forced-wrap newline.  The real
    helper regression test must also assert the observable no-trailing-newline
    contract and count rows without treating a line terminator as an extra
    blank row.
    """
    problems: list[str] = []
    if not re.search(r"\bint\s+rendered_lines\s*=\s*1\s*;", cpp_text_body(decode)):
        problems.append("renderer must start with one displayed row")
    guard = "if (rendered_lines >= maxLines) { cut = true; break; }"
    append = r"rendered += '\n';"
    for marker, label in (
        (r"if (c == '\n')", "input newline"),
        ("if (column >= 200)", "forced wrap"),
    ):
        branch = squash(block_from_marker(decode, marker))
        if not branch:
            problems.append(f"{label} branch not found")
            continue
        guard_at = branch.find(guard)
        append_at = branch.find(append)
        if guard_at < 0 or append_at < 0:
            problems.append(
                f"{label} branch lacks the 40-row guard or newline append"
            )
        elif guard_at > append_at:
            problems.append(
                f"{label} branch appends the newline before the 40-row cut"
            )
    test_body(preview_raw, "large_text_preview_is_bounded_and_fast", (
        r'''assert!(!text.ends_with(b"\n"), "truncated preview must not end with an empty line");''',
        '''let lines = text.iter().filter(|&&byte| byte == b'\\n').count() + 1;''',
        r'''assert!(lines <= 40, "large text preview must render at most 40 lines, got {lines}");''',
    ), problems)
    return problems


def truncation_problems(decode: str, preview: str,
                        preview_raw: str) -> list[str]:
    problems: list[str] = []
    body = squash(block_from_marker(decode, "bool decodeText(") + cpp_text_body(decode))
    if "!decodeText(input, size, decoded, truncated, code)" not in body:
        problems.append("text() must invoke decodeText()")
    if not body:
        problems.append("helper text() function not found")
    else:
        problems.extend("helper truncation protocol missing " + item
                        for item in missing(
            body,
            (
                "truncated = size > count;",
                "truncated = truncated || i + 1 < bytes.size();",
                r'''return writeAll(QByteArray(truncated ? "T1\n" : "T0\n") + rendered.toUtf8()) ? 0 : 121;''',
            ),
        ))

    parse = squash(fn_body(preview, "parse_reply"))
    if not parse:
        problems.append("parent parse_reply function not found")
    else:
        problems.extend("parent T1 handling missing " + item for item in missing(
            parse,
            (
                r'''if let [b'T', flag @ (b'0' | b'1'), b'\n', body @ ..] = bytes.as_slice() {''',
                "if body.len() > MAX_TEXT {",
                r"let truncated = *flag == b'1';",
                r'''let text = String::from_utf8(body.to_vec()).map_err(|_| "invalid_reply")?;''',
                "return Ok(Prepared::Text { text, truncated });",
            ),
        ))

    test_body(preview_raw, "protocol_checks_content_limits_and_never_loads_a_path", (
        r'''parse_reply(b"T0\nsecond file".to_vec())''',
        r'''Ok(Prepared::Text { text: "second file".into(), truncated: false })''',
        r'''parse_reply(b"T1\nline one\n".to_vec())''',
        r'''Ok(Prepared::Text { text: "line one\n".into(), truncated: true })''',
        r'''parse_reply([b"T0\n".as_slice(), &vec![b'x'; MAX_TEXT + 1]].concat()).is_err()''',
        '"preview exceeded MAX_TEXT"',
    ), problems)
    return problems


def utf8_boundary_problems(decode: str) -> list[str]:
    problems: list[str] = []
    block = block_from_marker(decode, "if (truncated)")
    if not block:
        problems.append("truncated UTF-8 boundary block not found")
    else:
        problems.extend("truncated UTF-8 boundary missing " + item
                        for item in missing(
            squash(block),
            (
                "const auto end = bytes.size();",
                "qsizetype start = end;",
                "while (start > 0 && (uchar(bytes[start - 1]) & 0xc0) == 0x80) --start;",
                "if (start > 0) {",
                "const auto lead = uchar(bytes[start - 1]);",
                "const int length = lead >= 0xf0 && lead <= 0xf4 ? 4 : lead >= 0xe0 && lead <= 0xef ? 3 : lead >= 0xc2 && lead <= 0xdf ? 2 : 1;",
                "if (length > end - (start - 1)) bytes.truncate(start - 1);",
            ),
        ))
    trim_at = decode.find("if (truncated) {")
    decoder_at = decode.find("QStringDecoder decoder(QStringDecoder::Utf8);")
    render_at = decode.find("QString rendered;")
    if not (0 <= trim_at < decoder_at < render_at):
        problems.append(
            "trailing incomplete UTF-8 codepoint is not trimmed before strict "
            "decoding and 200-column rendering "
            f"(trim={trim_at}, decoder={decoder_at}, render={render_at})"
        )
    problems.extend("UTF-8 decode path missing " + item for item in missing(
        squash(decode),
        (
            "QStringDecoder decoder(QStringDecoder::Utf8);",
            "decoded = decoder(bytes);",
            r'''if (decoder.hasError()) { decoded.clear(); code = "encoding_unsupported"; return false; }''',
            r'''return writeAll(QByteArray(truncated ? "T1\n" : "T0\n") + rendered.toUtf8()) ? 0 : 121;''',
        ),
    ))
    return problems


def parent_problems(preview: str, preview_raw: str) -> list[str]:
    problems: list[str] = []
    if not re.search(
        r"\bconst\s+MAX_TEXT\s*:\s*usize\s*=\s*64\s*\*\s*1024\s*;",
        preview,
    ):
        problems.append("parent MAX_TEXT must be exactly 64 * 1024 bytes")
    parse = squash(fn_body(preview, "parse_reply"))
    if not parse:
        problems.append("parent parse_reply function not found")
    else:
        problems.extend("parent protocol validation missing " + item
                        for item in missing(
            parse,
            (
                r'''if let [b'T', flag @ (b'0' | b'1'), b'\n', body @ ..] = bytes.as_slice() {''',
                "if body.len() > MAX_TEXT {",
                r"let truncated = *flag == b'1';",
                r'''let text = String::from_utf8(body.to_vec()).map_err(|_| "invalid_reply")?;''',
                "return Ok(Prepared::Text { text, truncated });",
            ),
        ))
    problems.extend("preview model publication missing " + item
                    for item in missing(
        squash(preview),
        (
            "Ok(Prepared::Text { text, truncated }) => {",
            "model.as_mut().set_text(QString::from(&text));",
            "model.as_mut().set_truncated(truncated);",
            'model.as_mut().set_kind(QString::from("text"));',
        ),
    ))
    test_body(preview_raw, "protocol_checks_content_limits_and_never_loads_a_path", (
        r'''parse_reply(b"T1\nline one\n".to_vec())''',
        "truncated: true",
        r'''parse_reply([b"T0\n".as_slice(), &vec![b'x'; MAX_TEXT + 1]].concat()).is_err()''',
        '"preview exceeded MAX_TEXT"',
        'parse_reply(b"T0\\n\\xff".to_vec()).is_err()',
    ), problems)
    return problems


def signature_problems(decode: str) -> list[str]:
    problems: list[str] = []
    head_marker = "const QByteArray head = input.peek(16);"
    head_at = decode.find(head_marker)
    format_at = decode.find("if (format.isEmpty())")
    reader_at = decode.find("QImageReader reader(&input);")
    set_format_at = decode.find("reader.setFormat(format);")
    if head_at < 0:
        problems.append("bounded 16-byte raster signature peek not found")
    if format_at < 0:
        problems.append("empty-format text dispatch not found")
    if reader_at < 0:
        problems.append("input QImageReader construction not found")
    if set_format_at < 0:
        problems.append("QImageReader explicit format selection not found")
    if not (0 <= head_at < format_at < reader_at < set_format_at):
        problems.append(
            "raster signature sniffing is not ordered before QImageReader "
            f"(head={head_at}, dispatch={format_at}, reader={reader_at}, "
            f"setFormat={set_format_at})"
        )
    if decode.count("QImageReader reader(&input);") != 1:
        problems.append("input is passed to QImageReader more than once or not at all")
    if "setFileName" in decode:
        problems.append("helper loads a pathname through QImageReader")
    problems.extend("raster signature sniffing missing " + item
                    for item in missing(
        squash(decode),
        (
            r'''if (head.startsWith("\x89PNG\r\n\x1a\n")) format = "png";''',
            r'''else if (head.startsWith("\xff\xd8\xff")) format = "jpeg";''',
            r'''else if (head.startsWith("GIF87a") || head.startsWith("GIF89a")) format = "gif";''',
            r'''else if (head.startsWith("BM")) format = "bmp";''',
            r'''else if (head.size() >= 12 && head.startsWith("RIFF") && head.mid(8, 4) == "WEBP") format = "webp";''',
            'if (!input.seek(0)) return error("read_failed");',
        ),
    ))
    if 0 <= head_at < format_at:
        sniff = decode[head_at:format_at]
        assignments = re.findall(r'format\s*=\s*"([^"]+)"', sniff)
        if assignments != ["png", "jpeg", "gif", "bmp", "webp", "avif"]:
            problems.append(
                "raster sniff must select only png/jpeg/gif/bmp/webp/avif, "
                f"found {assignments!r}"
            )
    if format_at >= 0 and reader_at >= 0 and format_at < reader_at:
        start = decode.find("{", format_at)
        if start >= 0:
            close = find_matching_brace(decode, start)
            if close > start:
                empty_block = squash(decode[format_at:close + 1])
                problems.extend("empty-format dispatch missing " + item
                                for item in missing(
                    empty_block,
                    (
                        'if (thumbnail) return error("unsupported");',
                        "return text(input, before.st_size);",
                    ),
                ))
                if "QImageReader" in empty_block or "reader." in empty_block:
                    problems.append("non-raster input reaches QImageReader")
    return problems


def qml_text_area_block(text: str, object_name: str) -> str:
    for match in re.finditer(r"\bTextArea\s*\{", text):
        brace = match.end() - 1
        close = find_matching_brace(text, brace)
        if close <= brace:
            continue
        block = text[match.start():close + 1]
        if f'objectName: "{object_name}"' in block:
            return block
    return ""


def balanced_from(text: str, open_index: int) -> str:
    """Return the balanced parenthesized group starting at open_index."""
    depth = 0
    for index in range(open_index, len(text)):
        char = text[index]
        if char == "(":
            depth += 1
        elif char == ")":
            depth -= 1
            if depth == 0:
                return text[open_index:index + 1]
    return ""


def qml_height_problems(qml: dict[str, str]) -> list[str]:
    """Every preview TextArea must clamp its height by real FontMetrics rows.

    The 40 visual rows must use the font metric's line height (FontMetrics
    height for the TextArea's own font, with an explicit Theme.fontNormal
    pixel size), the TextArea must bind ``height: implicitHeight`` so the
    clamp is actually applied, and no raw ``font.pixelSize * 1.5`` guess is
    allowed in place of the metric.
    """
    problems: list[str] = []
    lower_clamp = (
        "Math.max(Theme.touchTargetSize, "
        "contentHeight + topPadding + bottomPadding)"
    )
    for path, object_name in QML_TEXT_AREAS.items():
        clean = strip_comments(qml.get(path, ""))
        block = qml_text_area_block(clean, object_name)
        if not block:
            problems.append(f"{path}: TextArea {object_name!r} not found")
            continue
        squashed = squash(block)
        id_match = re.search(r"\bid\s*:\s*([A-Za-z_]\w*)", squashed)
        if not id_match:
            problems.append(f"{path}: {object_name} has no TextArea id")
            continue
        element_id = id_match.group(1)
        if not re.search(r"\bfont\.pixelSize\s*:\s*Theme\.fontNormal\b", squashed):
            problems.append(
                f"{path}: {object_name} must explicitly set "
                "font.pixelSize: Theme.fontNormal"
            )
        metrics: list[str] = []
        for inner in re.findall(r"FontMetrics\s*\{([^{}]*)\}", squashed):
            metric_id = re.search(r"\bid\s*:\s*([A-Za-z_]\w*)", inner)
            font_owner = re.search(r"\bfont\s*:\s*([A-Za-z_]\w*)\.font\b", inner)
            if not metric_id or not font_owner:
                continue
            if font_owner.group(1) == element_id:
                metrics.append(metric_id.group(1))
        if not metrics:
            problems.append(
                f"{path}: {object_name} needs FontMetrics with "
                f"font: {element_id}.font for the 40-row height clamp"
            )
        if not re.search(r"(?<![\w.])height\s*:\s*implicitHeight\b", squashed):
            problems.append(
                f"{path}: {object_name} must bind height: implicitHeight"
            )
        clamp_match = re.search(
            r"implicitHeight\s*:\s*Math\.min\s*\(", squashed
        )
        if not clamp_match:
            problems.append(
                f"{path}: {object_name} has no Math.min implicitHeight clamp"
            )
            continue
        height = balanced_from(squashed, clamp_match.end() - 1)
        if not height:
            problems.append(
                f"{path}: {object_name} implicitHeight clamp is malformed"
            )
            continue
        if lower_clamp not in height:
            problems.append(
                f"{path}: {object_name} clamp lacks the content-height lower bound"
            )
        if "font.pixelSize" in height:
            problems.append(
                f"{path}: {object_name} clamp guesses rows from font.pixelSize"
            )
        compact_height = re.sub(r"\s+", "", height)
        for metric in metrics:
            expected = (
                "(" + lower_clamp + ", Math.max(Theme.touchTargetSize, "
                f"40 * {metric}.height + topPadding + bottomPadding))"
            )
            if compact_height == re.sub(r"\s+", "", expected):
                break
        else:
            expected_hint = (
                "Math.min(" + lower_clamp + ", Math.max(Theme.touchTargetSize, "
                "40 * <FontMetrics>.height + topPadding + bottomPadding))"
            )
            if "font.pixelSize" not in height:
                problems.append(
                    f"{path}: {object_name} clamp must be {expected_hint!r} "
                    f"using its FontMetrics height {metrics!r}, found {height!r}"
                )
    return problems


def ui_problems(qml: dict[str, str], catalogs: dict[str, str]) -> list[str]:
    problems: list[str] = []
    phrase_call = f'qsTr("{TEXT_LIMIT_PHRASE}")'
    phrase_variant = re.compile(r"Only the first\s+\d+\s+KiB\s+or\s+\d+\s+lines are shown\.")

    for path, expected_visible in QML_VIEWS.items():
        clean = squash(strip_comments(qml.get(path, "")))
        if expected_visible not in clean:
            problems.append(f"{path}: missing visible truncated-text notice condition")
        if phrase_call not in clean:
            problems.append(f"{path}: missing exact 64 KiB / 40 lines notice")
        variants = phrase_variant.findall(clean)
        if any(variant != TEXT_LIMIT_PHRASE for variant in variants):
            problems.append(f"{path}: stale preview-limit wording: {variants!r}")

    known_contexts = set(CATALOG_CONTEXTS)
    for path, (language, expected_translation) in CATALOGS.items():
        raw = catalogs.get(path, "")
        try:
            root = ET.fromstring(raw)
        except ET.ParseError as error:
            problems.append(f"{path}: invalid translation catalog: {error}")
            continue
        if root.attrib.get("language") != language:
            problems.append(
                f"{path}: catalog language {root.attrib.get('language')!r}, "
                f"expected {language!r}"
            )
        for source in root.iter("source"):
            source_text = source.text or ""
            if phrase_variant.search(source_text) and source_text != TEXT_LIMIT_PHRASE:
                problems.append(f"{path}: stale source message {source_text!r}")
        found: dict[str, list[tuple[str, str]]] = {}
        for context in root.findall("context"):
            name = (context.findtext("name") or "").strip()
            for message in context.findall("message"):
                source_text = message.findtext("source") or ""
                if source_text != TEXT_LIMIT_PHRASE:
                    continue
                translation = message.find("translation")
                if translation is None:
                    text, kind = "", "missing"
                else:
                    text = translation.text or ""
                    kind = translation.attrib.get("type", "")
                found.setdefault(name, []).append((text, kind))
        extras = sorted(set(found) - known_contexts)
        if extras:
            problems.append(f"{path}: preview notice in unexpected contexts {extras!r}")
        for context_name in CATALOG_CONTEXTS:
            entries = found.get(context_name, [])
            if len(entries) != 1:
                problems.append(
                    f"{path}: context {context_name} has {len(entries)} "
                    "64 KiB / 40 lines messages, expected exactly one"
                )
                continue
            translation, kind = entries[0]
            label = f"{path}:{context_name}"
            if kind in ("unfinished", "obsolete", "vanished"):
                problems.append(f"{label}: translation state {kind!r}")
            if not translation.strip():
                problems.append(f"{label}: empty translation")
            elif expected_translation is not None:
                if translation != expected_translation:
                    problems.append(
                        f"{label}: translation {translation!r} != "
                        f"{expected_translation!r}"
                    )
            elif translation == TEXT_LIMIT_PHRASE or "64" not in translation or "40" not in translation:
                problems.append(
                    f"{label}: pseudo-localized translation lacks limits: "
                    f"{translation!r}"
                )
    return problems


def regression_test_problems(preview_raw: str) -> list[str]:
    problems: list[str] = []
    body = squash(fn_body(strip_comments(preview_raw),
                          "large_text_preview_is_bounded_and_fast"))
    if not body:
        problems.append("large_text_preview_is_bounded_and_fast regression test not found")
        return problems
    problems.extend("large text regression test missing " + item
                    for item in missing(
        body,
        (
            "for _ in 0..40 {",
            "prefix.extend(std::iter::repeat_n(b'x', 1000));",
            r"prefix.push(b'\n');",
            "prefix.resize(64 * 1024, b'a');",
            "file.set_len(500 * 1024 * 1024)?;",
            "let helper = helper_path().map_err(io::Error::other)?;",
            "let mut best = Duration::from_secs(10);",
            "for _ in 0..3 {",
            "let started = Instant::now();",
            "let output = run_helper_observed(",
            "best = best.min(started.elapsed());",
            r'''payload.strip_prefix(b"T1\n").ok_or("large text preview was not truncated")?''',
            "let (_, payload) = isolation_header(&output)?;",
            r'''assert!(!text.ends_with(b"\n"), "truncated preview must not end with an empty line");''',
            '''let lines = text.iter().filter(|&&byte| byte == b'\\n').count() + 1;''',
            r'''assert!(lines <= 40, "large text preview must render at most 40 lines, got {lines}");''',
            "best <= Duration::from_millis(200),",
            '"500 MiB text preview best of three took {best:?}, expected <= 200 ms"',
        ),
    ))
    loop_at = body.find("for _ in 0..3 {")
    start_at = body.find("let started = Instant::now();")
    run_at = body.find("let output = run_helper_observed(")
    elapsed_at = body.find("best = best.min(started.elapsed());")
    if not (0 <= loop_at < start_at < run_at < elapsed_at):
        problems.append(
            "best-of-three timing does not bracket the real helper call "
            f"(loop={loop_at}, start={start_at}, run={run_at}, elapsed={elapsed_at})"
        )
    return problems


# ---------------------------------------------------------------------------
# Negative controls: deliberately break sources in memory and require the same
# oracle functions to reject them.
# ---------------------------------------------------------------------------

def self_tests(root: Path, report: Report) -> None:
    decode_raw = read_text(root / DECODE)
    preview_raw = read_text(root / PREVIEW) + "\n" + read_text(root / Path(PREVIEW).parent / "preview_tests.rs")
    qml = {path: read_text(root / path) for path in QML_VIEWS}
    catalogs = {path: read_text(root / path) for path in CATALOGS}

    bad = decode_raw.replace(
        "constexpr qint64 maxText = 64 * 1024;",
        "constexpr qint64 maxText = 256 * 1024;",
        1,
    )
    found = helper_limits_problems(production_cpp(bad))
    report.check(
        "REQ-THM-044", "negative-control-max-text",
        bad != decode_raw and bool(found),
        "raising helper maxText above 64 KiB is rejected by the helper oracle",
        f"mutation={bad != decode_raw}; problems={found[:4]}",
    )

    bad = decode_raw.replace(
        "constexpr int maxLines = 40;",
        "constexpr int maxLines = 50;",
        1,
    )
    found = helper_limits_problems(production_cpp(bad))
    report.check(
        "REQ-THM-044", "negative-control-max-lines",
        bad != decode_raw and bool(found),
        "raising helper maxLines above 40 is rejected by the helper oracle",
        f"mutation={bad != decode_raw}; problems={found[:4]}",
    )

    bad = decode_raw.replace(
        "if (column >= 200) {",
        "if (column >= 400) {",
        1,
    )
    found = forced_wrap_problems(production_cpp(bad))
    report.check(
        "REQ-THM-044", "negative-control-forced-wrap",
        bad != decode_raw and bool(found),
        "raising the forced wrap column above 200 is rejected",
        f"mutation={bad != decode_raw}; problems={found[:4]}",
    )

    bad = decode_raw.replace("rendered_lines >= maxLines", "rendered_lines > maxLines")
    found = rendered_line_problems(production_cpp(bad))
    report.check(
        "REQ-THM-044", "negative-control-rendered-lines",
        bad != decode_raw and bool(found),
        "allowing a 41st rendered line is rejected",
        f"mutation={bad != decode_raw}; problems={found[:4]}",
    )

    bad = decode_raw.replace(
        "truncated = truncated || cut;",
        "truncated = truncated;",
        1,
    )
    found = rendered_line_problems(production_cpp(bad))
    report.check(
        "REQ-THM-044", "negative-control-rendered-cut",
        bad != decode_raw and bool(found),
        "dropping the rendered-row cut from the truncated flag is rejected",
        f"mutation={bad != decode_raw}; problems={found[:4]}",
    )

    bad = decode_raw.replace(
        'truncated ? "T1\\n" : "T0\\n"',
        '"T0\\n"',
        1,
    )
    found = truncation_problems(
        production_cpp(bad), production_rust(preview_raw), preview_raw
    )
    report.check(
        "REQ-THM-044", "negative-control-t1-truncation",
        bad != decode_raw and bool(found),
        "dropping the helper T1 truncated reply is rejected",
        f"mutation={bad != decode_raw}; problems={found[:4]}",
    )

    bad = decode_raw.replace("if (truncated) {", "if (false) {", 1)
    found = utf8_boundary_problems(production_cpp(bad))
    report.check(
        "REQ-THM-044", "negative-control-utf8-boundary",
        bad != decode_raw and bool(found),
        "disabling trailing-codepoint trimming is rejected by the UTF-8 boundary oracle",
        f"mutation={bad != decode_raw}; problems={found[:4]}",
    )

    bad = decode_raw.replace(
        'else if (head.startsWith("BM")) format = "bmp";',
        'else if (head.startsWith("XX")) format = "bmp";',
        1,
    )
    found = signature_problems(production_cpp(bad))
    report.check(
        "REQ-THM-044", "negative-control-raster-sniff",
        bad != decode_raw and bool(found),
        "removing a raster signature is rejected by the signature-sniffing oracle",
        f"mutation={bad != decode_raw}; problems={found[:4]}",
    )

    bad = preview_raw.replace(
        "const MAX_TEXT: usize = 64 * 1024;",
        "const MAX_TEXT: usize = 256 * 1024;",
        1,
    )
    found = parent_problems(production_rust(bad), bad)
    report.check(
        "REQ-THM-044", "negative-control-parent-max-text",
        bad != preview_raw and bool(found),
        "raising parent MAX_TEXT above 64 KiB is rejected",
        f"mutation={bad != preview_raw}; problems={found[:4]}",
    )

    bad_qml = dict(qml)
    bad_qml["qml/Hics/Files/QuickView.qml"] = bad_qml[
        "qml/Hics/Files/QuickView.qml"
    ].replace(
        TEXT_LIMIT_PHRASE,
        "Only the first 256 KiB or 5000 lines are shown.",
        1,
    )
    found = ui_problems(bad_qml, catalogs)
    report.check(
        "REQ-THM-044", "negative-control-ui-limit-string",
        bad_qml != qml and bool(found),
        "stale 256 KiB / 5000 lines QML notice is rejected",
        f"mutation={bad_qml != qml}; problems={found[:4]}",
    )

    bad_catalogs = dict(catalogs)
    bad_catalogs["i18n/hics-files_ru.ts"] = bad_catalogs[
        "i18n/hics-files_ru.ts"
    ].replace(
        RU_TEXT_LIMIT_PHRASE,
        "Показаны только первые 256 КиБ или 5000 строк.",
        1,
    )
    found = ui_problems(qml, bad_catalogs)
    report.check(
        "REQ-THM-044", "negative-control-catalog-limit-string",
        bad_catalogs != catalogs and bool(found),
        "stale Russian 256 КиБ / 5000 строк translation is rejected",
        f"mutation={bad_catalogs != catalogs}; problems={found[:4]}",
    )

    bad = preview_raw.replace(
        "file.set_len(500 * 1024 * 1024)?;",
        "file.set_len(50 * 1024 * 1024)?;",
        1,
    )
    found = regression_test_problems(bad)
    report.check(
        "REQ-THM-044", "negative-control-500mib-budget",
        bad != preview_raw and bool(found),
        "shrinking the large-file regression fixture to 50 MiB is rejected",
        f"mutation={bad != preview_raw}; problems={found[:4]}",
    )

    bad = decode_raw.replace(
        "if (c == '\\n') {\n"
        "            if (rendered_lines >= maxLines) { cut = true; break; }",
        "if (c == '\\n') {\n"
        "            rendered += '\\n';\n"
        "            if (rendered_lines >= maxLines) { cut = true; break; }",
        1,
    )
    found = truncated_tail_problems(production_cpp(bad), preview_raw)
    report.check(
        "REQ-THM-044", "negative-control-trailing-newline",
        bad != decode_raw and bool(found),
        "appending the input newline before the 40-row cut is rejected by the "
        "no-trailing-newline oracle",
        f"mutation={bad != decode_raw}; problems={found[:4]}",
    )

    bad = preview_raw.replace(
        'assert!(!text.ends_with(b"\\n"), "truncated preview must not end with an empty line");',
        'assert!(!text.is_empty(), "large text preview has output");',
        1,
    )
    found = truncated_tail_problems(production_cpp(decode_raw), bad)
    report.check(
        "REQ-THM-044", "negative-control-trailing-newline-test",
        bad != preview_raw and bool(found),
        "dropping the regression test's no-trailing-newline assertion is rejected",
        f"mutation={bad != preview_raw}; problems={found[:4]}",
    )

    bad_qml = dict(qml)
    bad_qml["qml/Hics/Files/QuickView.qml"] = bad_qml[
        "qml/Hics/Files/QuickView.qml"
    ].replace(
        "40 * quickMetrics.height",
        "40 * quickText.font.pixelSize * 1.5",
        1,
    )
    found = qml_height_problems(bad_qml)
    report.check(
        "REQ-THM-044", "negative-control-qml-font-metrics",
        bad_qml != qml and bool(found),
        "guessing 40 rows from font.pixelSize * 1.5 instead of FontMetrics "
        "height is rejected",
        f"mutation={bad_qml != qml}; problems={found[:4]}",
    )

    bad_qml = dict(qml)
    bad_qml["qml/Hics/Files/GalleryView.qml"] = bad_qml[
        "qml/Hics/Files/GalleryView.qml"
    ].replace(
        "font.pixelSize: Theme.fontNormal",
        "font.pixelSize: 13",
        1,
    )
    found = qml_height_problems(bad_qml)
    report.check(
        "REQ-THM-044", "negative-control-qml-theme-font",
        bad_qml != qml and bool(found),
        "a hardcoded preview font size without explicit Theme.fontNormal is "
        "rejected",
        f"mutation={bad_qml != qml}; problems={found[:4]}",
    )

    bad_qml = dict(qml)
    bad_qml["qml/Hics/Files/ColumnsView.qml"] = bad_qml[
        "qml/Hics/Files/ColumnsView.qml"
    ].replace(
        "height: implicitHeight",
        "height: 320",
        1,
    )
    found = qml_height_problems(bad_qml)
    report.check(
        "REQ-THM-044", "negative-control-qml-height-binding",
        bad_qml != qml and bool(found),
        "detaching the TextArea height from implicitHeight is rejected",
        f"mutation={bad_qml != qml}; problems={found[:4]}",
    )


def run(root: Path, report: Report, run_self_test: bool) -> None:
    decode_raw = read_text(root / DECODE)
    preview_raw = read_text(root / PREVIEW) + "\n" + read_text(root / Path(PREVIEW).parent / "preview_tests.rs")
    decode = production_cpp(decode_raw)
    preview = production_rust(preview_raw)
    qml = {path: read_text(root / path) for path in QML_VIEWS}
    catalogs = {path: read_text(root / path) for path in CATALOGS}

    problems = helper_limits_problems(decode)
    report.check(
        "REQ-THM-044", "helper-64kib-40-lines",
        not problems,
        "helper text() defines maxText=64*1024 and maxLines=40, maps only "
        "min(size,maxText), truncates at the 40th newline, and never maps the "
        "full source size",
        "; ".join(problems[:10]),
    )

    problems = forced_wrap_problems(decode)
    report.check(
        "REQ-THM-044", "forced-wrap-200-columns",
        not problems,
        "the helper renders decoded text character by character, inserts a "
        "forced newline when the column reaches 200, resets the column, and "
        "counts forced-wrap rows as rendered lines",
        "; ".join(problems[:10]),
    )

    problems = rendered_line_problems(decode)
    report.check(
        "REQ-THM-044", "rendered-40-line-cap",
        not problems,
        "the helper checks the maxLines=40 rendered-row cap after input "
        "newlines, forced wraps and every character, marks cut, merges it into "
        "truncated before the reply, and returns T1 with the rendered text",
        "; ".join(problems[:10]),
    )

    problems = truncation_problems(decode, preview, preview_raw)
    report.check(
        "REQ-THM-044", "truncated-t1-contract",
        not problems,
        "helper emits T1 when the byte limit, line limit or rendered-row cut "
        "leaves more content, parent accepts T0/T1, derives truncated from the "
        "T1 marker, rejects replies above MAX_TEXT and non-UTF-8, and protocol "
        "regression tests cover T0, T1 and MAX_TEXT+1",
        "; ".join(problems[:10]),
    )

    problems = utf8_boundary_problems(decode)
    report.check(
        "REQ-THM-044", "utf8-truncation-boundary",
        not problems,
        "when truncated, the helper trims only a trailing incomplete UTF-8 "
        "codepoint before strict QStringDecoder decoding and 200-column "
        "rendering, rejects invalid UTF-8 as encoding_unsupported, and emits "
        "decoded UTF-8 with T1/T0",
        "; ".join(problems[:10]),
    )

    problems = parent_problems(preview, preview_raw)
    report.check(
        "REQ-THM-044", "parent-64kib-and-ui-truncation",
        not problems,
        "parent MAX_TEXT is 64*1024, parse_reply bounds the text payload by "
        "MAX_TEXT and carries the T1 flag into Prepared::Text, the model "
        "publishes text/truncated/kind through the GUI-thread reply path, and "
        "protocol tests reject oversized and invalid-UTF-8 replies",
        "; ".join(problems[:10]),
    )

    problems = signature_problems(decode)
    report.check(
        "REQ-THM-044", "raster-signature-sniffing",
        not problems,
        "helper peeks at most 16 bytes, recognizes only PNG/JPEG/GIF/BMP/WebP "
        "signatures, explicitly sets that format, and sends every non-raster "
        "input to bounded text() (thumbnail mode refuses it) before any "
        "QImageReader can probe attacker-controlled bytes",
        "; ".join(problems[:10]),
    )

    problems = ui_problems(qml, catalogs)
    report.check(
        "REQ-THM-044", "ui-and-catalog-64kib-40-lines",
        not problems,
        "QuickView, GalleryView and ColumnsView show the exact 64 KiB / 40 "
        "lines notice only with the model's truncated flag; en, ru and "
        "qps-ploc catalogs contain all three context translations and no stale "
        "256 KiB / 5000 line wording",
        "; ".join(problems[:10]),
    )

    problems = qml_height_problems(qml)
    report.check(
        "REQ-THM-044", "ui-fontmetrics-height-clamp",
        not problems,
        "all three preview TextAreas clamp implicitHeight between the content "
        "height and 40 visual rows measured as 40 * FontMetrics.height plus "
        "top/bottom padding, bind height: implicitHeight, set an explicit "
        "font.pixelSize: Theme.fontNormal, and do not guess rows from "
        "font.pixelSize",
        "; ".join(problems[:10]),
    )

    problems = truncated_tail_problems(decode, preview_raw)
    report.check(
        "REQ-THM-044", "renderer-no-trailing-newline",
        not problems,
        "the helper starts at one displayed row and checks the 40-row cap "
        "before appending an input newline or a forced-wrap newline, so a "
        "truncated preview never ends in an empty line; the 500 MiB "
        "regression test asserts the no-trailing-newline and <= 40 rows contract",
        "; ".join(problems[:10]),
    )

    problems = regression_test_problems(preview_raw)
    report.check(
        "REQ-THM-044", "large-text-bounded-fast-test",
        not problems,
        "large_text_preview_is_bounded_and_fast creates a 500 MiB sparse file "
        "with a 64 KiB prefix of 40 long lines, runs the real helper three "
        "times around a timer, requires a truncated T1 reply with at most 40 "
        "rendered rows and no trailing newline after 200-column forced "
        "wrapping, and asserts best of three <= 200 ms",
        "; ".join(problems[:10]),
    )

    if run_self_test:
        self_tests(root, report)


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parents[2])
    parser.add_argument("--skip-self-test", action="store_true")
    args = parser.parse_args(argv[1:])
    root = args.root.resolve()
    if not (root / "crates").is_dir():
        print(
            f"qa/text-preview/acceptance.py: {root} is not a hics-files checkout",
            file=sys.stderr,
        )
        return 2
    report = Report()
    run(root, report, not args.skip_self_test)
    return report.emit()


if __name__ == "__main__":
    sys.exit(main(sys.argv))
