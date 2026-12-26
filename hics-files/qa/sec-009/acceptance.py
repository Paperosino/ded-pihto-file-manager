#!/usr/bin/env python3
"""Independent acceptance for isolated decoder failure containment (REQ-SEC-009).

The oracle reads the real Rust product sources and the regression tests that
exercise them.  It does not build, import or mutate the product.  Comments and
Rust ``#[cfg(test)]`` modules are removed before production checks, so a comment
or a test cannot supply a missing production branch.  Negative controls
deliberately break the sources in memory and require the same oracle functions
to reject them.  ``--skip-self-test`` disables only those in-memory mutations.

Usage:  python3 -B qa/sec-009/acceptance.py [--root DIR] [--skip-self-test]
Exit:   0 every check passed, 1 at least one FAIL/GAP, 2 bad arguments.
"""
from __future__ import annotations

import argparse
import re
import sys
from pathlib import Path

IDS = ("REQ-SEC-009",)

PREVIEW = "crates/hics-fm-qt/src/preview.rs"
THUMBNAIL_RUNTIME = "crates/hics-fm-qt/src/thumbnail_runtime.rs"
THUMBNAIL_JOBS = "crates/hics-fm-qt/src/thumbnail_jobs.rs"
THUMBNAILS = "crates/hics-fm-backend-local/src/thumbnails.rs"
LINUX = "crates/hics-fm-backend-local/src/sys/linux.rs"

PANIC_RE = re.compile(r"\.unwrap\(\)|\.expect\(|panic!\(|unreachable!\(")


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
            f"SUMMARY sec-009: {self.passes} PASS, "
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

def helper_process_problems(preview: str, preview_raw: str,
                            linux: str) -> list[str]:
    problems: list[str] = []
    runner = squash(fn_body(preview, "run_helper_observed"))
    if not runner:
        problems.append("run_helper_observed not found")
    else:
        problems.extend("run_helper_observed missing " + item for item in missing(
            runner,
            (
                'Command::new(helper)',
                '.env_clear()',
                'Stdio::from(input)',
                '.process_group(0)',
                '.spawn()',
                '.map_err(|_| "helper_unavailable")?',
                'ChildGuard { child, reaped: false }',
                'return Err("cancelled")',
                'if remaining.is_zero() {',
                'return Err("timeout")',
                'if status.success() || declared_error',
                'return Err("helper_failed")',
            ),
        ))
    drop = squash(block_from_marker(preview, "impl Drop for ChildGuard"))
    if not drop:
        problems.append("ChildGuard Drop implementation not found")
    else:
        problems.extend("ChildGuard Drop missing " + item for item in missing(
            drop,
            (
                'if !self.reaped',
                'hics_fm_backend_local::linux::stop_child_group(&self.child);',
                'self.child.kill()',
                'if let Err(error) = self.child.wait()',
            ),
        ))
    if "pub fn stop_child_group" not in squash(linux):
        problems.append("stop_child_group is not defined")
    killer = squash(fn_body(linux, "stop_child_group"))
    if not killer:
        problems.append("stop_child_group body not found")
    else:
        problems.extend("stop_child_group missing " + item for item in missing(
            killer,
            (
                'if let Ok(pid) = i32::try_from(child.id())',
                'if pid > 1',
                'libc::kill(-pid, libc::SIGKILL)',
            ),
        ))
        if "SIGTERM" in killer:
            problems.append("stop_child_group uses SIGTERM instead of SIGKILL")
    panic = PANIC_RE.search(preview)
    if panic:
        problems.append(
            f"preview helper path contains a panic or infallible unwrap: {panic.group(0)}"
        )
    test_body(preview_raw, "helper_failure_missing_executable_and_initial_cancel_are_explicit", (
        'script(root.path(), "exit 7")',
        'Err("helper_unavailable")',
        'Err("helper_failed")',
        'token.cancel();',
        'Err("cancelled")',
    ), problems)
    test_body(preview_raw, "blocked_helper_is_killed_and_reaped_at_deadline", (
        'mkfifoat',
        'run_helper_observed',
        'Err("timeout")',
        'test_kill_process',
        'Errno::SRCH',
        '"child must be reaped"',
    ), problems)
    return problems


def failure_file_problems(runtime: str, runtime_raw: str, thumbnails: str,
                          thumbnails_raw: str) -> list[str]:
    problems: list[str] = []
    launch_at = runtime.find("let output = match run_helper_observed(")
    # Ignore unrelated Err arms before the call and after the matching brace.
    match = re.search(r"\)\s*(\{)\s*Ok\(output\)\s*=>\s*output,", runtime[launch_at:]) if launch_at >= 0 else None
    body = ""
    if match:
        opening = launch_at + match.start(1)
        closing = find_matching_brace(runtime, opening)
        if closing is not None and closing > opening:
            body = runtime[opening:closing]
    arm = block_from_marker(body, "Err(error) =>")
    if not arm:
        problems.append("helper failure Err(error) arm not found")
    else:
        a = squash(arm)
        problems.extend("helper failure arm missing " + item for item in missing(
            a,
            (
                'if matches!(error, "helper_failed" | "timeout") {',
                'cache_result(',
                '"shared/fail"',
                'cache.record_failure(&meta.uri, &meta, &|| unix_seconds())',
                'return Err(error);',
            ),
        ))
        match_at = a.find('if matches!(error, "helper_failed" | "timeout")')
        write_at = a.find(
            'cache.record_failure(&meta.uri, &meta, &|| unix_seconds())'
        )
        return_at = a.find('return Err(error);')
        if not (0 <= match_at < write_at < return_at):
            problems.append(
                "shared fail record is not written between the crash/timeout match and "
                f"the error return (match={match_at}, write={write_at}, return={return_at})"
            )
        if "run_helper_observed" in a:
            problems.append("helper failure arm relaunches the helper")
    record = squash(fn_body(thumbnails, "record_failure"))
    if not record:
        problems.append("ThumbnailCache::record_failure not found")
    else:
        problems.extend("record_failure missing " + item for item in missing(
            record,
            (
                'CacheDir::open(&self.base, &[OsStr::new("fail"), OsStr::new(Self::FAIL_APP)], true)?',
                'let path = self.own_fail_path(uri);',
                'let png = encode_fail_png(meta, clock);',
                'if png.len() > MAX_FAIL_BYTES || parse_metadata(&png).is_none() {',
                'directory.write(OsStr::new(&own_name), &png)?;',
                'Ok(path)',
            ),
        ))
    encode = squash(fn_body(thumbnails, "encode_fail_png"))
    if not encode:
        problems.append("encode_fail_png not found")
    else:
        problems.extend("fail PNG missing " + item for item in missing(
            encode,
            (
                'format!("Thumb::Failed\\0{}", clock())',
                'format!("Thumb::URI\\0{}", meta.uri)',
                'format!("Thumb::MTime\\0{}", meta.mtime)',
                'format!("Thumb::Size\\0{size}")',
                'chunk(b"IEND", &[], &mut out);',
            ),
        ))
    test_body(runtime_raw, "helper_crash_records_shared_fail_file", (
        '#!/bin/sh\\nexit 7\\n',
        '0o755',
        'let data = bmp([0, 40, 80]);',
        'let roots = (temp.path().join("shared"), temp.path().join("private"));',
        'request(&path, &roots, &helper, &stats).is_err()',
        '"crashed helper must surface an error"',
        'ThumbnailCache::new(&roots.0).own_fail_path(uri.as_str())',
        'std::fs::read(&fail)?',
        'parse_metadata(&bytes).and_then(|meta| meta.size)',
        'Some(data.len() as u64)',
        '"crashed helper must write a TMS fail file with the source size"',
    ), problems)
    return problems


def app_survival_problems(preview: str, runtime: str,
                          jobs: str) -> list[str]:
    problems: list[str] = []
    for label, text in (
        ("preview.rs", preview),
        ("thumbnail_runtime.rs", runtime),
        ("thumbnail_jobs.rs", jobs),
    ):
        panic = PANIC_RE.search(text)
        if panic:
            problems.append(
                f"{label} production path contains a panic or infallible unwrap: "
                f"{panic.group(0)}"
            )
    p = squash(preview)
    problems.extend("preview.rs error handling missing " + item for item in missing(
        p,
        (
            'thumbnail_jobs::request(parsed, &cancellation, deadline, mode)',
            'full_preview(parsed, &cancellation, deadline)',
            'crate::delivery(qt.queue(move |mut model| {',
            'model.as_mut().set_busy(false);',
            'match result {',
        ),
    ))
    full = squash(fn_body(preview, "full_preview"))
    if not full:
        problems.append("full_preview not found")
    else:
        problems.extend("full_preview missing " + item for item in missing(
            full,
            (
                'tokio::task::spawn_blocking(move || {',
                '.unwrap_or(Err("worker_failed"))',
            ),
        ))
    inspect = squash(fn_body(preview, "inspect_mode"))
    if not inspect:
        problems.append("inspect_mode not found")
    else:
        busy_at = inspect.find('model.as_mut().set_busy(false);')
        result_at = inspect.find('match result {')
        if not (0 <= busy_at < result_at):
            problems.append(
                "preview does not clear busy before settling the helper result "
                f"(busy={busy_at}, result={result_at})"
            )
    error_arm = squash(block_from_marker(preview, "Err(code) =>"))
    if not error_arm:
        problems.append("preview Err(code) UI arm not found")
    else:
        problems.extend("preview error state missing " + item for item in missing(
            error_arm,
            (
                'model.as_mut().set_kind(QString::from(',
                '"error"',
                '"unsupported"',
                'model.as_mut().set_error_code(QString::from(code));',
            ),
        ))
    problems.extend("thumbnail_jobs.rs worker isolation missing " + item for item in missing(
        squash(jobs),
        (
            'tokio::task::spawn_blocking(move || {',
            '.unwrap_or(Err("worker_failed"))',
            'tx.send(Some(outcome)).ok();',
            'rx.borrow().clone().unwrap_or(Err("worker_failed"))',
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
    jobs_raw = read_text(root / THUMBNAIL_JOBS)
    thumbnails_raw = (read_text(root / THUMBNAILS) + "\n" + read_text((root / THUMBNAILS).with_suffix("") / "png.rs"))
    linux_raw = read_text(root / LINUX)

    bad = preview_raw.replace(
        'return Err("helper_failed");',
        'panic!("helper failure escaped");',
        1,
    )
    found = helper_process_problems(
        production_rust(bad), bad, production_rust(linux_raw)
    )
    report.check(
        "REQ-SEC-009", "negative-control-helper-panic",
        bad != preview_raw and bool(found),
        "turning a failed helper result into a panic is rejected by the "
        "helper-isolation oracle",
        f"mutation={bad != preview_raw}; problems={found[:4]}",
    )

    bad = runtime_raw.replace(
        'if matches!(error, "helper_failed" | "timeout")',
        'if matches!(error, "helper_failed")',
        1,
    )
    found = failure_file_problems(
        production_rust(bad), bad,
        production_rust(thumbnails_raw), thumbnails_raw,
    )
    report.check(
        "REQ-SEC-009", "negative-control-timeout-fail-record",
        bad != runtime_raw and bool(found),
        "dropping timeout from the helper fail-record branch is rejected",
        f"mutation={bad != runtime_raw}; problems={found[:4]}",
    )

    bad = runtime_raw.replace(
        'cache.record_failure(&meta.uri, &meta, &|| unix_seconds())',
        'Ok(())',
        1,
    )
    found = failure_file_problems(
        production_rust(bad), bad,
        production_rust(thumbnails_raw), thumbnails_raw,
    )
    report.check(
        "REQ-SEC-009", "negative-control-shared-fail-write",
        bad != runtime_raw and bool(found),
        "removing the shared TMS fail-file write from the crash/timeout arm is rejected",
        f"mutation={bad != runtime_raw}; problems={found[:4]}",
    )

    bad = runtime_raw.replace(
        'Some(data.len() as u64)',
        'None',
        1,
    )
    # The mutation is in the test, not the production runtime.
    found = failure_file_problems(
        production_rust(runtime_raw), bad,
        production_rust(thumbnails_raw), thumbnails_raw,
    )
    report.check(
        "REQ-SEC-009", "negative-control-crash-test-size",
        bad != runtime_raw and bool(found),
        "weakening the crash test's TMS fail-file size assertion is rejected",
        f"mutation={bad != runtime_raw}; problems={found[:4]}",
    )

    bad = thumbnails_raw.replace(
        'format!("Thumb::Failed\\0{}", clock())',
        'format!("Thumb::Other\\0{}", clock())',
        1,
    )
    found = failure_file_problems(
        production_rust(runtime_raw), runtime_raw,
        production_rust(bad), bad,
    )
    report.check(
        "REQ-SEC-009", "negative-control-fail-png-field",
        bad != thumbnails_raw and bool(found),
        "renaming the fail PNG Thumb::Failed field is rejected by the TMS oracle",
        f"mutation={bad != thumbnails_raw}; problems={found[:4]}",
    )

    bad = preview_raw.replace(
        'model.as_mut().set_busy(false);',
        'model.as_mut().set_busy(true);',
        1,
    )
    found = app_survival_problems(
        production_rust(bad),
        production_rust(runtime_raw),
        production_rust(jobs_raw),
    )
    report.check(
        "REQ-SEC-009", "negative-control-ui-busy",
        bad != preview_raw and bool(found),
        "leaving the preview busy on a helper error is rejected by the app-survival oracle",
        f"mutation={bad != preview_raw}; problems={found[:4]}",
    )


def run(root: Path, report: Report, run_self_test: bool) -> None:
    preview_raw = preview_source(root)
    runtime_raw = read_text(root / THUMBNAIL_RUNTIME)
    jobs_raw = read_text(root / THUMBNAIL_JOBS)
    thumbnails_raw = (read_text(root / THUMBNAILS) + "\n" + read_text((root / THUMBNAILS).with_suffix("") / "png.rs"))
    linux_raw = read_text(root / LINUX)
    preview = production_rust(preview_raw)
    runtime = production_rust(runtime_raw)
    jobs = production_rust(jobs_raw)
    thumbnails = production_rust(thumbnails_raw)
    linux = production_rust(linux_raw)

    problems = helper_process_problems(preview, preview_raw, linux)
    report.check(
        "REQ-SEC-009", "helper-crash-timeout-isolated-from-app",
        not problems,
        "run_helper_observed runs the decoder in a spawned helper process group, "
        "maps spawn, read and non-zero status failures to helper_failed and the "
        "deadline to timeout, and ChildGuard Drop stops the group with SIGKILL then "
        "kills and waits; tests prove a missing helper, an exit-7 helper, initial "
        "cancellation and a blocked helper at the deadline with the child reaped. "
        "Residual: unit/integration evidence; no full-GUI fault-injection run",
        "; ".join(problems[:10]),
    )

    problems = failure_file_problems(runtime, runtime_raw, thumbnails, thumbnails_raw)
    report.check(
        "REQ-SEC-009", "helper-crash-timeout-records-tms-fail-file",
        not problems,
        "the Err(error) arm after run_helper_observed matches both helper_failed and "
        "timeout, writes the shared TMS fail file through ThumbnailCache::record_failure "
        "under fail/hics-fm with Thumb::Failed/URI/MTime/Size metadata, and returns the "
        "error; helper_crash_records_shared_fail_file runs a real exit-7 script and "
        "asserts the error and fail-file source size. Residual: no dedicated timeout "
        "fail-file test; timeout shares the asserted branch and is separately tested "
        "for isolation and reaping",
        "; ".join(problems[:10]),
    )

    problems = app_survival_problems(preview, runtime, jobs)
    report.check(
        "REQ-SEC-009", "helper-failure-is-contained-as-an-error",
        not problems,
        "preview, thumbnail runtime and thumbnail job production paths contain no "
        "unwrap/expect/panic/unreachable; worker panics become worker_failed; the "
        "preview clears busy before settling a helper result and maps Err(code) to an "
        "error/unsupported kind plus error code; the crash and timeout tests assert "
        "Result errors instead of an abort. Residual: source-and-test oracle, not a "
        "live GUI survival run",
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
            f"qa/sec-009/acceptance.py: {root} is not a hics-files checkout",
            file=sys.stderr,
        )
        return 2
    report = Report()
    run(root, report, not args.skip_self_test)
    return report.emit()


if __name__ == "__main__":
    sys.exit(main(sys.argv))
