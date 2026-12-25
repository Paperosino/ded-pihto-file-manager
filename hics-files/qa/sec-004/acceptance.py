#!/usr/bin/env python3
"""Independent acceptance for helper Landlock confinement (REQ-SEC-004).

The oracle reads the real C++ helper and the Rust regression-test source in the
checkout.  It builds nothing, executes nothing and writes no files.  Comments
are stripped before production checks; the Rust ``#[cfg(test)]`` module is not
removed because the real-helper test is part of the evidence, but no production
check uses the test module in place of production code.

Requirement (docs/spec/20-security.md, REQ-SEC-004): the isolated decoder helper
MUST apply Landlock to restrict filesystem access to the inherited input; on the
minimum kernel 6.18 Landlock is mandatory, not an optional layer.  The oracle
checks that the helper's ruleset handles every filesystem right, installs no
path-beneath grants (so no external path becomes readable), sets
PR_SET_NO_NEW_PRIVS, restricts itself, closes the ruleset descriptor and
returns the real result.  It also checks the ABI probe requires ABI >= 6 and
keeps ABI-gated rights (REFER, TRUNCATE, IOCTL_DEV, RESOLVE_UNIX), that
production refuses to decode with sandbox_failed when Landlock (or seccomp) is
unavailable instead of falling back to a weaker isolation level, honest
reporting in the isolation header, the self-test that opens /etc/passwd and
requires EACCES under Landlock, and the Rust test that launches the real helper
and asserts landlockFileDenied.

Negative controls deliberately break the sources in memory and require the
same oracle functions to reject them.  ``--skip-self-test`` disables only those
in-memory mutations.

Usage:  python3 -B qa/sec-004/acceptance.py [--root DIR] [--skip-self-test]
Exit:   0 every check passed, 1 at least one FAIL/GAP, 2 bad arguments.
"""
from __future__ import annotations

import argparse
import re
import sys
from pathlib import Path

IDS = ("REQ-SEC-004",)

PREVIEW = "crates/hics-fm-qt/src/preview.rs"
DECODE = "crates/hics-fm-qt/cpp/preview_decode.cpp"

BASE_FS_BITS = (
    "LANDLOCK_ACCESS_FS_EXECUTE",
    "LANDLOCK_ACCESS_FS_WRITE_FILE",
    "LANDLOCK_ACCESS_FS_READ_FILE",
    "LANDLOCK_ACCESS_FS_READ_DIR",
    "LANDLOCK_ACCESS_FS_REMOVE_DIR",
    "LANDLOCK_ACCESS_FS_REMOVE_FILE",
    "LANDLOCK_ACCESS_FS_MAKE_CHAR",
    "LANDLOCK_ACCESS_FS_MAKE_DIR",
    "LANDLOCK_ACCESS_FS_MAKE_REG",
    "LANDLOCK_ACCESS_FS_MAKE_SOCK",
    "LANDLOCK_ACCESS_FS_MAKE_FIFO",
    "LANDLOCK_ACCESS_FS_MAKE_BLOCK",
    "LANDLOCK_ACCESS_FS_MAKE_SYM",
)

GATED_FS_BITS = (
    "LANDLOCK_ACCESS_FS_REFER",
    "LANDLOCK_ACCESS_FS_TRUNCATE",
    "LANDLOCK_ACCESS_FS_IOCTL_DEV",
    "LANDLOCK_ACCESS_FS_RESOLVE_UNIX",
)

PATH_GRANT_TOKENS = (
    "LANDLOCK_RULE_PATH_BENEATH",
    "landlock_path_beneath_attr",
    "landlock_add_rule",
    "SYS_landlock_add_rule",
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
            f"SUMMARY sec-004: {self.passes} PASS, "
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


def production_cpp(text: str) -> str:
    return strip_comments(text)


# ---------------------------------------------------------------------------
# Production checks
# ---------------------------------------------------------------------------

def ruleset_problems(decode: str) -> list[str]:
    """Landlock ruleset must confine the helper to inherited descriptors."""
    problems: list[str] = []
    body = cpp_definition_body(decode, r"\bbool\s+landlock\s*\(\s*\)\s*\{")
    if not body:
        return ["landlock() definition not found"]
    flat = squash(body)

    if "landlock_ruleset_attr attr{};" not in flat:
        problems.append("landlock() does not declare a zeroed landlock_ruleset_attr")

    assignment = re.search(r"attr\.handled_access_fs = ([^;]*);", flat)
    if not assignment:
        problems.append("landlock() does not set attr.handled_access_fs")
    else:
        handled = assignment.group(1)
        for bit in BASE_FS_BITS:
            if bit not in handled:
                problems.append(
                    f"handled_access_fs base expression omits {bit}"
                )
        for bit in GATED_FS_BITS:
            if bit in handled:
                problems.append(
                    f"handled_access_fs base expression unconditionally requests {bit}"
                )

    rules = (
        "const int rules = int(::syscall(SYS_landlock_create_ruleset, "
        "&attr, sizeof(attr), 0));"
    )
    if rules not in flat:
        problems.append("landlock() does not create a ruleset from &attr")
    for token, label in (
        ("if (rules < 0) return false;", "ruleset-creation failure is not fail-closed"),
        (
            "const bool ok = ::prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) == 0 "
            "&& ::syscall(SYS_landlock_restrict_self, rules, 0) == 0;",
            "PR_SET_NO_NEW_PRIVS/landlock_restrict_self success is not checked",
        ),
        ("::close(rules);", "the ruleset descriptor is not closed"),
        ("return ok;", "landlock() does not return the actual restriction result"),
    ):
        if token not in flat:
            problems.append(f"{label}: missing {token!r}")

    # The ruleset must intentionally have no path-beneath grants.  With all
    # filesystem rights handled and zero rules, only already-open descriptors
    # (the inherited stdin input, stdout, and plumbing) remain usable; no
    # external path can be opened or read.
    for token in PATH_GRANT_TOKENS:
        if token in decode:
            problems.append(
                f"helper grants a path-beneath Landlock rule ({token}); "
                "external paths would become readable"
            )

    order = (
        ("ABI probe", flat.find("LANDLOCK_CREATE_RULESET_VERSION")),
        ("ruleset creation", flat.find("const int rules =")),
        ("ruleset failure check", flat.find("if (rules < 0) return false;")),
        ("PR_SET_NO_NEW_PRIVS", flat.find("PR_SET_NO_NEW_PRIVS")),
        ("landlock_restrict_self", flat.find("SYS_landlock_restrict_self")),
        ("ruleset close", flat.find("::close(rules);")),
    )
    if all(position >= 0 for _, position in order):
        positions = [position for _, position in order]
        if positions != sorted(positions) or len(set(positions)) != len(positions):
            problems.append(
                "landlock() order is not probe -> create -> check -> no_new_privs "
                "-> restrict_self -> close: "
                + ", ".join(f"{label}={position}" for label, position in order)
            )

    main = cpp_definition_body(decode, r"\bint\s+main\s*\([^)]*\)\s*\{")
    if not main:
        problems.append("main() definition not found")
    else:
        flat_main = squash(main)
        for token in (
            "const bool landlocked = landlock();",
            "if (!input.open(STDIN_FILENO, QIODevice::ReadOnly, "
            "QFileDevice::DontCloseHandle)) return error(\"read_failed\");",
        ):
            if token not in flat_main:
                problems.append(f"main() missing {token!r}")
        landlock_at = flat_main.find("const bool landlocked = landlock();")
        open_at = flat_main.find("input.open(STDIN_FILENO")
        if not (0 <= landlock_at < open_at):
            problems.append(
                "landlock() is not installed before opening the inherited STDIN input "
                f"(landlock={landlock_at}, input_open={open_at})"
            )
    if "setFileName" in decode:
        problems.append(
            "helper refers to setFileName; the input must be the inherited "
            "descriptor, not a path reopened after Landlock"
        )
    return problems


def abi_fallback_problems(decode: str) -> list[str]:
    """Landlock requires ABI >= 6; ABI-gated rights and honest header stay."""
    problems: list[str] = []
    body = cpp_definition_body(decode, r"\bbool\s+landlock\s*\(\s*\)\s*\{")
    if not body:
        return ["landlock() definition not found"]
    flat = squash(body)

    for token, label in (
        (
            "const long abi = ::syscall(SYS_landlock_create_ruleset, nullptr, 0, "
            "LANDLOCK_CREATE_RULESET_VERSION);",
            "Landlock ABI is not probed with LANDLOCK_CREATE_RULESET_VERSION",
        ),
        (
            "if (abi < 6) return false;",
            "Landlock ABI < 6 (minimum kernel 6.18 is ABI >= 6) does not return false",
        ),
        (
            "if (abi >= 2) attr.handled_access_fs |= LANDLOCK_ACCESS_FS_REFER;",
            "REFER is not gated on Landlock ABI >= 2",
        ),
        (
            "if (abi >= 3) attr.handled_access_fs |= LANDLOCK_ACCESS_FS_TRUNCATE;",
            "TRUNCATE is not gated on Landlock ABI >= 3",
        ),
        (
            "if (abi >= 5) attr.handled_access_fs |= LANDLOCK_ACCESS_FS_IOCTL_DEV;",
            "IOCTL_DEV is not gated on Landlock ABI >= 5",
        ),
        (
            "if (abi >= 9) attr.handled_access_fs |= "
            "LANDLOCK_ACCESS_FS_RESOLVE_UNIX;",
            "RESOLVE_UNIX is not gated on Landlock ABI >= 9",
        ),
        ("if (rules < 0) return false;", "ruleset creation failure is not returned"),
    ):
        if token not in flat:
            problems.append(f"{label}: missing {token!r}")

    assignment = re.search(r"attr\.handled_access_fs = ([^;]*);", flat)
    if assignment:
        handled = assignment.group(1)
        for bit in GATED_FS_BITS:
            if bit in handled:
                problems.append(
                    f"ABI-gated {bit} is requested unconditionally and would fail "
                    "on an older Landlock ABI"
                )

    for header in ("#include <linux/landlock.h>", "#include <sys/syscall.h>"):
        if header not in decode:
            problems.append(f"helper does not include {header}")

    main = cpp_definition_body(decode, r"\bint\s+main\s*\([^)]*\)\s*\{")
    if not main:
        problems.append("main() definition not found")
    else:
        flat_main = squash(main)
        for token, label in (
            (
                "const bool landlocked = landlock();",
                "main() does not keep the actual landlock() result",
            ),
            (
                "if (landlocked) { if (!isolation.isEmpty()) isolation += '+'; "
                'isolation += "landlock"; }',
                "the isolation header does not add landlock only when it was applied",
            ),
            (
                "if (isolation.isEmpty()) isolation = \"none\";",
                "the isolation header invents a level instead of reporting none",
            ),
            (
                'QByteArray("S:") + isolation',
                "the helper does not emit the actual isolation header",
            ),
        ):
            if token not in flat_main:
                problems.append(f"{label}: missing {token!r}")
        if flat_main.count('isolation += "landlock"') != 1:
            problems.append(
                "landlock is added to the isolation header more than once or not at all"
            )
    return problems


FAIL_CLOSED_GUARD = (
    'if (!filtered || !landlocked) return error("sandbox_failed");'
)


def fail_closed_problems(decode: str) -> list[str]:
    """Production must refuse to decode when Landlock is unavailable."""
    problems: list[str] = []
    main = cpp_definition_body(decode, r"\bint\s+main\s*\([^)]*\)\s*\{")
    if not main:
        return ["main() definition not found"]
    flat_main = squash(main)

    for token, label in (
        (
            "const bool landlocked = landlock();",
            "main() does not keep the actual landlock() result",
        ),
        (
            "const bool filtered = seccomp();",
            "main() does not keep the actual seccomp() result",
        ),
        (
            "if (testing) return isolationTest(landlocked, filtered, landlockFileDenied);",
            "the self-test does not return before the production fail-closed guard",
        ),
    ):
        if token not in flat_main:
            problems.append(f"{label}: missing {token!r}")

    guard_count = flat_main.count(FAIL_CLOSED_GUARD)
    if guard_count != 1:
        problems.append(
            "main() must contain exactly one fail-closed guard "
            f"`{FAIL_CLOSED_GUARD}`; found {guard_count}"
        )

    positions = (
        ("landlock() result", flat_main.find("const bool landlocked = landlock();")),
        ("seccomp() result", flat_main.find("const bool filtered = seccomp();")),
        ("self-test return", flat_main.find("if (testing) return isolationTest(")),
        ("fail-closed guard", flat_main.find(FAIL_CLOSED_GUARD)),
        ("STDIN input open", flat_main.find("input.open(STDIN_FILENO")),
    )
    if all(position >= 0 for _, position in positions):
        labels = {label: position for label, position in positions}
        if not (
            labels["landlock() result"]
            < labels["seccomp() result"]
            < labels["fail-closed guard"]
            < labels["STDIN input open"]
        ):
            problems.append(
                "the fail-closed guard must run after Landlock/seccomp installation "
                "and before opening the inherited STDIN input: "
                + ", ".join(f"{label}={position}" for label, position in positions)
            )
        if not labels["self-test return"] < labels["fail-closed guard"]:
            problems.append(
                "the fail-closed guard runs before the self-test branch; the "
                "self-test could no longer report landlock=false honestly"
            )
    return problems


def self_test_problems(decode: str) -> list[str]:
    """Self-test must observe Landlock denial of /etc/passwd and report it."""
    problems: list[str] = []
    main = cpp_definition_body(decode, r"\bint\s+main\s*\([^)]*\)\s*\{")
    if not main:
        return ["main() definition not found"]
    flat_main = squash(main)

    for token in (
        'const bool testing = argc == 2 && QByteArray(argv[1]) == '
        '"--self-test-isolation";',
        "const bool landlocked = landlock();",
        "bool landlockFileDenied = false;",
        "if (testing) return isolationTest(landlocked, filtered, landlockFileDenied);",
    ):
        if token not in flat_main:
            problems.append(f"main() missing {token!r}")

    probe = block_from_marker(main, "if (testing && landlocked)")
    if not probe:
        problems.append(
            "main() has no `if (testing && landlocked)` Landlock self-test probe"
        )
    else:
        flat_probe = squash(probe)
        for token in (
            "errno = 0;",
            'const int probe = ::open("/etc/passwd", O_RDONLY | O_CLOEXEC);',
            "landlockFileDenied = probe < 0 && errno == EACCES;",
            "if (probe >= 0) ::close(probe);",
        ):
            if token not in flat_probe:
                problems.append(f"Landlock self-test probe missing {token!r}")

    landlock_at = flat_main.find("const bool landlocked = landlock();")
    probe_at = flat_main.find("if (testing && landlocked)")
    seccomp_at = flat_main.find("const bool filtered = seccomp();")
    if not (0 <= landlock_at < probe_at < seccomp_at):
        problems.append(
            "the Landlock probe is not run after landlock() and before seccomp(); "
            f"an EACCES cannot then be attributed to Landlock "
            f"(landlock={landlock_at}, probe={probe_at}, seccomp={seccomp_at})"
        )

    iso = cpp_definition_body(decode, r"\bint\s+isolationTest\s*\([^)]*\)\s*\{")
    if not iso:
        problems.append("isolationTest() definition not found")
    else:
        flat_iso = squash(iso)
        for token in (
            'const int fd = ::open("/etc/passwd", O_RDONLY | O_CLOEXEC);',
            '{"landlock", landlocked}',
            '{"seccomp", filtered}',
            '{"landlockFileDenied", landlockFileDenied}',
            '{"fileDenied", fd < 0 && (fileError == EACCES || fileError == EPERM)}',
            'QByteArray("D") + QJsonDocument(report).toJson(QJsonDocument::Compact)',
        ):
            if token not in flat_iso:
                problems.append(f"isolationTest() missing {token!r}")
    return problems


def regression_test_problems(preview_raw: str) -> list[str]:
    problems: list[str] = []
    name = "real_helper_denies_file_network_and_process_creation"
    clean = strip_comments(preview_raw)
    match = re.search(r"\bfn\s+" + re.escape(name) + r"\s*\(", clean)
    if not match:
        return [f"regression test {name} not found"]
    attrs = clean[max(0, match.start() - 250):match.start()]
    if not re.search(r"#\[(?:tokio::)?test\]", attrs):
        problems.append(f"{name} is not marked #[test]/#[tokio::test]")
    if re.search(r"#\[ignore(?:\([^)]*\))?\]", attrs):
        problems.append(f"{name} is ignored")
    body = squash(fn_body(clean, name))
    if not body:
        return problems + [f"regression test {name} body not found"]
    for token in (
        "helper_path()",
        '&["--self-test-isolation"]',
        "run_helper_observed(",
        "isolation_header(&bytes)",
        'if report["landlock"] == true { '
        'assert_eq!(report["landlockFileDenied"], true); }',
    ):
        if token not in body:
            problems.append(f"{name} missing {token!r}")
    return problems


# ---------------------------------------------------------------------------
# Negative controls: deliberately break the sources in memory and require the
# same oracle functions to reject them.
# ---------------------------------------------------------------------------

def self_tests(root: Path, report: Report) -> None:
    decode_raw = read_text(root / DECODE)
    preview_raw = preview_source(root)

    def reject_decode(label: str, bad: str, oracle, pass_detail: str) -> None:
        found = oracle(production_cpp(bad)) if bad != decode_raw else []
        report.check(
            "REQ-SEC-004", f"negative-control-{label}",
            bad != decode_raw and bool(found),
            pass_detail,
            f"mutation={bad != decode_raw}; problems={found[:4]}",
        )

    bad = decode_raw.replace("| LANDLOCK_ACCESS_FS_READ_FILE ", "", 1)
    reject_decode(
        "ruleset-omits-read-file", bad, ruleset_problems,
        "removing LANDLOCK_ACCESS_FS_READ_FILE from handled_access_fs is rejected",
    )

    anchor = "    const bool ok = ::prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) == 0"
    injected = (
        "    landlock_path_beneath_attr granted{}; (void)::syscall("
        "SYS_landlock_add_rule, rules, LANDLOCK_RULE_PATH_BENEATH, &granted, 0);\n"
    )
    bad = decode_raw.replace(anchor, injected + anchor, 1)
    reject_decode(
        "ruleset-path-beneath-grant", bad, ruleset_problems,
        "adding a path-beneath grant that makes an external path readable is rejected",
    )

    bad = decode_raw.replace(
        "::prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) == 0", "true", 1
    )
    reject_decode(
        "ruleset-no-new-privs-removed", bad, ruleset_problems,
        "dropping PR_SET_NO_NEW_PRIVS from the Landlock restriction is rejected",
    )

    bad = decode_raw.replace(
        "::syscall(SYS_landlock_restrict_self, rules, 0) == 0", "true", 1
    )
    reject_decode(
        "ruleset-restrict-self-removed", bad, ruleset_problems,
        "dropping landlock_restrict_self while still reporting success is rejected",
    )

    bad = decode_raw.replace("::close(rules);", "", 1)
    reject_decode(
        "ruleset-fd-leak", bad, ruleset_problems,
        "not closing the Landlock ruleset descriptor is rejected",
    )

    bad = decode_raw.replace(
        "if (abi < 6) return false;", "if (abi < 6) return true;", 1
    )
    reject_decode(
        "abi-below-6-claims-success", bad, abi_fallback_problems,
        "reporting Landlock success when the ABI is below 6 is rejected",
    )

    bad = decode_raw.replace(
        "if (abi < 6) return false;", "if (abi < 1) return false;", 1
    )
    reject_decode(
        "abi-minimum-lowered-below-6", bad, abi_fallback_problems,
        "accepting Landlock ABI < 6 instead of the mandatory minimum ABI 6 "
        "is rejected",
    )

    bad = decode_raw.replace(
        "if (abi >= 3) attr.handled_access_fs |= LANDLOCK_ACCESS_FS_TRUNCATE;",
        "", 1,
    )
    reject_decode(
        "abi-missing-truncate-gate", bad, abi_fallback_problems,
        "removing the ABI-gated TRUNCATE right is rejected",
    )

    bad = decode_raw.replace(
        "if (abi >= 2) attr.handled_access_fs |= LANDLOCK_ACCESS_FS_REFER;",
        "attr.handled_access_fs |= LANDLOCK_ACCESS_FS_REFER;", 1,
    )
    reject_decode(
        "abi-ungated-refer", bad, abi_fallback_problems,
        "requesting REFER unconditionally instead of only on ABI >= 2 is rejected",
    )

    bad = decode_raw.replace(
        'if (!filtered || !landlocked) return error("sandbox_failed");', "", 1
    )
    reject_decode(
        "fail-closed-guard-removed", bad, fail_closed_problems,
        "continuing production decode without Landlock when the fail-closed "
        "guard is removed is rejected",
    )

    bad = decode_raw.replace(
        'if (!filtered || !landlocked) return error("sandbox_failed");',
        'if (!filtered) return error("sandbox_failed");', 1,
    )
    reject_decode(
        "fail-closed-ignores-landlock", bad, fail_closed_problems,
        "a production guard that fails closed only for seccomp but continues "
        "when landlock is false is rejected",
    )

    guard = 'if (!filtered || !landlocked) return error("sandbox_failed");'
    open_token = (
        "if (!input.open(STDIN_FILENO, QIODevice::ReadOnly, "
        'QFileDevice::DontCloseHandle)) return error("read_failed");'
    )
    bad = decode_raw.replace(guard, "", 1).replace(
        open_token, open_token + "\n    " + guard, 1
    )
    reject_decode(
        "fail-closed-guard-after-input-open", bad, fail_closed_problems,
        "moving the fail-closed guard after opening the inherited input is rejected",
    )

    bad = decode_raw.replace(
        "landlockFileDenied = probe < 0 && errno == EACCES;",
        "landlockFileDenied = true;", 1,
    )
    reject_decode(
        "selftest-claims-landlock-denial", bad, self_test_problems,
        "claiming landlockFileDenied without observing open failure + EACCES is rejected",
    )

    bad = decode_raw.replace(
        '{"landlockFileDenied", landlockFileDenied}',
        '{"landlockFileDenied", true}', 1,
    )
    reject_decode(
        "selftest-hardcodes-landlock-report", bad, self_test_problems,
        "hardcoding landlockFileDenied=true in the self-test report is rejected",
    )

    bad = decode_raw.replace(
        "if (landlocked) { if (!isolation.isEmpty()) isolation += '+'; "
        'isolation += "landlock"; }',
        "if (true) { if (!isolation.isEmpty()) isolation += '+'; "
        'isolation += "landlock"; }',
        1,
    )
    reject_decode(
        "isolation-claims-landlock-unconditionally", bad, abi_fallback_problems,
        "reporting landlock in the isolation header without a successful "
        "landlock() call is rejected",
    )

    bad = preview_raw.replace(
        'assert_eq!(report["landlockFileDenied"], true);',
        'assert_eq!(report["landlockFileDenied"], report["landlockFileDenied"]);',
        1,
    )
    found = regression_test_problems(bad) if bad != preview_raw else []
    report.check(
        "REQ-SEC-004", "negative-control-weakened-landlock-regression-assertion",
        bad != preview_raw and bool(found),
        "weakening the real-helper test's landlockFileDenied assertion is rejected",
        f"mutation={bad != preview_raw}; problems={found[:4]}",
    )


# ---------------------------------------------------------------------------
# Run
# ---------------------------------------------------------------------------

def run(root: Path, report: Report, run_self_test: bool) -> None:
    preview_raw = preview_source(root)
    decode_raw = read_text(root / DECODE)
    decode = production_cpp(decode_raw)

    problems = ruleset_problems(decode)
    report.check(
        "REQ-SEC-004", "landlock-ruleset-confines-fs-to-inherited-input",
        not problems,
        "landlock() handles all base filesystem rights (EXECUTE, WRITE_FILE, "
        "READ_FILE, READ_DIR, REMOVE_DIR, REMOVE_FILE, MAKE_CHAR/DIR/REG/SOCK/"
        "FIFO/BLOCK/SYM) plus ABI-gated REFER/TRUNCATE/IOCTL_DEV/RESOLVE_UNIX, "
        "creates a ruleset with a zeroed attr and no path-beneath grants (no "
        "add_rule/LANDLOCK_RULE_PATH_BENEATH, so only inherited descriptors remain "
        "usable and no external path is readable), checks rules>=0, sets "
        "PR_SET_NO_NEW_PRIVS=1, calls landlock_restrict_self, closes the ruleset "
        "descriptor and returns the actual result; main installs Landlock before "
        "opening the inherited STDIN input and never uses setFileName. Residual: "
        "source oracle; no live kernel Landlock run in this script",
        "; ".join(problems[:12]),
    )

    problems = abi_fallback_problems(decode)
    report.check(
        "REQ-SEC-004", "landlock-abi6-required-and-gated-rights",
        not problems,
        "Landlock ABI is probed with LANDLOCK_CREATE_RULESET_VERSION; ABI < 6 "
        "(the minimum kernel 6.18 provides ABI >= 6) and ruleset-creation "
        "failure return false, so Landlock is mandatory, not optional; REFER "
        "(ABI>=2), TRUNCATE (ABI>=3), IOCTL_DEV (ABI>=5) and RESOLVE_UNIX "
        "(ABI>=9) are requested only when supported, so on the minimum kernel "
        "the filesystem rights needed by that ABI are active; the isolation "
        "header adds landlock only when landlock() returned true and otherwise "
        "reports the actual none/seccomp level honestly; headers "
        "linux/landlock.h and sys/syscall.h provide the structures and syscall "
        "macros. Residual: source oracle; no live ABI probe in this script",
        "; ".join(problems[:12]),
    )

    problems = fail_closed_problems(decode)
    report.check(
        "REQ-SEC-004", "production-fails-closed-without-landlock",
        not problems,
        "main() keeps landlock() and seccomp() results, returns from the "
        "self-test branch before the production guard, and contains exactly one "
        "`if (!filtered || !landlocked) return error(\"sandbox_failed\");` "
        "guard after both installations and before opening the inherited STDIN "
        "input; production decoding cannot continue when landlock is false. "
        "Residual: source oracle; no live run with an unavailable Landlock in "
        "this script",
        "; ".join(problems[:12]),
    )

    problems = self_test_problems(decode)
    report.check(
        "REQ-SEC-004", "self-test-open-etc-passwd-denied",
        not problems,
        "main recognizes --self-test-isolation, calls landlock(), then while still "
        "before seccomp() opens /etc/passwd with O_RDONLY|O_CLOEXEC and sets "
        "landlockFileDenied only for probe<0 with errno==EACCES, closing a probe "
        "that unexpectedly opened; isolationTest independently opens /etc/passwd, "
        "reports the actual landlock flag, landlockFileDenied and fileDenied "
        "(EACCES or EPERM) and serializes the D prefix + compact JSON report. "
        "Residual: source oracle; the real-helper test is the runtime evidence",
        "; ".join(problems[:12]),
    )

    problems = regression_test_problems(preview_raw)
    report.check(
        "REQ-SEC-004", "real-helper-landlock-regression-test",
        not problems,
        "real_helper_denies_file_network_and_process_creation is an enabled "
        "#[test] that runs the real helper via helper_path()/run_helper_observed "
        "with --self-test-isolation, parses isolation_header(&bytes), and inside "
        "if report[\"landlock\"] == true asserts landlockFileDenied is true. "
        "Residual: Rust regression-test source evidence; this script does not "
        "execute cargo or the helper",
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
            f"qa/sec-004/acceptance.py: {root} is not a hics-files checkout",
            file=sys.stderr,
        )
        return 2
    report = Report()
    run(root, report, not args.skip_self_test)
    return report.emit()


if __name__ == "__main__":
    sys.exit(main(sys.argv))
