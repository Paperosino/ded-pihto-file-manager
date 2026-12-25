#!/usr/bin/env python3
"""Independent acceptance for fd-only untrusted input (REQ-SEC-006).

The oracle reads the real preview parent and isolated decoder helper sources in
the checkout.  It builds nothing, executes nothing and writes no files.  Comments
are stripped before production checks.  The Rust ``#[cfg(test)]`` module is kept
only for the regression-test checks; no production check uses a test as a
substitute for production code.

Requirement (docs/spec/20-security.md, REQ-SEC-006): the file MUST be passed to
the isolated process as an open file descriptor (SCM_RIGHTS or /proc/self/fd/N),
not as a path, eliminating TOCTOU.  The oracle checks that:

* the parent opens the source leaf with O_NOFOLLOW (plus O_NONBLOCK/O_CLOEXEC),
  passes the already-open file descriptor as the child's stdin, never puts the
  source URI/path in helper arguments, and both the full-preview and thumbnail
  call sites only pass fixed --thumbnail* flags;
* the helper reads only inherited STDIN_FILENO (QFile::open with
  QFileDevice::DontCloseHandle), never calls setFileName or builds a QFile from
  a path, rejects non-regular stdin with fstat, and accepts only fixed argv
  flags;
* the helper closes every ambient descriptor >= 3 through SYS_close_range
  starting at 3 (preserving fd 0 input and fd 1 output), with the /proc/self/fd
  fallback that also closes only fd >= 3, before opening the inherited input;
* the seccomp allowlist contains no open/openat/openat2/creat and the helper
  never calls another path-opening API for its input;
* the real-helper regression tests consume the source via an opened File, and
  the trace oracle requires fixed helper arguments plus fd-0 reads.

Negative controls deliberately break the sources in memory and require the same
oracle functions to reject them.  ``--skip-self-test`` disables only those
in-memory mutations.

Usage:  python3 -B qa/sec-006/acceptance.py [--root DIR] [--skip-self-test]
Exit:   0 every check passed, 1 at least one FAIL/GAP, 2 bad arguments.
"""
from __future__ import annotations

import argparse
import re
import sys
from pathlib import Path

IDS = ("REQ-SEC-006",)

PREVIEW = "crates/hics-fm-qt/src/preview.rs"
THUMBNAIL_RUNTIME = "crates/hics-fm-qt/src/thumbnail_runtime.rs"
DECODE = "crates/hics-fm-qt/cpp/preview_decode.cpp"
TRACE = "scripts/test-thumbnail-trace.py"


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
            f"SUMMARY sec-006: {self.passes} PASS, "
            f"{self.failures} FAIL/GAP; {len(IDS)} ids covered",
            flush=True,
        )
        return 1 if self.failures else 0


def preview_source(root: Path) -> str:
    source = read_text(root / PREVIEW)
    tests = read_text((root / PREVIEW).with_suffix("") / "tests.rs")
    return source.replace("#[cfg(test)]\nmod tests;", "#[cfg(test)]\nmod tests {\n" + tests + "\n}", 1)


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


def find_matching_paren(text: str, open_index: int) -> int:
    depth = 0
    i, n = open_index, len(text)
    quote = ""
    while i < n:
        c = text[i]
        if quote:
            if c == "\\":
                i += 2
                continue
            if c == quote:
                quote = ""
            i += 1
            continue
        if c == '"':
            quote = '"'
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
        if c == "(":
            depth += 1
        elif c == ")":
            depth -= 1
            if depth == 0:
                return i
        i += 1
    return -1


def split_top_level(text: str) -> list[str]:
    parts: list[str] = []
    start = 0
    depth = 0
    quote = ""
    i, n = 0, len(text)
    while i < n:
        c = text[i]
        if quote:
            if c == "\\":
                i += 2
                continue
            if c == quote:
                quote = ""
            i += 1
            continue
        if c in "\"'":
            quote = c
            i += 1
            continue
        if c in "([{":
            depth += 1
        elif c in ")]}":
            depth -= 1
        elif c == "," and depth == 0:
            parts.append(text[start:i].strip())
            start = i + 1
        i += 1
    tail = text[start:].strip()
    if tail or parts:
        parts.append(tail)
    return parts


def call_arguments(text: str, name: str) -> list[list[str]]:
    calls: list[list[str]] = []
    pattern = re.compile(r"\b" + re.escape(name) + r"\s*\(")
    for match in pattern.finditer(text):
        open_index = text.find("(", match.start())
        close_index = find_matching_paren(text, open_index)
        if close_index < 0:
            continue
        calls.append(split_top_level(text[open_index + 1:close_index]))
    return calls


def cpp_definition_body(text: str, pattern: str) -> str:
    match = re.search(pattern, text, re.S)
    if not match:
        return ""
    brace = match.end() - 1
    if brace < 0 or text[brace] != "{":
        brace = text.find("{", match.start())
    if brace < 0:
        return ""
    close = find_matching_brace(text, brace)
    if close < 0:
        return ""
    return text[brace:close + 1]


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

def parent_fd_problems(preview: str, runtime: str) -> list[str]:
    problems: list[str] = []
    prepare = squash(fn_body(preview, "prepare"))
    if not prepare:
        problems.append("preview prepare() not found")
    else:
        problems.extend("prepare missing " + item for item in missing(prepare, (
            ".read(true)",
            ".custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC)",
            ".open(std::ffi::OsStr::from_bytes(uri.local_bytes()))",
            'let before = file.metadata().map_err(|_| "read_failed")?;',
            'if !before.is_file() { return Err("not_regular"); }',
            'let limit = crate::preferences::preview_max_pixels(crate::preferences::config_path().as_deref()) .to_string();',
            'let arguments: &[&str] = &["--preview-max-pixels", &limit];',
            "run_helper_observed(&file, &helper, cancellation, deadline, "
            "sandbox, arguments, |_| {})?",
        )))
        if prepare.count("OpenOptions::new()") != 1:
            problems.append(
                "prepare must open the source with exactly one OpenOptions chain"
            )
        if prepare.count(".open(") != 1:
            problems.append(
                "prepare must open the source exactly once; found "
                f"{prepare.count('.open(')} .open( calls"
            )
        if prepare.count("uri.local_bytes()") != 1:
            problems.append(
                "prepare uses the source URI path outside the single O_NOFOLLOW open"
            )
        if "Command::new" in prepare:
            problems.append("prepare constructs a helper command instead of using run_helper_observed")
        if "Stdio::" in prepare:
            problems.append("prepare bypasses the inherited stdin descriptor path")

    runner = squash(fn_body(preview, "run_helper_observed"))
    if not runner:
        problems.append("run_helper_observed not found")
    else:
        problems.extend("run_helper_observed missing " + item for item in missing(runner, (
            'let input = file.try_clone().map_err(|_| "read_failed")?;',
            "Command::new(helper)",
            'Command::new("/usr/bin/bwrap")',
            'command.arg(helper).arg("/app/hics-fm-preview");',
            ".args(arguments)",
            ".stdin(Stdio::from(input))",
            ".env_clear()",
        )))
        if runner.count(".stdin(") != 1:
            problems.append(
                "run_helper_observed must set child stdin exactly once; found "
                f"{runner.count('.stdin(')} .stdin( calls"
            )
        if ".stdin(Stdio::null())" in runner or ".stdin(Stdio::inherit())" in runner:
            problems.append("decoder stdin is not the inherited source descriptor")
        if re.search(r"\b(?:uri|local_bytes|to_string|as_str)\b", runner):
            problems.append(
                "run_helper_observed references the source URI/path; only the file "
                "descriptor may cross the helper boundary"
            )
        for match in re.finditer(r"\.arg\s*\(([^()]*)\)", runner):
            arg = match.group(1).strip()
            if arg not in ("helper", '"/app/hics-fm-preview"'):
                problems.append(
                    "run_helper_observed passes unexpected argument "
                    f"{arg!r} to the decoder command"
                )
    if not re.search(
        r"fn\s+run_helper_observed\s*\(\s*file:\s*&File\b", preview
    ):
        problems.append("run_helper_observed does not receive the opened file: &File")

    runtime_calls = call_arguments(runtime, "run_helper_observed")
    if len(runtime_calls) != 2:
        problems.append(
            "thumbnail_runtime must route both helper invocations through "
            f"run_helper_observed; found {len(runtime_calls)} call(s)"
        )
    for index, args in enumerate(runtime_calls, 1):
        if len(args) < 6:
            problems.append(f"thumbnail runtime call {index} has malformed arguments")
            continue
        if args[0].strip() not in ("&input", "file"):
            problems.append(
                f"thumbnail runtime call {index} does not pass an opened File as the "
                f"first argument: {args[0].strip()!r}"
            )
        flag_arg = args[5]
        banned = re.search(r"\b(?:uri|local_bytes|to_string|as_str|path)\b", flag_arg)
        if banned:
            problems.append(
                f"thumbnail runtime call {index} passes {banned.group(0)!r} in helper "
                "arguments instead of fixed flags"
            )
        for literal in re.findall(r'"((?:[^"\\]|\\.)*)"', flag_arg):
            if not literal.startswith("--thumbnail"):
                problems.append(
                    f"thumbnail runtime call {index} passes non-thumbnail helper "
                    f"argument literal {literal!r}"
                )
    problems.extend("thumbnail_runtime.rs missing " + item for item in missing(runtime, (
        '&["--thumbnail"]',
        '"--thumbnail-source"',
        '"--thumbnail-source-all"',
        '"--thumbnail-source-auto"',
    )))
    return problems


def helper_fd_problems(decode: str) -> list[str]:
    problems: list[str] = []
    if not decode:
        return ["preview_decode.cpp not found"]
    main = cpp_definition_body(decode, r"\bint\s+main\s*\([^)]*\)\s*\{")
    if not main:
        return ["main() definition not found in helper"]
    flat_main = squash(main)
    problems.extend("helper main missing " + item for item in missing(flat_main, (
        "QFile input;",
        'if (!input.open(STDIN_FILENO, QIODevice::ReadOnly, '
        'QFileDevice::DontCloseHandle)) return error("read_failed");',
        'if (::fstat(STDIN_FILENO, &before) != 0 || !S_ISREG(before.st_mode)) '
        'return error("not_regular");',
        "const QByteArray head = input.peek(16);",
        "QImageReader reader(&input);",
        "return text(input, before.st_size);",
    )))
    if "setFileName" in decode:
        problems.append(
            "helper calls setFileName; the input must be inherited descriptor 0, not a path"
        )
    qfile_vars = set(re.findall(r"\bQFile\s+([A-Za-z_]\w*)", decode))
    if qfile_vars != {"input"}:
        problems.append(
            "helper declares an unexpected QFile object set "
            f"{sorted(qfile_vars)}; only the default-constructed stdin QFile is allowed"
        )
    if re.search(r"\bQFile\s+\w+\s*\(", decode):
        problems.append("helper constructs a QFile with a path argument")
    open_calls = re.findall(r"\binput\.open\s*\(", decode)
    if len(open_calls) != 1:
        problems.append(
            f"helper has {len(open_calls)} input.open() calls; expected exactly one"
        )
    argv_one = re.findall(r"\bargv\s*\[\s*1\s*\]", decode)
    argv_flags = re.findall(
        r'QByteArray\(\s*argv\s*\[\s*1\s*\]\s*\)\s*==\s*"([^"]+)"', decode
    )
    if len(argv_one) != len(argv_flags):
        problems.append(
            "helper uses argv[1] outside fixed flag comparisons "
            f"(uses={len(argv_one)}, flags={len(argv_flags)})"
        )
    allowed_flags = {
        "--preview-max-pixels",
        "--self-test-isolation",
        "--thumbnail-source-all",
        "--thumbnail-source-auto",
        "--thumbnail-source",
        "--thumbnail",
    }
    for flag in argv_flags:
        if flag not in allowed_flags:
            problems.append(f"helper accepts unexpected argv flag {flag!r}")
    bounded = ('if (argc == 3 && QByteArray(argv[1]) == "--preview-max-pixels") { '
               'bool valid = false; previewLimit = QByteArray(argv[2]).toLongLong(&valid); '
               'if (!valid || previewLimit < 1 || previewLimit > maxPixels) return 121; }')
    code = squash(decode)
    if code.count(bounded) != 1 or re.search(r"\bargv\s*\[\s*(?![01]\s*\])", code.replace(bounded, "", 1)):
        problems.append("helper reads a positional argument beyond the fixed mode flag")

    open_at = main.find("QFile input;")
    open_call_at = main.find("input.open(STDIN_FILENO")
    fstat_at = main.find("::fstat(STDIN_FILENO")
    peek_at = main.find("input.peek(16)")
    reader_at = main.find("QImageReader reader(&input)")
    if not (0 <= open_at < open_call_at < fstat_at < peek_at < reader_at):
        problems.append(
            "helper must declare QFile, open STDIN_FILENO, fstat it as a regular "
            f"file and only then peek/read (positions: open={open_at}, "
            f"open_call={open_call_at}, fstat={fstat_at}, peek={peek_at}, "
            f"reader={reader_at})"
        )

    if re.search(r"SCMP_SYS\(\s*(?:open|openat|openat2|creat)\s*\)", decode):
        problems.append("helper seccomp allowlist permits a path-opening syscall")

    path_opens = []
    for match in re.finditer(r"::open\s*\(", decode):
        open_paren = decode.find("(", match.start())
        close_paren = find_matching_paren(decode, open_paren)
        if close_paren < 0:
            problems.append("unterminated ::open() call in helper")
            continue
        args = split_top_level(decode[open_paren + 1:close_paren])
        first = args[0].strip() if args else ""
        if first != '"/etc/passwd"':
            path_opens.append(first or "<empty>")
    if path_opens:
        problems.append(
            "helper opens a pathname other than the self-test /etc/passwd probe: "
            + ", ".join(path_opens[:4])
        )
    for api in re.finditer(
        r"\b(?:fopen|freopen|openat|openat2|open64|QFile::open)\s*\(", decode
    ):
        problems.append(f"helper calls path-opening API {api.group(0)!r}")
    return problems


def ambient_close_problems(decode: str) -> list[str]:
    problems: list[str] = []
    if not decode:
        return ["preview_decode.cpp not found"]
    body = cpp_definition_body(
        decode, r"\bvoid\s+closeAmbientDescriptors\s*\(\s*\)\s*\{"
    )
    if not body:
        return ["closeAmbientDescriptors() definition not found in helper"]
    flat = squash(body)
    problems.extend("closeAmbientDescriptors missing " + item for item in missing(flat, (
        "#ifdef SYS_close_range",
        "if (::syscall(SYS_close_range, 3U, ~0U, 0) == 0) return;",
        'const auto descriptors = QDir("/proc/self/fd").entryList('
        "QDir::AllEntries | QDir::NoDotAndDotDot);",
        "for (const auto& name : descriptors) {",
        "if (ok && fd >= 3) ::close(fd);",
    )))
    range_calls = re.findall(r"SYS_close_range\s*,([^()]*)\)", body)
    if len(range_calls) != 1:
        problems.append(
            f"expected exactly one SYS_close_range call, found {len(range_calls)}"
        )
    elif squash(range_calls[0]) != "3U, ~0U, 0":
        problems.append(
            "SYS_close_range must start at 3U (keep stdin/stdout/stderr), use ~0U "
            f"and flags 0; found {squash(range_calls[0])!r}"
        )
    range_at = body.find("SYS_close_range")
    fallback_at = body.find("/proc/self/fd")
    close_at = body.find("fd >= 3")
    if not (0 <= range_at < fallback_at < close_at):
        problems.append(
            "close_range is not followed by the fd>=3 /proc/self/fd fallback"
        )

    main = cpp_definition_body(decode, r"\bint\s+main\s*\([^)]*\)\s*\{")
    if not main:
        problems.append("main() definition not found for close_range ordering")
    else:
        calls = main.count("closeAmbientDescriptors();")
        if calls != 1:
            problems.append(
                f"main calls closeAmbientDescriptors() {calls} time(s); expected once"
            )
        warm_at = main.find("warmPlugins();")
        close_call_at = main.find("closeAmbientDescriptors();")
        open_at = main.find("input.open(STDIN_FILENO")
        if not (0 <= warm_at < close_call_at < open_at):
            problems.append(
                "closeAmbientDescriptors() must run after trusted warmPlugins() and "
                "before opening the inherited input "
                f"(warm={warm_at}, close={close_call_at}, open={open_at})"
            )
    return problems


def runtime_evidence_problems(preview_raw: str, trace_raw: str) -> list[str]:
    problems: list[str] = []
    test_body(preview_raw, "protocol_checks_content_limits_and_never_loads_a_path", (
        'parse_reply(b"T0\\nsecond file".to_vec())',
        'parse_reply(b"file:///etc/passwd".to_vec()).is_err()',
        '"preview accepted a file URI as decoded data"',
    ), problems)
    test_body(preview_raw, "real_thumbnail_scales_raster_and_does_not_read_text_payload", (
        "let file = File::open(&path)?;",
        "run_helper_observed(",
        "&file,",
        '&["--thumbnail"]',
        'payload.starts_with(b"P\\n")',
        'std::fs::write(&path, b"ordinary text must not become a thumbnail")?;',
    ), problems)
    thumbnail_test = squash(fn_body(
        strip_comments(preview_raw),
        "real_thumbnail_scales_raster_and_does_not_read_text_payload",
    ))
    fixed_thumbnail_args = thumbnail_test.count('&["--thumbnail"]')
    if thumbnail_test and fixed_thumbnail_args != 2:
        problems.append(
            "real_thumbnail_scales_raster_and_does_not_read_text_payload must pass "
            "the fixed --thumbnail argument to both helper invocations; found "
            f"{fixed_thumbnail_args} occurrence(s)"
        )
    test_body(preview_raw, "large_text_preview_is_bounded_and_fast", (
        "let input = File::open(&path)?;",
        "run_helper_observed(",
        "&input,",
        "&[],",
        'payload.strip_prefix(b"T1\\n")',
    ), problems)
    test_body(preview_raw, "real_helper_denies_file_network_and_process_creation", (
        "let input = File::open(path)?;",
        "run_helper_observed(",
        "&input,",
        '&["--self-test-isolation"]',
    ), problems)
    test_body(preview_raw, "cyclic_symlink_records_fail_file", (
        "let file = OpenOptions::new()",
        "libc::O_NOFOLLOW",
        'assert!(file.is_err(), "cyclic symlink must not be followed")',
    ), problems)
    trace = "\n".join(
        line for line in trace_raw.splitlines()
        if not line.lstrip().startswith("#")
    )
    flat_trace = squash(trace)
    problems.extend("test-thumbnail-trace.py missing " + item for item in missing(
        flat_trace,
        (
            "hics-fm-preview",
            "--thumbnail-source(?:-auto|-all)?",
            "(read|pread64)\\(0,",
            "unexpected helper or command arguments",
            "expected five bounded fd 0 reads by distinct helpers",
            "fork(",
            "vfork(",
            "execveat(",
        ),
    ))
    return problems


# ---------------------------------------------------------------------------
# Negative controls: deliberately break the sources in memory and require the
# same oracle functions to reject them.
# ---------------------------------------------------------------------------

def self_tests(root: Path, report: Report) -> None:
    preview_raw = preview_source(root)
    runtime_raw = read_text(root / THUMBNAIL_RUNTIME)
    decode_raw = read_text(root / DECODE)
    trace_raw = read_text(root / TRACE)

    bad = preview_raw.replace(
        ".custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC)",
        ".custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC)",
        1,
    )
    found = parent_fd_problems(production_rust(bad), production_rust(runtime_raw))
    report.check(
        "REQ-SEC-006", "negative-control-no-nofollow-parent",
        bad != preview_raw and bool(found),
        "opening the source without O_NOFOLLOW is rejected by the parent oracle",
        f"mutation={bad != preview_raw}; problems={found[:4]}",
    )

    bad = preview_raw.replace(
        ".stdin(Stdio::from(input))",
        ".stdin(Stdio::null())",
        1,
    )
    found = parent_fd_problems(production_rust(bad), production_rust(runtime_raw))
    report.check(
        "REQ-SEC-006", "negative-control-stdin-null",
        bad != preview_raw and bool(found),
        "replacing the inherited source stdin with Stdio::null() is rejected",
        f"mutation={bad != preview_raw}; problems={found[:4]}",
    )

    bad = preview_raw.replace(
        'let arguments: &[&str] = &["--preview-max-pixels", &limit];',
        'let arguments: &[&str] = &["/tmp/source"];',
        1,
    )
    found = parent_fd_problems(production_rust(bad), production_rust(runtime_raw))
    report.check(
        "REQ-SEC-006", "negative-control-source-argv-full-preview",
        bad != preview_raw and bool(found),
        "passing a source path as a full-preview helper argument is rejected",
        f"mutation={bad != preview_raw}; problems={found[:4]}",
    )

    bad = runtime_raw.replace(
        '&["--thumbnail"],',
        '&["--thumbnail", "/tmp/source"],',
        1,
    )
    found = parent_fd_problems(
        production_rust(preview_raw), production_rust(bad)
    )
    report.check(
        "REQ-SEC-006", "negative-control-source-argv-thumbnail",
        bad != runtime_raw and bool(found),
        "adding a path argument to the thumbnail helper invocation is rejected",
        f"mutation={bad != runtime_raw}; problems={found[:4]}",
    )

    bad = decode_raw.replace(
        "    QFile input;\n",
        "    QFile input;\n    input.setFileName(QString::fromLocal8Bit(argv[1]));\n",
        1,
    )
    found = helper_fd_problems(production_cpp(bad))
    report.check(
        "REQ-SEC-006", "negative-control-helper-setfilename",
        bad != decode_raw and bool(found),
        "loading the helper input with setFileName is rejected",
        f"mutation={bad != decode_raw}; problems={found[:4]}",
    )

    bad = decode_raw.replace(
        'if (!input.open(STDIN_FILENO, QIODevice::ReadOnly, '
        'QFileDevice::DontCloseHandle)) return error("read_failed");',
        'if (!input.open("/etc/passwd", QIODevice::ReadOnly, '
        'QFileDevice::DontCloseHandle)) return error("read_failed");',
        1,
    )
    found = helper_fd_problems(production_cpp(bad))
    report.check(
        "REQ-SEC-006", "negative-control-helper-open-path",
        bad != decode_raw and bool(found),
        "opening the helper input by pathname instead of STDIN_FILENO is rejected",
        f"mutation={bad != decode_raw}; problems={found[:4]}",
    )

    bad = decode_raw.replace(
        "    QFile input;",
        '    QFile input("/tmp/source");',
        1,
    )
    found = helper_fd_problems(production_cpp(bad))
    report.check(
        "REQ-SEC-006", "negative-control-helper-qfile-path-ctor",
        bad != decode_raw and bool(found),
        "constructing the helper QFile from a path is rejected",
        f"mutation={bad != decode_raw}; problems={found[:4]}",
    )

    bad = decode_raw.replace(
        "SYS_close_range, 3U, ~0U, 0",
        "SYS_close_range, 0U, ~0U, 0",
        1,
    )
    found = ambient_close_problems(production_cpp(bad))
    report.check(
        "REQ-SEC-006", "negative-control-close-range-closes-stdin",
        bad != decode_raw and bool(found),
        "a close_range that starts at fd 0 and would close inherited stdin is rejected",
        f"mutation={bad != decode_raw}; problems={found[:4]}",
    )

    bad = decode_raw.replace(
        "if (ok && fd >= 3) ::close(fd);",
        "if (ok && fd >= 0) ::close(fd);",
        1,
    )
    found = ambient_close_problems(production_cpp(bad))
    report.check(
        "REQ-SEC-006", "negative-control-close-fallback-closes-stdin",
        bad != decode_raw and bool(found),
        "a /proc/self/fd fallback that also closes descriptors below 3 is rejected",
        f"mutation={bad != decode_raw}; problems={found[:4]}",
    )

    bad = decode_raw.replace("closeAmbientDescriptors();", "", 1)
    found = ambient_close_problems(production_cpp(bad))
    report.check(
        "REQ-SEC-006", "negative-control-close-range-not-called",
        bad != decode_raw and bool(found),
        "removing the closeAmbientDescriptors() call from main is rejected",
        f"mutation={bad != decode_raw}; problems={found[:4]}",
    )

    marker = "fn real_thumbnail_scales_raster_and_does_not_read_text_payload"
    prefix, sep, body = preview_raw.partition(marker)
    bad = prefix + sep + body.replace('&["--thumbnail"]', "&[]", 1)
    found = runtime_evidence_problems(bad, trace_raw)
    report.check(
        "REQ-SEC-006", "negative-control-weakened-helper-test-arguments",
        bad != preview_raw and bool(found),
        "removing one fixed --thumbnail argument from the real-helper test is "
        "rejected; both helper invocations must keep the fixed flag",
        f"mutation={bad != preview_raw}; problems={found[:4]}",
    )

    bad = trace_raw.replace(
        "(read|pread64)\\(0,",
        "(read|pread64)\\([0-9]+,",
        1,
    )
    found = runtime_evidence_problems(preview_raw, bad)
    report.check(
        "REQ-SEC-006", "negative-control-trace-fd-zero-weakened",
        bad != trace_raw and bool(found),
        "broadening the trace oracle beyond fd-0 reads is rejected",
        f"mutation={bad != trace_raw}; problems={found[:4]}",
    )


# ---------------------------------------------------------------------------
# Run
# ---------------------------------------------------------------------------

def run(root: Path, report: Report, run_self_test: bool) -> None:
    preview_raw = preview_source(root)
    runtime_raw = read_text(root / THUMBNAIL_RUNTIME)
    decode_raw = read_text(root / DECODE)
    trace_raw = read_text(root / TRACE)
    preview = production_rust(preview_raw)
    runtime = production_rust(runtime_raw)
    decode = production_cpp(decode_raw)

    problems = parent_fd_problems(preview, runtime)
    report.check(
        "REQ-SEC-006", "parent-passes-open-fd-not-path",
        not problems,
        "prepare() opens the source leaf with exactly one OpenOptions chain carrying "
        "O_NOFOLLOW|O_NONBLOCK|O_CLOEXEC, verifies it is a regular file, passes "
        "arguments=&[] for full preview and run_helper_observed(&file, ...); "
        "run_helper_observed duplicates the open File with try_clone(), sets child "
        "stdin to Stdio::from(input), clears the environment, and only passes the "
        "trusted helper executable, /app/hics-fm-preview sandbox bind and fixed "
        "arguments (no uri/local_bytes/path); both thumbnail_runtime helper calls "
        "pass an opened File and only --thumbnail* literal flags. Residual: source "
        "oracle, not a live strace of the preview path",
        "; ".join(problems[:12]),
    )

    problems = helper_fd_problems(decode)
    report.check(
        "REQ-SEC-006", "helper-reads-inherited-stdinfd-only",
        not problems,
        "the helper default-constructs QFile input and opens STDIN_FILENO with "
        "QFileDevice::DontCloseHandle exactly once, validates fstat(STDIN_FILENO) "
        "S_ISREG before peek/read and feeds QImageReader/text only that QFile; it "
        "never calls setFileName, constructs QFile with a path or opens any "
        "pathname except the self-test /etc/passwd probes; argv is used only for "
        "fixed mode flags, and the seccomp allowlist has no open/openat/openat2/"
        "creat syscall. Residual: source oracle; the real-helper tests and trace "
        "script are the runtime evidence, not executed here",
        "; ".join(problems[:12]),
    )

    problems = ambient_close_problems(decode)
    report.check(
        "REQ-SEC-006", "helper-closes-ambient-fds-before-input",
        not problems,
        "closeAmbientDescriptors() uses SYS_close_range(3U, ~0U, 0) so inherited "
        "fd 0 input and fd 1 output survive while every ambient fd >= 3 is closed, "
        "falling back to /proc/self/fd enumeration that closes only fd >= 3; main "
        "calls it once after trusted warmPlugins() and before input.open("
        "STDIN_FILENO, ...). Residual: source oracle; no live strace of close_range "
        "in this script",
        "; ".join(problems[:12]),
    )

    problems = runtime_evidence_problems(preview_raw, trace_raw)
    report.check(
        "REQ-SEC-006", "fd-only-real-helper-tests-and-trace",
        not problems,
        "protocol_checks_content_limits_and_never_loads_a_path rejects a file URI "
        "reply; real_thumbnail_scales_raster_and_does_not_read_text_payload and "
        "large_text_preview_is_bounded_and_fast open a File and pass it to "
        "run_helper_observed with fixed/empty arguments; the isolation self-test "
        "and cyclic-symlink O_NOFOLLOW regression test remain present; "
        "scripts/test-thumbnail-trace.py requires hics-fm-preview execve with only "
        "fixed --thumbnail-source* arguments, no fork/vfork/execveat and bounded "
        "read/pread64 from fd 0. Residual: test and trace-script source evidence; "
        "this script does not run cargo, the helper or strace",
        "; ".join(problems[:12]),
    )

    if run_self_test:
        self_tests(root, report)


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--root", type=Path, default=Path(__file__).resolve().parents[2]
    )
    parser.add_argument("--skip-self-test", action="store_true")
    args = parser.parse_args(argv[1:])
    root = args.root.resolve()
    if not (root / "crates").is_dir():
        print(
            f"qa/sec-006/acceptance.py: {root} is not a hics-files checkout",
            file=sys.stderr,
        )
        return 2
    report = Report()
    run(root, report, not args.skip_self_test)
    return report.emit()


if __name__ == "__main__":
    sys.exit(main(sys.argv))
