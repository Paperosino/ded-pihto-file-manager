#!/usr/bin/env python3
"""Independent acceptance for the security/VFS block (REQ-SEC-027).

Every oracle is computed from the real Rust/QML sources, Cargo manifests and
tests in the checkout.  Nothing is built or executed and no files are written.
``--root`` may point at another checkout.

Usage:  python3 -B qa/security/acceptance.py [--root DIR] [--skip-self-test]
Exit:   0 every check passed, 1 at least one FAIL/GAP, 2 bad arguments.
"""
from __future__ import annotations

import argparse
import re
import sys
from pathlib import Path

IDS = ("REQ-SEC-027",)
BACKEND_SRC = "crates/hics-fm-backend-local/src"

# Mutation primitives must pin the final leaf without following it.  Each entry
# lists the exact flag/primitive evidence that must exist in the real source.
MUTATION_GUARDS = (
    ("crates/hics-fm-backend-local/src/namespace.rs", (
        "entry(parent, libc::O_PATH | libc::O_DIRECTORY)",
        "absolute(path, flags, 0).map(File::from)",
        "OFlags::from_bits_retain(u32::from_ne_bytes(flags.to_ne_bytes())) | OFlags::CLOEXEC",
        "ResolveFlags::NO_MAGICLINKS",
        "openat2(", "flags | OFlags::CLOEXEC", "ResolveFlags::BENEATH | ResolveFlags::NO_MAGICLINKS",
    )),
    ("crates/hics-fm-backend-local/src/sys.rs", ("open_at",)),
    ("crates/hics-fm-backend-local/src/sys/native.rs", (
        "return crate::namespace::opened(dir, name, flags, mode).map(Into::into);",
    )),
    ("crates/hics-fm-backend-local/src/sys/removal.rs", (
        "libc::O_PATH | libc::O_NOFOLLOW",
        "libc::unlinkat(dir.as_raw_fd(), name.as_ptr(), flags)",
    )),
    ("crates/hics-fm-backend-local/src/sys/linux.rs", (
        "libc::fchmod(file.as_raw_fd(), bits)",
        "libc::renameat2(src, from.as_ptr(), dst, to.as_ptr(), flags)",
        "libc::O_RDONLY | libc::O_NOCTTY | libc::O_NOFOLLOW | libc::O_NONBLOCK",
    )),
    ("crates/hics-fm-backend-local/src/sys/copy_io.rs", (
        "libc::symlinkat(text.as_ptr(), dir, name.as_ptr())",
        "AT_SYMLINK_NOFOLLOW",
    )),
    ("crates/hics-fm-backend-local/src/create_file.rs", (
        "libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW",
    )),
    ("crates/hics-fm-backend-local/src/mkdir.rs", (
        "libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW",
        "crate::sys::mkdir_at",
    )),
    ("crates/hics-fm-backend-local/src/rename.rs", (
        "libc::O_PATH | libc::O_NOFOLLOW",
        "libc::RENAME_NOREPLACE",
    )),
    ("crates/hics-fm-backend-local/src/prepare.rs", (
        "crate::namespace::opened(&directory, &name, libc::O_PATH | libc::O_NOFOLLOW, 0)",
    )),
    ("crates/hics-fm-backend-local/src/copy/execute.rs", (
        "crate::prepare::pin_copy_source(from, context)?",
        "libc::O_RDWR | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW | libc::O_CLOEXEC",
    )),
    ("crates/hics-fm-backend-local/src/hardlink.rs", (
        "libc::O_PATH | libc::O_NOFOLLOW",
        'crate::namespace::ProcPin::new(&pinned)',
    )),
    ("crates/hics-fm-backend-local/src/symlink_copy.rs", (
        "libc::O_PATH | libc::O_NOFOLLOW",
        "crate::sys::copy_io::symlink",
    )),
    ("crates/hics-fm-backend-local/src/retirement.rs", (
        "flags | libc::O_NOFOLLOW",
        "libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW",
    )),
    ("crates/hics-fm-backend-local/src/trash/publish.rs", (
        "libc::O_PATH | libc::O_NOFOLLOW",
    )),
    ("crates/hics-fm-backend-local/src/trash.rs", (
        "rustix::fs::OFlags::RDONLY | rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::NONBLOCK",
        "crate::namespace::entry(", "libc::O_DIRECTORY | libc::O_NOFOLLOW",
    )),
    ("crates/hics-fm-backend-local/src/trash/location.rs", (
        "crate::namespace::entry(original.as_os_str().as_bytes(), libc::O_PATH | libc::O_NOFOLLOW)",
        "crate::namespace::entry(", "libc::O_DIRECTORY | libc::O_NOFOLLOW",
    )),
    ("crates/hics-fm-backend-local/src/permission_edit.rs", (
        "PermissionFailure::Symlink",
        "crate::linux::chmod(&file, bits)",
    )),
    ("crates/hics-fm-backend-local/src/metadata.rs", (
        "libc::O_PATH | libc::O_NOFOLLOW | libc::O_CLOEXEC",
        "libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC",
    )),
    ("crates/hics-fm-backend-local/src/directory_metadata.rs", (
        "libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW",
    )),
    ("crates/hics-fm-backend-local/src/ancestry.rs", (
        "crate::namespace::confined(", "ResolveFlags::NO_SYMLINKS",
        "OFlags::PATH | OFlags::DIRECTORY | OFlags::NOFOLLOW",
    )),
    ("crates/hics-fm-backend-local/src/copy/nfs_stage.rs", (
        "libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW",
        "libc::O_RDWR | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW",
    )),
    ("crates/hics-fm-backend-local/src/listing.rs", (
        "if options.expected_directory.is_some() { libc::O_NOFOLLOW } else { 0 }",
        "libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC",
    )),
    ("crates/hics-fm-qt/src/report_store.rs", (
        "O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC",
        "tempfile::NamedTempFile::new_in(directory)",
        "temporary.persist(&path)",
    )),
    ("crates/hics-fm-qt/src/view_store.rs", (
        "tempfile::NamedTempFile::new_in(parent)",
        "temporary.persist(path)",
    )),
    ("crates/hics-fm-qt/src/preferences.rs", (
        "tempfile::NamedTempFile::new_in(parent)",
        "temporary.persist_noclobber",
    )),
)

# Real regression tests that create a symlink fixture and assert the link is
# handled as the object (or refused) while its target stays intact.
REGRESSION_TESTS = (
    ("crates/hics-fm-backend-local/tests/copy.rs",
     "existing_regular_and_dangling_symlink_are_preserved"),
    ("crates/hics-fm-backend-local/tests/copy.rs",
     "captured_destination_rejects_replacement_directory_and_symlink"),
    ("crates/hics-fm-backend-local/tests/rename.rs",
     "guarded_symlink_checks_link_object_without_following_its_target"),
    ("crates/hics-fm-backend-local/tests/ancestry.rs",
     "rejects_self_descendants_and_symlink_aliases_without_mutation"),
    ("crates/hics-fm-backend-local/tests/trash_safety.rs",
     "purge_removes_a_symlink_leaf_and_never_its_target"),
    ("crates/hics-fm-backend-local/tests/trash_safety.rs",
     "ensure_layout_refuses_a_symlinked_files_directory"),
    ("crates/hics-fm-backend-local/tests/trash_safety.rs",
     "ensure_layout_refuses_a_symlinked_root"),
    ("crates/hics-fm-backend-local/tests/trash_no_clobber.rs",
     "restore_moves_a_symlink_object_as_the_link_itself"),
    ("crates/hics-fm-backend-local/tests/trash_no_clobber.rs",
     "purge_of_a_symlinked_object_removes_only_the_link"),
    ("crates/hics-fm-backend-local/tests/trash.rs",
     "a_symlinked_shared_trash_or_private_trash_is_never_used"),
    ("crates/hics-fm-backend-local/tests/directory_metadata.rs",
     "source_changes_target_replacement_symlinks_and_invalid_options_leave_victim_untouched"),
    ("crates/hics-fm-backend-local/tests/hardlink.rs",
     "raw_link_shares_inode_and_refuses_every_existing_target_without_following_source_links"),
    ("crates/hics-fm-backend-local/src/sys/removal.rs",
     "replacement_refused_and_link_removal_preserves_target"),
    ("crates/hics-fm-backend-local/src/copy.rs",
     "concurrent_target_symlink_is_not_followed_or_removed"),
    ("crates/hics-fm-backend-local/src/permission_edit.rs",
     "a_symlink_is_refused_and_its_target_is_untouched"),
    ("crates/hics-fm-backend-local/src/retirement_tests.rs",
     "leaf_symlink_replacement_never_follows_or_modifies_outside_data"),
    ("crates/hics-fm-backend-local/src/retirement_tests.rs",
     "source_parent_symlink_pivot_only_restores_through_pinned_parent"),
    ("crates/hics-fm-backend-local/src/symlink_copy.rs",
     "literal_copy_keeps_pinned_source_when_last_path_check_is_raced_and_read_budget_never_truncates"),
    ("crates/hics-fm-backend-local/src/trash.rs",
     "symlink_observation_pins_the_link_and_not_its_referent"),
    ("crates/hics-fm-qt/src/view_store/tests.rs",
     "atomic_save_does_not_follow_the_old_predictable_temporary_symlink"),
    ("crates/hics-fm-qt/src/report_store.rs",
     "unsafe_files_and_size_are_refused_without_following_or_waiting"),
    ("crates/hics-fm-qt/src/report_store.rs",
     "all_records_survive_and_export_replaces_only_application_report"),
    ("crates/hics-fm-qt/src/report_store.rs",
     "unsafe_directory_and_failed_budget_never_replace_previous_report"),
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
            f"SUMMARY security/vfs: {self.passes} PASS, {self.failures} FAIL/GAP; "
            f"{len(IDS)} ids covered",
            flush=True,
        )
        return 1 if self.failures else 0


def read_text(path: Path) -> str:
    try:
        return path.read_text(encoding="utf-8")
    except (OSError, UnicodeDecodeError):
        return ""


def strip_rust_comments(text: str) -> str:
    """Remove // and nested /* */ comments while preserving string literals."""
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
            # Char literal or lifetime.  Only the literal forms own a quote.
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
    pattern = re.compile(r"#\[cfg\(test\)\]\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+\w+\s*\{")
    result = text
    while True:
        match = pattern.search(result)
        if not match:
            break
        close = find_matching_brace(result, match.end() - 1)
        if close < 0:
            break
        result = result[:match.start()] + result[close + 1:]
    return result


def production_rust(text: str) -> str:
    return strip_test_modules(strip_rust_comments(text))


def split_args(text: str) -> list[str]:
    args: list[str] = []
    depth = 0
    start = 0
    i, n = 0, len(text)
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
        if c in ('"', "'"):
            quote = c
            i += 1
            continue
        if c in "([{":
            depth += 1
        elif c in ")]}":
            depth -= 1
        elif c == "," and depth == 0:
            args.append(text[start:i])
            start = i + 1
        i += 1
    if text[start:].strip():
        args.append(text[start:])
    return args


def opened_call_findings(text: str, allow_unqualified: bool = False) -> list[str]:
    """Every leaf namespace::opened call (other than the current dir) must
    carry O_NOFOLLOW in its flag expression."""
    findings: list[str] = []
    patterns = [re.compile(r"(?:crate::)?namespace::opened\s*\(")]
    if allow_unqualified:
        patterns.append(re.compile(r"(?<![\w:])opened\s*\("))
    for pattern in patterns:
        for match in pattern.finditer(text):
            prefix = text[max(0, match.start() - 4):match.start()]
            if prefix.endswith("fn ") or text[max(0, match.start() - 2):match.start()] == "::":
                continue
            open_index = match.end() - 1
            depth, i, n = 1, open_index + 1, len(text)
            quote = ""
            while i < n and depth:
                c = text[i]
                if quote:
                    if c == "\\":
                        i += 2
                        continue
                    if c == quote:
                        quote = ""
                    i += 1
                    continue
                if c in ('"', "'"):
                    quote = c
                elif c == "(":
                    depth += 1
                elif c == ")":
                    depth -= 1
                i += 1
            if depth:
                continue
            args = split_args(text[open_index + 1:i - 1])
            if len(args) < 4:
                continue
            name = args[1].strip()
            flags = args[2]
            if name in ('c"."', '"."'):
                continue
            if "O_NOFOLLOW" not in flags:
                line = text.count("\n", 0, match.start()) + 1
                findings.append(f"line {line}: opened({name}, {flags.strip()}) lacks O_NOFOLLOW")
    return findings


def function_bodies(text: str, name: str) -> list[str]:
    bodies: list[str] = []
    for match in re.finditer(r"\bfn\s+" + re.escape(name) + r"\s*\(", text):
        brace = text.find("{", match.end())
        semi = text.find(";", match.end())
        if brace < 0 or (semi >= 0 and semi < brace):
            continue
        close = find_matching_brace(text, brace)
        if close > brace:
            bodies.append(text[brace:close + 1])
    return bodies


def mutation_source_findings(root: Path) -> tuple[list[str], int]:
    findings: list[str] = []
    checked = 0
    for rel, tokens in MUTATION_GUARDS:
        path = root / rel
        if not path.is_file():
            findings.append(f"{rel}: source missing")
            continue
        text = read_text(path)
        for token in tokens:
            if token not in " ".join(text.split()):
                findings.append(f"{rel}: missing {token!r}")
    base = root / BACKEND_SRC
    if not base.is_dir():
        findings.append(f"{BACKEND_SRC}: directory missing")
        return findings, checked
    for path in sorted(base.rglob("*.rs")):
        if "tests" in path.parts or path.name.endswith("_tests.rs"):
            continue
        raw = read_text(path)
        clean = production_rust(raw)
        if re.search(r"\blibc::chmod\s*\(", clean):
            findings.append(f"{path.relative_to(root)}: path-based chmod call")
        allow = bool(re.search(r"use\s+crate::namespace::opened\s*;", clean)) or path.name == "nfs_stage.rs"
        # open_at forwards caller flags verbatim. Check its delegation above,
        # and continue scanning every other leaf call in the same file.
        if path == base / "sys/native.rs":
            clean = clean.replace("return crate::namespace::opened(dir, name, flags, mode).map(Into::into);", "", 1)
        for finding in opened_call_findings(clean, allow_unqualified=allow):
            findings.append(f"{path.relative_to(root)}: {finding}")
        checked += len(re.findall(r"(?:crate::)?namespace::opened\s*\(", clean))
    return findings, checked


def regression_fn_findings(text: str, name: str) -> list[str]:
    problems: list[str] = []
    match = re.search(r"\bfn\s+" + re.escape(name) + r"\s*\(", text)
    if not match:
        return [f"{name}: test function not found"]
    attrs = text[max(0, match.start() - 250):match.start()]
    if not re.search(r"#\[(?:tokio::)?test\]", attrs):
        problems.append(f"{name}: not marked #[test]/#[tokio::test]")
    bodies = function_bodies(text, name)
    if not bodies:
        return [f"{name}: test body missing"]
    body = "\n".join(bodies)
    if "symlink(" not in body:
        problems.append(f"{name}: no symlink fixture")
    if not re.search(r"\bassert(?:_eq|_ne)?!\s*\(|\bassert_absent!\s*\(", body):
        problems.append(f"{name}: no assertion")
    if not re.search(
        r"fs::read\(|read_dir\(|read_link\(|symlink_metadata\(|assert_absent!|\.is_symlink\(\)|"
        r"\.is_file\(\)|\.is_dir\(\)|permissions\(\)\.mode|\.mode\b", body
    ):
        problems.append(f"{name}: no target-preservation observation")
    return problems


def regression_test_findings(root: Path) -> tuple[list[str], int, int]:
    findings: list[str] = []
    files: set[str] = set()
    count = 0
    for rel, name in REGRESSION_TESTS:
        path = root / rel
        if not path.is_file():
            findings.append(f"{rel}: test file missing ({name})")
            continue
        text = strip_rust_comments(read_text(path))
        for problem in regression_fn_findings(text, name):
            findings.append(f"{rel}: {problem}")
        if function_bodies(text, name):
            count += 1
            files.add(rel)
    if count < 18:
        findings.append(f"only {count} symlink regression tests found")
    if len(files) < 8:
        findings.append(f"symlink regressions cover only {len(files)} files")
    return findings, count, len(files)


# ---------------------------------------------------------------------------
# ID checks
# ---------------------------------------------------------------------------

def check_sec_027(root: Path, report: Report) -> None:
    findings, checked = mutation_source_findings(root)
    report.check(
        "REQ-SEC-027", "mutation-paths-no-follow",
        not findings and checked >= 10,
        f"{len(MUTATION_GUARDS)} mutation guard sites verified in source: leaf opens use "
        f"O_NOFOLLOW/O_PATH (parent dirs pinned O_PATH|O_DIRECTORY), openat adds O_CLOEXEC, "
        f"unlinkat/renameat2/fchmod use held descriptors, {checked} namespace::opened call sites "
        f"checked; trash/retirement/copy/rename/permission/report/view/config writers refuse or "
        f"replace the link object itself",
        f"mutation symlink guards incomplete: {findings[:12]}",
    )
    findings, count, files = regression_test_findings(root)
    report.check(
        "REQ-SEC-027", "symlink-regression-tests",
        not findings and count >= 18,
        f"{count} real symlink regression tests in {files} test files create symlink fixtures and "
        f"assert target preservation/refusal across copy, rename, hardlink, trash/purge/restore, "
        f"retirement, permission, symlink-copy, metadata, report and view/config writers",
        f"symlink regression evidence incomplete: tests={count} files={files} {findings[:12]}",
    )


# ---------------------------------------------------------------------------
# Self-test negative controls
# ---------------------------------------------------------------------------

def self_tests(report: Report) -> None:
    good_opened = 'crate::namespace::opened(&p, &n, libc::O_PATH | libc::O_NOFOLLOW, 0)?;'
    bad_opened = 'crate::namespace::opened(&p, &n, libc::O_PATH, 0)?;'
    dot_opened = 'crate::namespace::opened(&p, c".", libc::O_RDONLY | libc::O_DIRECTORY, 0)?;'
    report.check(
        "SELF-TEST", "opened-flag-oracle",
        not opened_call_findings(good_opened)
        and bool(opened_call_findings(bad_opened))
        and not opened_call_findings(dot_opened),
        "opened() leaf with O_NOFOLLOW passes, without it fails, and the current-directory handle is exempt",
        f"good={opened_call_findings(good_opened)} bad={opened_call_findings(bad_opened)} "
        f"dot={opened_call_findings(dot_opened)}",
    )
    good_test = (
        '#[test]\nfn t() -> Result<(), Box<dyn std::error::Error>> {\n'
        '    symlink(&victim, &link)?;\n    assert_eq!(fs::read(&victim)?, b"keep");\n    Ok(())\n}\n'
    )
    bad_test = "#[test]\nfn t() {\n    let x = 1;\n}\n"
    report.check(
        "SELF-TEST", "symlink-regression-oracle",
        not regression_fn_findings(good_test, "t")
        and bool(regression_fn_findings(bad_test, "t")),
        "a test with a symlink fixture, assertion and target read passes; a test without them is rejected",
        f"good={regression_fn_findings(good_test, 't')} bad={regression_fn_findings(bad_test, 't')}",
    )


def run(root: Path, report: Report, run_self_test: bool) -> None:
    check_sec_027(root, report)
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
