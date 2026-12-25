#!/usr/bin/env python3
"""Independent acceptance for the isolated helper seccomp filter (REQ-SEC-003).

The oracle reads the real C++ helper and Rust regression-test sources in the
checkout.  It builds nothing, executes nothing and writes no files.  Comments
are stripped before checking production code; the Rust ``#[cfg(test)]`` module
is not removed because the real-helper regression test is part of the evidence,
but production checks never use the test module as a substitute.

The filter must be installed in the isolated preview helper, default to EPERM,
and deny exec/fork/clone (the CLONE_THREAD exception is allowed but not
required), sockets/connect, mount, ptrace and other dangerous syscalls.  The
oracle rejects unconditional allow entries for those calls.  A direct clone
allow rule is accepted only when it requires CLONE_THREAD on argument 0;
``clone3`` is never accepted.  The helper self-test is checked for its real
open/socket/fork probes and EPERM assertions, and the Rust test must launch the
real helper with ``--self-test-isolation`` and assert the readback.

Negative controls deliberately break the sources in memory and require the
same oracle functions to reject them.  ``--skip-self-test`` disables only those
in-memory mutations.

Usage:  python3 -B qa/sec-003/acceptance.py [--root DIR] [--skip-self-test]
Exit:   0 every check passed, 1 at least one FAIL/GAP, 2 bad arguments.
"""
from __future__ import annotations

import argparse
import re
import sys
from pathlib import Path

IDS = ("REQ-SEC-003",)

BUILD = "crates/hics-fm-qt/build.rs"
PREVIEW = "crates/hics-fm-qt/src/preview.rs"
DECODE = "crates/hics-fm-qt/cpp/preview_decode.cpp"

# Unconditional allowlist entries that would violate REQ-SEC-003 or the
# dangerous-syscall list in docs/spec/10-thumbnails-and-preview.md.  ``clone``
# is also listed so an entry in the unconditional array is rejected; the direct
# rule case is handled separately and requires a CLONE_THREAD condition.
FORBIDDEN = {
    # exec and process creation
    "execve", "execveat", "fork", "vfork", "clone", "clone3",
    # network
    "socket", "socketpair", "socketcall", "connect", "bind", "listen",
    "accept", "accept4",
    # filesystem and namespace operations the helper must not perform
    "mount", "umount2", "pivot_root", "chroot",
    "open", "openat", "openat2", "creat",
    "chmod", "fchmod", "fchmodat", "chown", "fchown", "lchown", "fchownat",
    "unlink", "unlinkat", "rename", "renameat", "renameat2",
    "link", "linkat", "symlink", "symlinkat", "unshare", "setns",
    # tracing, privilege and kernel surface
    "ptrace", "process_vm_readv", "process_vm_writev",
    "keyctl", "add_key", "request_key", "bpf", "perf_event_open",
    "userfaultfd", "kexec_load", "kexec_file_load",
    "init_module", "finit_module", "delete_module", "reboot",
    "setuid", "setgid", "setreuid", "setregid", "setresuid", "setresgid",
    "setgroups",
}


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
            f"SUMMARY sec-003: {self.passes} PASS, "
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


def compact(text: str) -> str:
    return re.sub(r"\s+", "", text)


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


def has_word(text: str, word: str) -> bool:
    return re.search(r"\b" + re.escape(word) + r"\b", text) is not None


def clone_rule_is_thread_only(args: list[str]) -> bool:
    """True when an allow rule for clone requires CLONE_THREAD in arg0."""
    if len(args) < 5:
        return False
    try:
        count = int(compact(args[3]))
    except ValueError:
        return False
    if count < 1:
        return False
    for comparator in args[4:4 + count]:
        comp = squash(comparator)
        match = re.fullmatch(r"SCMP_A0(?:_32|_64)?\s*\((.*)\)", comp, re.S)
        if not match:
            continue
        parts = split_top_level(match.group(1))
        if len(parts) < 2:
            continue
        op = compact(parts[0])
        if op == "SCMP_CMP_EQ" and has_word(parts[1], "CLONE_THREAD"):
            return True
        if op == "SCMP_CMP_MASKED_EQ" and len(parts) >= 3:
            if (has_word(parts[1], "CLONE_THREAD")
                    and has_word(parts[2], "CLONE_THREAD")):
                return True
    return False


# ---------------------------------------------------------------------------
# Production and regression-test checks
# ---------------------------------------------------------------------------

def seccomp_filter_problems(decode: str) -> list[str]:
    problems: list[str] = []
    body = cpp_definition_body(decode, r"\bbool\s+seccomp\s*\(\s*\)\s*\{")
    if not body:
        return ["seccomp() definition not found"]
    flat = squash(body)

    init_calls = call_arguments(body, "seccomp_init")
    if len(init_calls) != 1 or len(init_calls[0]) != 1:
        problems.append(
            f"expected exactly one seccomp_init(action), found {len(init_calls)} call(s)"
        )
    else:
        action = compact(init_calls[0][0])
        if action != "SCMP_ACT_ERRNO(EPERM)":
            problems.append(
                f"seccomp default action is {action or '<empty>'}, "
                "expected SCMP_ACT_ERRNO(EPERM)"
            )

    if not re.search(
        r"seccomp_attr_set\s*\(\s*ctx\s*,\s*SCMP_FLTATR_CTL_TSYNC\s*,\s*1\s*\)",
        body,
    ):
        problems.append("seccomp filter does not set SCMP_FLTATR_CTL_TSYNC=1")

    array_match = re.search(
        r"const\s+int\s+allowed\s*\[\s*\]\s*=\s*\{(?P<entries>.*?)\};",
        body,
        re.S,
    )
    allowed_names: list[str] = []
    if not array_match:
        problems.append("seccomp allowlist array not found")
    else:
        entries = array_match.group("entries")
        allowed_names = re.findall(
            r"SCMP_SYS\(\s*([A-Za-z0-9_]+)\s*\)", entries
        )
        remainder = re.sub(
            r"SCMP_SYS\(\s*[A-Za-z0-9_]+\s*\)", "", entries
        )
        remainder = re.sub(r"[\s,]", "", remainder)
        if remainder:
            problems.append(
                "seccomp allowlist contains a non-SCMP_SYS entry: "
                f"{remainder[:40]!r}"
            )
        if not allowed_names:
            problems.append("seccomp allowlist is empty")
        forbidden = [name for name in allowed_names if name in FORBIDDEN]
        if forbidden:
            problems.append(
                "seccomp allowlist unconditionally allows forbidden syscalls: "
                + ", ".join(forbidden)
            )

    if not re.search(
        r"for\s*\(\s*const\s+auto\s+syscall\s*:\s*allowed\s*\)", body
    ):
        problems.append("seccomp allowlist installation loop not found")
    loop_rule = (
        "if (seccomp_rule_add(ctx, SCMP_ACT_ALLOW, syscall, 0) != 0) "
        "{ seccomp_release(ctx); return false; }"
    )
    if loop_rule not in flat:
        problems.append(
            "allowlist entries are not installed with a checked "
            "SCMP_ACT_ALLOW rule"
        )

    for args in call_arguments(body, "seccomp_rule_add"):
        if len(args) < 4:
            problems.append("malformed seccomp_rule_add call")
            continue
        action = compact(args[1])
        syscall_expr = squash(args[2])
        if action != "SCMP_ACT_ALLOW":
            if not (action.startswith("SCMP_ACT_ERRNO(")
                    or action.startswith("SCMP_ACT_KILL")):
                problems.append(f"unrecognized seccomp action {action!r}")
            continue
        if syscall_expr == "syscall":
            continue
        match = re.fullmatch(
            r"SCMP_SYS\(\s*([A-Za-z0-9_]+)\s*\)", syscall_expr
        )
        if not match:
            problems.append(
                f"allow rule uses unrecognized syscall expression {syscall_expr!r}"
            )
            continue
        name = match.group(1)
        if name == "clone":
            if not clone_rule_is_thread_only(args):
                problems.append(
                    "seccomp allows clone without a CLONE_THREAD-only argument "
                    "condition"
                )
        elif name in FORBIDDEN:
            problems.append(f"seccomp allow rule includes forbidden syscall {name}")

    load_calls = call_arguments(body, "seccomp_load")
    if len(load_calls) != 1 or len(load_calls[0]) != 1:
        problems.append(
            f"expected exactly one seccomp_load(ctx), found {len(load_calls)} call(s)"
        )
    elif compact(load_calls[0][0]) != "ctx":
        problems.append("seccomp_load does not load the prepared filter context")

    if not re.search(
        r"const\s+bool\s+ok\s*=\s*seccomp_load\s*\(\s*ctx\s*\)\s*==\s*0\s*;",
        flat,
    ):
        problems.append("seccomp_load result is not checked with == 0")
    if not re.search(r"seccomp_release\s*\(\s*ctx\s*\)\s*;", flat):
        problems.append("seccomp() does not release the libseccomp context")
    if "return ok;" not in flat:
        problems.append("seccomp() does not return the seccomp_load result")

    init_at = body.find("seccomp_init")
    load_at = body.find("seccomp_load")
    last_rule_at = body.rfind("seccomp_rule_add")
    tsync_at = body.find("SCMP_FLTATR_CTL_TSYNC")
    if init_at >= 0 and load_at >= 0 and init_at > load_at:
        problems.append("seccomp_init runs after seccomp_load")
    if load_at >= 0 and last_rule_at > load_at:
        problems.append("seccomp_load runs before all allow rules are added")
    if tsync_at >= 0 and load_at >= 0 and tsync_at > load_at:
        problems.append("SCMP_FLTATR_CTL_TSYNC is set after seccomp_load")
    return problems


def installation_problems(decode: str, build_raw: str) -> list[str]:
    problems: list[str] = []
    main = cpp_definition_body(decode, r"\bint\s+main\s*\([^)]*\)\s*\{")
    if not main:
        problems.append("main() definition not found")
    else:
        filtered = re.search(
            r"const\s+bool\s+filtered\s*=\s*seccomp\s*\(\s*\)\s*;", main
        )
        fail_closed = re.search(
            r'if\s*\(\s*!\s*filtered\s*\|\|\s*!\s*landlocked\s*\)\s*return\s+error\s*\(\s*'
            r'"sandbox_failed"\s*\)\s*;',
            main,
        )
        input_opened = re.search(r"input\.open\s*\(\s*STDIN_FILENO\s*,", main)
        reader_read = re.search(r"reader\.read\s*\(\s*\)", main)
        if not filtered:
            problems.append("main does not install seccomp() into `filtered`")
        if not fail_closed:
            problems.append(
                'main lacks the fail-closed `if (!filtered || !landlocked) return '
                'error("sandbox_failed");` check'
            )
        if not input_opened:
            problems.append("helper no longer opens the inherited STDIN_FILENO input")
        if not reader_read:
            problems.append("helper no longer decodes through reader.read()")
        if filtered and fail_closed and input_opened:
            if not (filtered.start() < fail_closed.start() < input_opened.start()):
                problems.append(
                    "seccomp installation/fail-closed check is not ordered before "
                    "opening the untrusted input"
                )
        if fail_closed and reader_read and reader_read.start() < fail_closed.start():
            problems.append(
                "reader.read() runs before the fail-closed seccomp check"
            )

    build = squash(production_rust(build_raw))
    for token in ("preview_decode.cpp", "hics-fm-preview", '.probe("libseccomp")'):
        if token not in build:
            problems.append(f"Qt build does not retain {token!r} for the helper")
    return problems


def self_test_problems(decode: str) -> list[str]:
    problems: list[str] = []
    main = cpp_definition_body(decode, r"\bint\s+main\s*\([^)]*\)\s*\{")
    if not main:
        problems.append("main() definition not found for the isolation self-test")
    else:
        flat_main = squash(main)
        if '"--self-test-isolation"' not in flat_main:
            problems.append("helper does not recognize --self-test-isolation")
        if ("if (testing) return isolationTest(landlocked, filtered, "
            "landlockFileDenied);") not in flat_main:
            problems.append("--self-test-isolation does not invoke isolationTest")

    body = cpp_definition_body(
        decode, r"\bint\s+isolationTest\s*\([^)]*\)\s*\{"
    )
    if not body:
        problems.append("isolationTest() definition not found")
        return problems
    flat = squash(body)
    tokens = (
        'const int fd = ::open("/etc/passwd", O_RDONLY | O_CLOEXEC);',
        "::socket(AF_INET, SOCK_STREAM | SOCK_CLOEXEC, 0)",
        "const auto child = filtered ? ::fork() : -1;",
        '{"fileDenied", fd < 0 && (fileError == EACCES || fileError == EPERM)}',
        '{"networkDenied", socket < 0 && socketError == EPERM}',
        '{"forkDenied", child < 0 && forkError == EPERM}',
        '{"seccomp", filtered}',
        'QByteArray("D") + QJsonDocument(report).toJson(QJsonDocument::Compact)',
    )
    for token in tokens:
        if token not in flat:
            problems.append(f"isolation self-test missing {token!r}")
    return problems


def regression_test_problems(preview_raw: str) -> list[str]:
    problems: list[str] = []
    name = "real_helper_denies_file_network_and_process_creation"
    body = squash(fn_body(strip_comments(preview_raw), name))
    if not body:
        return [f"regression test {name} not found"]
    tokens = (
        "helper_path()",
        '&["--self-test-isolation"]',
        "run_helper_observed(",
        "isolation_header(&bytes)",
        'isolation.contains("seccomp")',
        'assert_eq!(report["fileDenied"], true);',
        'assert_eq!(report["networkDenied"], true);',
        'assert_eq!(report["forkDenied"], true);',
    )
    for token in tokens:
        if token not in body:
            problems.append(f"{name} missing {token!r}")
    return problems


# ---------------------------------------------------------------------------
# Negative controls: deliberately break the sources in memory and require the
# same oracle functions to reject them.
# ---------------------------------------------------------------------------

def self_tests(root: Path, report: Report) -> None:
    build_raw = read_text(root / BUILD)
    preview_raw = preview_source(root)
    decode_raw = read_text(root / DECODE)

    bad = decode_raw.replace(
        "SCMP_ACT_ERRNO(EPERM)", "SCMP_ACT_ALLOW", 1
    )
    found = seccomp_filter_problems(production_cpp(bad))
    report.check(
        "REQ-SEC-003", "negative-control-default-eperm",
        bad != decode_raw and bool(found),
        "changing the seccomp default action from EPERM to allow is rejected",
        f"mutation={bad != decode_raw}; problems={found[:4]}",
    )

    array_anchor = "SCMP_SYS(sched_yield) };"
    for label, syscall in (
        ("execve", "execve"),
        ("fork", "fork"),
        ("clone", "clone"),
        ("socket", "socket"),
        ("mount", "mount"),
        ("ptrace", "ptrace"),
    ):
        bad = decode_raw.replace(
            array_anchor,
            f"SCMP_SYS(sched_yield), SCMP_SYS({syscall}) }};",
            1,
        )
        found = seccomp_filter_problems(production_cpp(bad))
        report.check(
            "REQ-SEC-003", f"negative-control-allowlist-{label}",
            bad != decode_raw and bool(found),
            f"adding unconditional {syscall} to the seccomp allowlist is rejected",
            f"mutation={bad != decode_raw}; problems={found[:4]}",
        )

    bad = decode_raw.replace(
        "const bool ok = seccomp_load(ctx) == 0;",
        "const bool ok = true;",
        1,
    )
    found = seccomp_filter_problems(production_cpp(bad))
    report.check(
        "REQ-SEC-003", "negative-control-load-failure-ignored",
        bad != decode_raw and bool(found),
        "ignoring the seccomp_load result is rejected by the filter oracle",
        f"mutation={bad != decode_raw}; problems={found[:4]}",
    )

    bad = decode_raw.replace(
        'if (!filtered || !landlocked) return error("sandbox_failed");',
        'if (!landlocked) return error("sandbox_failed");',
        1,
    )
    found = installation_problems(production_cpp(bad), build_raw)
    report.check(
        "REQ-SEC-003", "negative-control-fail-open-decode",
        bad != decode_raw and bool(found),
        "decoding when filtered is false is rejected by the installation oracle",
        f"mutation={bad != decode_raw}; problems={found[:4]}",
    )

    bad = decode_raw.replace(
        "SCMP_FLTATR_CTL_TSYNC", "SCMP_FLTATR_CTL_NNP", 1
    )
    found = seccomp_filter_problems(production_cpp(bad))
    report.check(
        "REQ-SEC-003", "negative-control-no-tsync",
        bad != decode_raw and bool(found),
        "removing SCMP_FLTATR_CTL_TSYNC from the filter setup is rejected",
        f"mutation={bad != decode_raw}; problems={found[:4]}",
    )

    bad = decode_raw.replace(
        '{"networkDenied", socket < 0 && socketError == EPERM}',
        '{"networkDenied", socket < 0}',
        1,
    )
    found = self_test_problems(production_cpp(bad))
    report.check(
        "REQ-SEC-003", "negative-control-weakened-network-selftest",
        bad != decode_raw and bool(found),
        "accepting any socket failure instead of EPERM in the self-test is rejected",
        f"mutation={bad != decode_raw}; problems={found[:4]}",
    )

    bad = preview_raw.replace(
        'assert_eq!(report["networkDenied"], true);',
        'assert_eq!(report["networkDenied"], report["networkDenied"]);',
        1,
    )
    found = regression_test_problems(bad)
    report.check(
        "REQ-SEC-003", "negative-control-weakened-regression-assertion",
        bad != preview_raw and bool(found),
        "removing the real-helper test's networkDenied assertion is rejected",
        f"mutation={bad != preview_raw}; problems={found[:4]}",
    )

    flag_anchor = "    for (const int flag : {F_GETFL, F_GETFD, F_SETFD}) {"
    injected = (
        "    if (seccomp_rule_add(ctx, SCMP_ACT_ALLOW, SCMP_SYS(clone), 1,\n"
        "            SCMP_A0_64(SCMP_CMP_MASKED_EQ, CLONE_THREAD, @VALUE@)) != 0) "
        "{ seccomp_release(ctx); return false; }\n"
    )
    bad = decode_raw.replace(
        flag_anchor, injected.replace("@VALUE@", "0") + flag_anchor, 1
    )
    found = seccomp_filter_problems(production_cpp(bad))
    report.check(
        "REQ-SEC-003", "negative-control-clone-non-thread-condition",
        bad != decode_raw and bool(found),
        "a clone allow rule that requires the absence of CLONE_THREAD is rejected",
        f"mutation={bad != decode_raw}; problems={found[:4]}",
    )

    good = decode_raw.replace(
        flag_anchor, injected.replace("@VALUE@", "CLONE_THREAD") + flag_anchor, 1
    )
    found = seccomp_filter_problems(production_cpp(good))
    report.check(
        "REQ-SEC-003", "self-test-clone-thread-exception",
        good != decode_raw and not found,
        "a clone allow rule restricted to CLONE_THREAD is accepted by the "
        "thread-exception oracle",
        f"mutation={good != decode_raw}; problems={found[:4]}",
    )


def run(root: Path, report: Report, run_self_test: bool) -> None:
    build_raw = read_text(root / BUILD)
    preview_raw = preview_source(root)
    decode_raw = read_text(root / DECODE)
    decode = production_cpp(decode_raw)

    problems = seccomp_filter_problems(decode)
    report.check(
        "REQ-SEC-003", "seccomp-default-eperm-and-forbidden-syscalls",
        not problems,
        "seccomp() initializes with SCMP_ACT_ERRNO(EPERM); the zero-argument "
        "SCMP_ACT_ALLOW allowlist contains only bounded-decoder syscalls and no "
        "execve/execveat, fork/vfork, socket/socketpair/connect/bind/listen/accept, "
        "mount/umount2/pivot_root/chroot, ptrace or the additional dangerous "
        "open/metadata/privilege/tracing/kernel syscalls named by the oracle; the "
        "only direct allow rules are the fd-0 statx check and fcntl flags; "
        "SCMP_FLTATR_CTL_TSYNC is set, seccomp_load(ctx) == 0 is returned, and no "
        "clone/clone3 rule is installed (stricter than the CLONE_THREAD exception; "
        "a clone allow is accepted only when arg0 requires CLONE_THREAD)",
        "; ".join(problems[:12]),
    )

    problems = installation_problems(decode, build_raw)
    report.check(
        "REQ-SEC-003", "seccomp-installed-before-decode-and-fail-closed",
        not problems,
        "main installs seccomp() into `filtered`, returns error(\"sandbox_failed\") "
        "before opening STDIN_FILENO or calling reader.read() when filtering failed, "
        "and the Qt build compiles preview_decode.cpp as hics-fm-preview with a "
        "libseccomp>=2.5 pkg-config probe. Residual: source oracle, not a runtime "
        "test of the fail-closed branch",
        "; ".join(problems[:10]),
    )

    problems = self_test_problems(decode)
    report.check(
        "REQ-SEC-003", "isolation-self-test-reads-back-denials",
        not problems,
        "the helper recognizes --self-test-isolation and runs isolationTest with "
        "the actual filtered flag; the self-test performs open(/etc/passwd), "
        "AF_INET SOCK_STREAM socket and fork probes, reports seccomp=filtered, "
        "requires EPERM for networkDenied/forkDenied (EACCES or EPERM for "
        "fileDenied), and emits the D+JSON report. Residual: the self-test probes "
        "file, socket and fork only; execve, clone, mount, ptrace and other denied "
        "calls rest on the static allowlist, not a runtime probe",
        "; ".join(problems[:10]),
    )

    problems = regression_test_problems(preview_raw)
    report.check(
        "REQ-SEC-003", "real-helper-seccomp-regression-test",
        not problems,
        "real_helper_denies_file_network_and_process_creation runs the real "
        "helper through helper_path()/run_helper_observed with "
        "--self-test-isolation, parses isolation_header(&bytes), requires seccomp "
        "in the reported isolation and asserts fileDenied, networkDenied and "
        "forkDenied are true. Residual: unit-test source evidence, not a unittest "
        "run in this script",
        "; ".join(problems[:10]),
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
            f"qa/sec-003/acceptance.py: {root} is not a hics-files checkout",
            file=sys.stderr,
        )
        return 2
    report = Report()
    run(root, report, not args.skip_self_test)
    return report.emit()


if __name__ == "__main__":
    sys.exit(main(sys.argv))
