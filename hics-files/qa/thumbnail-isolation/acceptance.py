#!/usr/bin/env python3
"""Independent acceptance for isolated thumbnail/preview generation (REQ-THM-152).

The oracle inspects the real Rust/C++ product sources and the regression tests
that exercise them.  Comments and Rust ``#[cfg(test)]`` modules are removed
before production checks, so a comment or a test cannot supply a missing
production branch.  ``--skip-self-test`` disables only the negative controls
that deliberately mutate those sources in memory.

Usage:  python3 -B qa/thumbnail-isolation/acceptance.py [--root DIR] [--skip-self-test]
Exit:   0 every check passed, 1 at least one FAIL/GAP, 2 bad arguments.
"""
from __future__ import annotations

import argparse
import re
import sys
from pathlib import Path

IDS = ("REQ-THM-152",)

BUILD = "crates/hics-fm-qt/build.rs"
PREVIEW = "crates/hics-fm-qt/src/preview.rs"
THUMBNAIL_RUNTIME = "crates/hics-fm-qt/src/thumbnail_runtime.rs"
DECODE = "crates/hics-fm-qt/cpp/preview_decode.cpp"
LINUX = "crates/hics-fm-backend-local/src/sys/linux.rs"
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
            f"SUMMARY thumbnail-isolation: {self.passes} PASS, "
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

def separate_process_problems(build: str, preview: str, decode: str,
                              runtime: str, trace: str) -> list[str]:
    problems: list[str] = []
    build_text = squash(strip_comments(build))
    problems.extend("build.rs missing " + item for item in missing(build_text, (
        'cpp/preview_decode.cpp',
        'hics-fm-preview',
        '.probe("libseccomp")',
        'cargo:rustc-env=HICS_FM_PREVIEW_HELPER_DEV=',
    )))
    problems.extend("preview.rs missing " + item for item in missing(preview, (
        'fn helper_path()',
        'Command::new(helper)',
        'Command::new("/usr/bin/bwrap")',
        '.env_clear()',
        'Stdio::from(input)',
        '.process_group(0)',
        'thumbnail_runtime::prepare',
        '"--unshare-all"',
        '"--die-with-parent"',
        '"--new-session"',
        '"--ro-bind"',
        '"/usr"',
        '"--proc"',
        '"/proc"',
        '"--dev"',
        '"/dev"',
        '"--tmpfs"',
        '"/tmp"',
        '"/app/hics-fm-preview"',
        'HICS_FM_PREVIEW_BWRAP',
        'O_NOFOLLOW',
    )))
    if "helper_path" in preview and re.search(
        r"Command::new\([^)]*\)\.arg\([^)]*uri", preview
    ):
        problems.append("parent passes the source path to the helper")
    problems.extend("thumbnail_runtime.rs missing " + item for item in missing(runtime, (
        'run_helper_observed(',
        '"--thumbnail"',
        '"--thumbnail-source"',
        'isolation_header(&output)',
    )))
    problems.extend("preview_decode.cpp missing " + item for item in missing(decode, (
        'input.open(STDIN_FILENO, QIODevice::ReadOnly, QFileDevice::DontCloseHandle)',
        'QImageReader reader(&input)',
        'seccomp()',
        'landlock()',
        'HICS_FM_PREVIEW_BWRAP',
    )))
    if "setFileName" in decode:
        problems.append("helper loads an untrusted pathname instead of inherited descriptor 0")
    problems.extend("test-thumbnail-trace.py missing " + item for item in missing(
        squash(trace),
        (
            'hics-fm-preview',
            '--thumbnail-source',
            'fork(',
            'vfork(',
            'execveat(',
            'unexpected helper or command arguments',
            'expected five bounded fd 0 reads',
        ),
    ))
    return problems


def helper_isolation_problems(preview: str, decode: str, preview_raw: str,
                              decode_raw: str) -> list[str]:
    problems: list[str] = []
    problems.extend("helper missing " + item for item in missing(decode, (
        'SCMP_ACT_ERRNO(EPERM)',
        'seccomp_load(ctx)',
        'SCMP_FLTATR_CTL_TSYNC',
        'SYS_landlock_create_ruleset',
        'PR_SET_NO_NEW_PRIVS',
        'SYS_landlock_restrict_self',
        'if (!filtered || !landlocked) return error("sandbox_failed");',
        '--self-test-isolation',
        'fileDenied',
        'networkDenied',
        'forkDenied',
        'isolationTest',
        'QByteArray("S:")',
    )))
    forbidden_syscall = re.search(
        r"SCMP_SYS\((?:open|openat|openat2|socket|connect|fork|vfork|"
        r"clone|clone3|execve|execveat)\)", decode
    )
    if forbidden_syscall:
        problems.append(
            f"helper seccomp allowlist includes forbidden syscall {forbidden_syscall.group(0)}"
        )
    problems.extend("parent isolation handling missing " + item for item in missing(
        preview,
        (
            'fn bwrap_available',
            'namespace_denied',
            'Ok(false)',
            'Err("sandbox_failed")',
            '"bwrap+seccomp+landlock"',
            '"seccomp+landlock"',
            '"none"',
        ),
    ))
    test_body(preview_raw, "real_helper_denies_file_network_and_process_creation", (
        'isolation.contains("seccomp")',
        'report["fileDenied"]',
        'report["networkDenied"]',
        'report["forkDenied"]',
        'report["landlockFileDenied"]',
    ), problems)
    test_body(preview_raw, "isolation_header_is_bounded_and_rejects_invented_levels", (
        'isolation_header(b"S:seccomp+landlock\\nT0\\ntext")',
        'invented isolation level accepted',
        'missing isolation header accepted',
        '100-byte unterminated isolation header accepted',
    ), problems)
    if "super-safe" in decode_raw:
        problems.append("helper prints an invented isolation level")
    return problems


def timeout_problems(preview: str, linux: str, runtime: str,
                     preview_raw: str) -> list[str]:
    problems: list[str] = []
    problems.extend("preview deadline missing " + item for item in missing(preview, (
        'Duration::from_secs(2)',
        'wait_readable((!eof).then_some(&diagnostics), timeout)',
        'deadline.saturating_duration_since(Instant::now())',
        'if remaining.is_zero()',
        'return Err("timeout")',
        '.process_group(0)',
        'struct ChildGuard',
        'reaped: false',
        'stop_child_group(&self.child)',
        'self.child.kill()',
        'if let Err(error) = self.child.wait()',
    )))
    problems.extend("process-group killer missing " + item for item in missing(linux, (
        'pub fn stop_child_group',
        'child.id()',
        'libc::kill(-pid, libc::SIGKILL)',
    )))
    if runtime.count('run_helper_observed(') != 2:
        problems.append(
            "thumbnail runtime should route both cache decode and source generation "
            f"through run_helper_observed, found {runtime.count('run_helper_observed(')} calls"
        )
    if runtime.count('sandbox,') < 2:
        problems.append("thumbnail runtime does not pass the sandbox choice to both helper calls")
    test_body(preview_raw, "blocked_helper_is_killed_and_reaped_at_deadline", (
        'Err("timeout")',
        'run_helper_observed(',
        'test_kill_process(pid)',
        'Errno::SRCH',
        'child must be reaped',
    ), problems)
    return problems


def limit_problems(preview: str, transport: str, runtime: str, decode: str) -> list[str]:
    problems: list[str] = []
    problems.extend("helper limits missing " + item for item in missing(decode, (
        'constexpr qint64 maxImageInput = 256 * 1024 * 1024;',
        'constexpr qint64 maxOutput = 32 * 1024 * 1024;',
        'constexpr qint64 maxPixels = 128 * 1000 * 1000;',
        'limit(RLIMIT_AS, 1024 * 1024 * 1024)',
        'limit(RLIMIT_CPU, 2)',
        'limit(RLIMIT_FSIZE, maxOutput)',
        'limit(RLIMIT_CORE, 0)',
        'limit(RLIMIT_NOFILE, 64)',
        'QImageReader::setAllocationLimit(128)',
        'before.st_size > maxImageInput',
        'qint64(originalSize.width()) * originalSize.height() > maxPixels',
        'if (png.size() > (thumbnail ? 512 * 1024 : maxOutput) - 2)',
        'bounded(RLIMIT_AS, 1ULL << 30)',
        'bounded(RLIMIT_CPU, 10)',
        'bounded(RLIMIT_FSIZE, 64ULL << 20)',
        'bounded(RLIMIT_CORE, 0)',
    )))
    if re.search(r"reader\.read\(\)", decode) and (
        'before.st_size > maxImageInput' not in decode
        or 'originalSize.width()) * originalSize.height() > maxPixels' not in decode
    ):
        problems.append("helper reads pixels before enforcing input and pixel limits")
    problems.extend("parent output limits missing " + item for item in missing(preview, (
        'const MAX_OUTPUT: usize = 32 * 1024 * 1024;',
        'const MAX_THUMB_OUTPUT: usize = 512 * 1024;',
        'transport::collect(',
        'fn valid_png_header(png: &[u8])',
    )))
    header = squash(fn_body(preview, "valid_png_header"))
    problems.extend("PNG header missing " + item for item in missing(header, tuple(map(squash, (
        "png.len() < 33 || !png.starts_with(PNG)",
        "Some([0, 0, 0, 13, b'I', b'H', b'D', b'R', a, b, c, d, e, f, g, h, 8, 2 | 6, ..]) = png.get(8..)",
        "(1..=1600).contains(&u32::from_be_bytes([*a, *b, *c, *d])) && (1..=1200).contains(&u32::from_be_bytes([*e, *f, *g, *h]))",
    )))))
    problems.extend("sealed output missing " + item for item in missing(transport, (
        'SealFlags::WRITE | SealFlags::GROW | SealFlags::SHRINK',
        'if len > limit', 'return Err("output_too_large")',
    )))
    problems.extend("thumbnail dimensions missing " + item for item in missing(runtime, (
        'png.get(16..20)', 'png.get(20..24)', 'width <= 256', 'height <= 256',
    )))
    return problems


def failure_problems(preview: str, runtime: str, preview_raw: str,
                     runtime_raw: str) -> list[str]:
    problems: list[str] = []
    if re.search(r"\.unwrap\(\)|\.expect\(|panic!\(|unreachable!\(", preview):
        problems.append("preview helper/protocol path contains a panic or infallible unwrap")
    if re.search(r"\.unwrap\(\)|\.expect\(|panic!\(|unreachable!\(", runtime):
        problems.append("thumbnail runtime contains a panic or infallible unwrap")
    parse = squash(fn_body(preview, "parse_reply"))
    if not parse:
        problems.append("parse_reply not found")
    else:
        problems.extend("parse_reply missing " + item for item in missing(parse, (
            '!hics_fm_backend_local::valid_preview_png(png)',
            'Err("invalid_reply")',
            'MAX_TEXT',
            'String::from_utf8',
        )))
    runner = squash(fn_body(preview, "run_helper_observed"))
    if not runner:
        problems.append("run_helper_observed not found")
    else:
        problems.extend("run_helper_observed missing " + item for item in missing(
            runner,
            (
                'return Err("helper_failed")',
                'transport::collect(',
                'return Err("timeout")',
                'if status.success() || declared_error',
            ),
        ))
    inspect = squash(fn_body(preview, "inspect_mode"))
    if 'set_error_code(QString::from(code))' not in inspect:
        problems.append("preview UI does not expose helper failure as an error code")
    if 'set_busy(false)' not in inspect or 'match result' not in inspect:
        problems.append("preview UI does not settle helper failures into a non-busy error state")
    problems.extend("thumbnail runtime failure path missing " + item for item in missing(
        runtime,
        (
            'if payload.starts_with(b"E:")',
            'if matches!(prepared, Err("unsupported" | "decode_failed"))',
            'session.record_runtime_failure(&meta, &identity, unix_seconds())',
            'cache.record_failure(&meta.uri, &meta, &unix_seconds)',
        ),
    ))
    helper_failure = block_from_marker(
        runtime, 'if matches!(error, "helper_failed" | "timeout")'
    )
    if not helper_failure:
        problems.append(
            "thumbnail runtime does not treat helper crash/timeout as a generation failure"
        )
    else:
        problems.extend(
            "helper crash/timeout failure path missing " + item
            for item in missing(helper_failure, (
                'session.record_runtime_failure(&meta, &identity, unix_seconds())',
                'cache.record_failure(&meta.uri, &meta, &|| unix_seconds())',
            ))
        )
    if runtime.count('record_runtime_failure(') < 2:
        problems.append(
            "private fail record is not written for both helper crash/timeout and decode failure"
        )
    if runtime.count('cache.record_failure(') < 3:
        problems.append(
            "shared fail record is not written for helper crash/timeout, decode failure "
            "and zero-byte source"
        )
    test_body(preview_raw, "helper_failure_missing_executable_and_initial_cancel_are_explicit", (
        'exit 7',
        'Err("helper_failed")',
        'cancelled',
    ), problems)
    test_body(preview_raw, "protocol_checks_content_limits_and_never_loads_a_path", (
        'preview accepted invalid UTF-8',
        'preview accepted a file URI as decoded data',
        'invalid PNG reply accepted',
        'MAX_TEXT',
    ), problems)
    test_body(runtime_raw, "real_helper_rejects_active_content_archives_and_oversized_headers", (
        'external.svg',
        'vbaProject.bin',
        'launch.desktop',
        'image_too_large',
        'unsupported',
    ), problems)
    test_body(runtime_raw, "helper_crash_records_shared_fail_file", (
        'exit 7',
        'crashed helper must surface an error',
        'own_fail_path',
        'parse_metadata',
        'Some(data.len() as u64)',
        'crashed helper must write a TMS fail file with the source size',
    ), problems)
    test_body(runtime_raw, "foreign_failure_blocks_generation_and_live_ttl_retries", (
        'record_failure(',
        'assert_absent!',
        'foreign failure record should prevent generation',
    ), problems)
    test_body(runtime_raw, "disk_hit_redecodes_cached_raster_and_edits_replacements_and_hostile_idat_miss", (
        'unsupported source unexpectedly decoded',
        'negative cache hit returned an image',
        'a full-identity negative hit suppresses repeat source generation',
    ), problems)
    return problems


# ---------------------------------------------------------------------------
# Negative controls: deliberately break the sources in memory and require the
# same oracle functions to reject them.
# ---------------------------------------------------------------------------

def self_tests(root: Path, report: Report) -> None:
    build = read_text(root / BUILD)
    preview_raw = read_text(root / PREVIEW) + "\n" + read_text(root / "crates/hics-fm-qt/src/preview/worker.rs")
    runtime_raw = read_text(root / THUMBNAIL_RUNTIME) + "\n" + read_text(root / "crates/hics-fm-qt/src/thumbnail_reply.rs")
    decode_raw = read_text(root / DECODE)
    linux_raw = read_text(root / LINUX)
    trace = read_text(root / TRACE)
    preview = production_rust(preview_raw)
    transport = production_rust(read_text(root / "crates/hics-fm-qt/src/preview_transport.rs"))
    runtime = production_rust(runtime_raw)
    decode = production_cpp(decode_raw)
    linux = production_rust(linux_raw)

    bad_build = build.replace("hics-fm-preview", "hics-fm-other")
    found = separate_process_problems(
        bad_build, preview, decode, runtime, trace
    )
    report.check(
        "REQ-THM-152", "negative-control-separate-process",
        bad_build != build and bool(found),
        "renaming the compiled helper is rejected by the separate-process oracle",
        f"mutation={bad_build != build}; problems={found[:4]}",
    )

    bad_decode = decode_raw.replace("SCMP_ACT_ERRNO(EPERM)", "SCMP_ACT_ALLOW", 1)
    found = helper_isolation_problems(
        preview, production_cpp(bad_decode), preview_raw, bad_decode
    )
    report.check(
        "REQ-THM-152", "negative-control-seccomp-default",
        bad_decode != decode_raw and bool(found),
        "changing the seccomp default action to allow is rejected by the isolation oracle",
        f"mutation={bad_decode != decode_raw}; problems={found[:4]}",
    )

    bad_linux = linux_raw.replace("libc::SIGKILL", "libc::SIGTERM", 1)
    found = timeout_problems(
        preview, production_rust(bad_linux), runtime, preview_raw
    )
    report.check(
        "REQ-THM-152", "negative-control-sigkill",
        bad_linux != linux_raw and bool(found),
        "downgrading the process-group kill from SIGKILL to SIGTERM is rejected",
        f"mutation={bad_linux != linux_raw}; problems={found[:4]}",
    )

    for old, new in (("1..=1600", "1..=1601"), ("1..=1200", "0..=1200"),
                     ("[*a, *b, *c, *d]", "[*e, *f, *g, *h]")):
        altered = limit_problems(preview.replace(old, new), transport, runtime, decode)
        report.check(
            "REQ-THM-152", "negative-control-png-" + old.replace(" ", ""),
            any(issue.startswith("PNG header missing") for issue in altered),
            "invalid PNG dimension or offset rejected", str(altered),
        )

    bad_reply = preview.replace("hics_fm_backend_local::valid_preview_png(png)", "valid_png_header(png)")
    found = failure_problems(bad_reply, runtime, preview_raw, runtime_raw)
    report.check(
        "REQ-THM-152", "negative-control-header-only",
        bad_reply != preview and any(issue.startswith("parse_reply missing") for issue in found),
        "replacing full PNG validation with header-only acceptance is rejected", str(found),
    )

    bad_decode_limit = decode_raw.replace(
        "limit(RLIMIT_AS, 1024 * 1024 * 1024)",
        "limit(RLIMIT_AS, 4ULL << 30)", 1
    )
    found = limit_problems(preview, transport, runtime, production_cpp(bad_decode_limit))
    report.check(
        "REQ-THM-152", "negative-control-memory-limit",
        bad_decode_limit != decode_raw and bool(found),
        "raising RLIMIT_AS above the 1 GiB bound is rejected by the limits oracle",
        f"mutation={bad_decode_limit != decode_raw}; problems={found[:4]}",
    )

    for name, old, new, marker in (
        ("sealed-limit", "if len > limit", "if false", "sealed output missing"),
        ("thumbnail-height", "height <= 256", "height <= 512", "thumbnail dimensions missing"),
    ):
        altered = limit_problems(preview, transport.replace(old, new),
                                 runtime.replace(old, new), decode)
        report.check(
            "REQ-THM-152", "negative-control-" + name,
            any(problem.startswith(marker) for problem in altered),
            f"removing {old} is detected independently",
            f"problems={altered[:4]}",
        )

    bad_runtime = runtime_raw.replace(
        "session.record_runtime_failure(&meta, &identity, unix_seconds())",
        "session.record_runtime_failure_disabled(&meta, &identity, unix_seconds())"
    )
    found = failure_problems(
        preview, production_rust(bad_runtime), preview_raw, bad_runtime
    )
    report.check(
        "REQ-THM-152", "negative-control-fail-record",
        bad_runtime != runtime_raw and bool(found),
        "removing the private fail-record writes is rejected",
        f"mutation={bad_runtime != runtime_raw}; problems={found[:4]}",
    )

    bad_helper_failure = runtime_raw.replace(
        'if matches!(error, "helper_failed" | "timeout")',
        'if matches!(error, "decode_failed")',
        1,
    )
    found = failure_problems(
        preview, production_rust(bad_helper_failure), preview_raw, bad_helper_failure
    )
    report.check(
        "REQ-THM-152", "negative-control-helper-fail-record",
        bad_helper_failure != runtime_raw and bool(found),
        "dropping helper crash/timeout from the runtime fail-record branch is rejected",
        f"mutation={bad_helper_failure != runtime_raw}; problems={found[:4]}",
    )


def run(root: Path, report: Report, run_self_test: bool) -> None:
    build_raw = read_text(root / BUILD)
    preview_raw = read_text(root / PREVIEW) + "\n" + read_text(root / "crates/hics-fm-qt/src/preview/worker.rs")
    runtime_raw = read_text(root / THUMBNAIL_RUNTIME) + "\n" + read_text(root / "crates/hics-fm-qt/src/thumbnail_reply.rs")
    decode_raw = read_text(root / DECODE)
    linux_raw = read_text(root / LINUX)
    trace = read_text(root / TRACE)
    preview = production_rust(preview_raw)
    transport = production_rust(read_text(root / "crates/hics-fm-qt/src/preview_transport.rs"))
    runtime = production_rust(runtime_raw)
    decode = production_cpp(decode_raw)
    linux = production_rust(linux_raw)

    problems = separate_process_problems(build_raw, preview, decode, runtime, trace)
    report.check(
        "REQ-THM-152", "separate-helper-process",
        not problems,
        "the Qt build produces the standalone hics-fm-preview binary linked with "
        "libseccomp; the parent launches only that helper (directly or through fixed "
        "bwrap mounts and arguments), clears the environment, passes an inherited "
        "descriptor 0 rather than a path, and the trace script proves only bounded "
        "helper execve/read activity",
        "; ".join(problems[:10]),
    )

    problems = helper_isolation_problems(preview, decode, preview_raw, decode_raw)
    report.check(
        "REQ-THM-152", "bwrap-seccomp-landlock-isolation",
        not problems,
        "the helper installs a Landlock ruleset and a default-EPERM seccomp allowlist "
        "with no open/socket/fork/clone/exec syscalls, refuses to decode when filtering "
        "is unavailable, and reports the actual isolation level; bwrap is probed "
        "without data and recognized namespace denial degrades only to the still-filtered "
        "helper; real self-test and header tests assert file, network, fork and invented-"
        "level rejection",
        "; ".join(problems[:10]),
    )

    problems = timeout_problems(preview, linux, runtime, preview_raw)
    report.check(
        "REQ-THM-152", "deadline-sigkill-and-reap",
        not problems,
        "preview has a 2 s overall deadline, helper output loops enforce the remaining "
        "deadline and return timeout, every helper is a process-group leader, ChildGuard "
        "kills the whole group with SIGKILL via stop_child_group and then kills/waits; "
        "thumbnail cache decode and source generation share run_helper_observed; the "
        "blocked-helper test asserts timeout and that the synthetic child PID is reaped",
        "; ".join(problems[:10]),
    )

    problems = limit_problems(preview, transport, runtime, decode)
    report.check(
        "REQ-THM-152", "memory-input-output-limits",
        not problems,
        "the helper enforces RLIMIT_AS 1 GiB, RLIMIT_CPU 2 s, RLIMIT_FSIZE 32 MiB, "
        "RLIMIT_CORE 0 and RLIMIT_NOFILE 64; input size and pixel count are checked "
        "before pixel allocation, Qt allocation is limited, and parent/helper output "
        "and PNG dimensions are bounded; the self-test asserts loaded rlimits are bounded",
        "; ".join(problems[:10]),
    )

    problems = failure_problems(preview, runtime, preview_raw, runtime_raw)
    report.check(
        "REQ-THM-152", "contained-failures-and-fail-record",
        not problems,
        "helper exit, missing executable, timeout and malformed/oversized protocol output "
        "become Rust errors and a non-busy preview error state without panic; helper "
        "crash/timeout writes both the private runtime failure and the shared TMS fail "
        "record, as does a broken raster/unsupported source returning E:decode_failed or "
        "E:unsupported; existing tests cover the crashed helper writing a fail file with "
        "the source size, helper exit 7, invalid replies, invalid archives and fail-record "
        "suppression; hard timeout/crash returns an explicit error to the UI rather than a throw",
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
        print(f"qa/thumbnail-isolation/acceptance.py: {root} is not a hics-files checkout",
              file=sys.stderr)
        return 2
    report = Report()
    run(root, report, not args.skip_self_test)
    return report.emit()


if __name__ == "__main__":
    sys.exit(main(sys.argv))
