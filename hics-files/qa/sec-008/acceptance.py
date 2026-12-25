#!/usr/bin/env python3
"""Independent acceptance for the decoder timeout kill path (REQ-SEC-008).

The oracle reads the real Rust product sources and the regression test that
exercises them.  It does not build, import or mutate the product.  Comments and
the Rust ``#[cfg(test)] mod tests`` body are removed before production checks,
so a comment or the test module cannot supply a missing production branch.
Negative controls deliberately break the sources in memory and require the same
oracle functions to reject them.  ``--skip-self-test`` disables only those
in-memory mutations.

Requirement (docs/spec/20-security.md, REQ-SEC-008): on timeout the isolated
process MUST be killed with SIGKILL, not SIGTERM, because a decoder can ignore
SIGTERM.  The product implements that with a process-group helper spawn, a
ChildGuard whose Drop calls stop_child_group (kill(-pid, SIGKILL)) and then
kills and reaps the leader.

Usage:  python3 -B qa/sec-008/acceptance.py [--root DIR] [--skip-self-test]
Exit:   0 every check passed, 1 at least one FAIL/GAP, 2 bad arguments.
"""
from __future__ import annotations

import argparse
import re
import sys
from pathlib import Path

IDS = ("REQ-SEC-008",)

PREVIEW = "crates/hics-fm-qt/src/preview.rs"
LINUX = "crates/hics-fm-backend-local/src/sys/linux.rs"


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
            f"SUMMARY sec-008: {self.passes} PASS, "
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


def timeout_branch_is_unreaped(body: str, label: str,
                               markers: tuple[str, ...],
                               problems: list[str]) -> None:
    """A timeout return must not mark the child reaped or wait/kill it inline."""
    deadline_returns = [m.start() for m in re.finditer(r'return Err\("timeout"\)', body)]
    if not deadline_returns:
        problems.append(f"{label} has no timeout return")
        return
    reap_at = body.find("guard.reaped = true;")
    if reap_at < 0:
        problems.append(f"{label} never marks the child reaped")
    else:
        after = [pos for pos in deadline_returns if pos > reap_at]
        if after:
            problems.append(
                f"{label} returns timeout after the child was marked reaped"
            )
    for marker in markers:
        branch = squash(block_from_marker(body, marker))
        if not branch:
            problems.append(f"{label} {marker!r} branch not found")
            continue
        if 'return Err("timeout")' not in branch:
            problems.append(f"{label} {marker!r} branch does not return timeout")
        for token in ("reaped = true", ".wait()", ".kill(", "stop_child_group"):
            if token in branch:
                problems.append(
                    f"{label} {marker!r} branch contains {token!r} instead of "
                    "leaving cleanup to ChildGuard"
                )


# ---------------------------------------------------------------------------
# Production and regression-test checks
# ---------------------------------------------------------------------------

def sigkill_timeout_problems(preview: str, preview_raw: str,
                             linux: str) -> list[str]:
    problems: list[str] = []

    runner = squash(fn_body(preview, "run_helper_observed"))
    if not runner:
        problems.append("run_helper_observed not found")
    else:
        problems.extend("run_helper_observed missing " + item for item in missing(
            runner,
            (
                '.process_group(0)',
                '.spawn()',
                '.map_err(|_| "helper_unavailable")?',
                'let mut guard = ChildGuard { child, reaped: false };',
                'let remaining = deadline.saturating_duration_since(Instant::now());',
                'if remaining.is_zero() {',
                'return Err("timeout")',
                'if Instant::now() >= deadline {',
                'guard.reaped = true;',
            ),
        ))
        if runner.count('return Err("timeout")') < 2:
            problems.append(
                "run_helper_observed does not enforce timeout both before and "
                "during the stdout read loop"
            )
        timeout_branch_is_unreaped(
            runner, "run_helper_observed",
            ("if remaining.is_zero()", "if Instant::now() >= deadline"),
            problems,
        )

    probe = squash(fn_body(preview, "bwrap_available"))
    if not probe:
        problems.append("bwrap_available not found")
    else:
        problems.extend("bwrap_available missing " + item for item in missing(
            probe,
            (
                '.process_group(0)',
                '.spawn()',
                '.map_err(|_| "helper_unavailable")?',
                'let mut guard = ChildGuard { child, reaped: false };',
                'if Instant::now() >= deadline {',
                'return Err("timeout")',
                'guard.reaped = true;',
            ),
        ))
        timeout_branch_is_unreaped(
            probe, "bwrap_available", ("if Instant::now() >= deadline",), problems
        )

    guard = re.search(
        r"struct\s+ChildGuard\s*\{(?P<body>[^}]*)\}", squash(preview)
    )
    if not guard:
        problems.append("ChildGuard struct not found")
    else:
        fields = guard.group("body")
        problems.extend("ChildGuard missing " + item for item in missing(
            fields, ('child: Child', 'reaped: bool')
        ))

    drop = squash(block_from_marker(preview, "impl Drop for ChildGuard"))
    if not drop:
        problems.append("ChildGuard Drop implementation not found")
    else:
        cleanup = squash(block_from_marker(drop, "if !self.reaped"))
        if not cleanup:
            problems.append("ChildGuard Drop guarded cleanup block not found")
        else:
            problems.extend("ChildGuard Drop cleanup missing " + item
                            for item in missing(
                cleanup,
                (
                    'hics_fm_backend_local::linux::stop_child_group(&self.child);',
                    'self.child.kill()',
                    'if let Err(error) = self.child.wait()',
                ),
            ))
            group_at = cleanup.find(
                'hics_fm_backend_local::linux::stop_child_group(&self.child);'
            )
            kill_at = cleanup.find('self.child.kill()')
            wait_at = cleanup.find('if let Err(error) = self.child.wait()')
            if not (0 <= group_at < kill_at < wait_at):
                problems.append(
                    "ChildGuard cleanup order must be group SIGKILL, then child.kill, "
                    f"then child.wait (group={group_at}, kill={kill_at}, wait={wait_at})"
                )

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
        calls = [squash(call) for call in re.findall(r"libc::kill\(([^)]*)\)", killer)]
        if not calls:
            problems.append("stop_child_group does not call libc::kill")
        for call in calls:
            if call != "-pid, libc::SIGKILL":
                problems.append(
                    f"stop_child_group sends {call!r} instead of a group SIGKILL"
                )
        if "SIGTERM" in killer:
            problems.append("stop_child_group uses SIGTERM instead of SIGKILL")
        if "SIGTERM" in squash(preview):
            problems.append("preview timeout path references SIGTERM")
    return problems


def blocked_test_problems(preview_raw: str) -> list[str]:
    problems: list[str] = []
    test_body(preview_raw, "blocked_helper_is_killed_and_reaped_at_deadline", (
        'let fifo = root.path().join("blocked");',
        'rustix::fs::mkfifoat(',
        'exec /bin/cat',
        'Duration::from_millis(100)',
        '|spawned| pid = Some(spawned)',
        'Err("timeout")',
        'rustix::process::test_kill_process(pid)',
        'Err(rustix::io::Errno::SRCH)',
        '"child must be reaped"',
    ), problems)
    return problems


# ---------------------------------------------------------------------------
# Negative controls: deliberately break the sources in memory and require the
# same oracle functions to reject them.
# ---------------------------------------------------------------------------

def self_tests(root: Path, report: Report) -> None:
    preview_raw = preview_source(root)
    linux_raw = read_text(root / LINUX)

    bad = linux_raw.replace(
        'libc::kill(-pid, libc::SIGKILL)',
        'libc::kill(-pid, libc::SIGTERM)',
        1,
    )
    found = sigkill_timeout_problems(
        production_rust(preview_raw), preview_raw, production_rust(bad)
    )
    report.check(
        "REQ-SEC-008", "negative-control-sigterm-instead-of-sigkill",
        bad != linux_raw and bool(found),
        "replacing the group SIGKILL with SIGTERM is rejected by the timeout-kill oracle",
        f"mutation={bad != linux_raw}; problems={found[:4]}",
    )

    bad = preview_raw.replace(
        '.stderr(Stdio::piped())\n        .process_group(0)\n        .spawn()',
        '.stderr(Stdio::piped())\n        .spawn()',
    )
    found = sigkill_timeout_problems(
        production_rust(bad), bad, production_rust(linux_raw)
    )
    report.check(
        "REQ-SEC-008", "negative-control-no-process-group",
        bad != preview_raw and bool(found),
        "dropping process_group(0) from the helper spawn is rejected because the "
        "group kill would no longer cover the decoder",
        f"mutation={bad != preview_raw}; problems={found[:4]}",
    )

    bad = preview_raw.replace(
        'hics_fm_backend_local::linux::stop_child_group(&self.child);',
        'let _ = &self.child;',
        1,
    )
    found = sigkill_timeout_problems(
        production_rust(bad), bad, production_rust(linux_raw)
    )
    report.check(
        "REQ-SEC-008", "negative-control-no-group-kill",
        bad != preview_raw and bool(found),
        "removing stop_child_group from ChildGuard Drop is rejected",
        f"mutation={bad != preview_raw}; problems={found[:4]}",
    )

    bad = preview_raw.replace(
        'if let Err(error) = self.child.wait()',
        '',
        1,
    )
    found = sigkill_timeout_problems(
        production_rust(bad), bad, production_rust(linux_raw)
    )
    report.check(
        "REQ-SEC-008", "negative-control-no-reap",
        bad != preview_raw and bool(found),
        "removing the wait that reaps the killed child is rejected",
        f"mutation={bad != preview_raw}; problems={found[:4]}",
    )

    bad = preview_raw.replace(
        'if !self.reaped {',
        'if true {',
        1,
    )
    found = sigkill_timeout_problems(
        production_rust(bad), bad, production_rust(linux_raw)
    )
    report.check(
        "REQ-SEC-008", "negative-control-reaped-bypass",
        bad != preview_raw and bool(found),
        "removing the reaped guard from Drop is rejected",
        f"mutation={bad != preview_raw}; problems={found[:4]}",
    )

    bad = linux_raw.replace(
        'if pid > 1 {',
        'if pid > 0 {',
        1,
    )
    found = sigkill_timeout_problems(
        production_rust(preview_raw), preview_raw, production_rust(bad)
    )
    report.check(
        "REQ-SEC-008", "negative-control-broadcast-kill",
        bad != linux_raw and bool(found),
        "allowing a non-positive group-target guard is rejected by the killer oracle",
        f"mutation={bad != linux_raw}; problems={found[:4]}",
    )

    bad = preview_raw.replace(
        '"child must be reaped"',
        '"child gone"',
        1,
    )
    found = blocked_test_problems(bad)
    report.check(
        "REQ-SEC-008", "negative-control-weakened-reap-test",
        bad != preview_raw and bool(found),
        "weakening the blocked-helper test's reaped assertion is rejected",
        f"mutation={bad != preview_raw}; problems={found[:4]}",
    )

    bad = preview_raw.replace(
        'Err(rustix::io::Errno::SRCH)',
        'Err(rustix::io::Errno::INVAL)',
        1,
    )
    found = blocked_test_problems(bad)
    report.check(
        "REQ-SEC-008", "negative-control-weakened-esrch-test",
        bad != preview_raw and bool(found),
        "accepting a stale-PID error other than ESRCH in the blocked-helper test "
        "is rejected",
        f"mutation={bad != preview_raw}; problems={found[:4]}",
    )


def run(root: Path, report: Report, run_self_test: bool) -> None:
    preview_raw = preview_source(root)
    linux_raw = read_text(root / LINUX)
    preview = production_rust(preview_raw)
    linux = production_rust(linux_raw)

    problems = sigkill_timeout_problems(preview, preview_raw, linux)
    report.check(
        "REQ-SEC-008", "timeout-kills-helper-group-with-sigkill-and-reaps",
        not problems,
        "run_helper_observed and the bwrap probe spawn every helper as its own "
        "process group; the deadline branches return timeout without marking the "
        "child reaped; ChildGuard Drop under if !self.reaped calls stop_child_group "
        "before child.kill and child.wait; stop_child_group validates pid > 1 and "
        "sends libc::kill(-pid, libc::SIGKILL) with no SIGTERM; preview production "
        "text references no SIGTERM. Residual: source-and-test oracle; no live "
        "blocked-decoder timeout run in this script",
        "; ".join(problems[:10]),
    )

    problems = blocked_test_problems(preview_raw)
    report.check(
        "REQ-SEC-008", "blocked-helper-killed-and-reaped-at-deadline-test",
        not problems,
        "blocked_helper_is_killed_and_reaped_at_deadline creates a FIFO, runs a "
        "helper blocked in /bin/cat on it with a 100 ms deadline, asserts "
        'Err("timeout"), and checks test_kill_process(pid) returns ESRCH with '
        '"child must be reaped" so the killed helper was reaped before return',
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
            f"qa/sec-008/acceptance.py: {root} is not a hics-files checkout",
            file=sys.stderr,
        )
        return 2
    report = Report()
    run(root, report, not args.skip_self_test)
    return report.emit()


if __name__ == "__main__":
    sys.exit(main(sys.argv))
