#!/usr/bin/env python3
"""Independent acceptance for atomic exclusive creation and no-clobber publication
(REQ-SEC-023).

The oracle reads the real Rust product sources and the regression tests that
exercise them.  It does not build, import or mutate the product.  Comments and
Rust ``#[cfg(test)]`` modules are removed before production checks, so a comment
or a test cannot supply a missing production branch.  Negative controls
deliberately break the sources or tests in memory and require the same oracle
functions to reject them.  ``--skip-self-test`` disables only those in-memory
mutations.

Covered creation/publication paths:
* local create-file, copy, rename and trash (O_EXCL / RENAME_NOREPLACE);
* search catalog publication with rustix RenameFlags::NOREPLACE;
* trash root and files/info layout created through pinned directory descriptors;
* SSH known_hosts: O_EXCL create, then append only on AlreadyExists;
* trash directorysizes temporary file with exclusive create and atomic rename.

The oracle is a source and regression-test proof, not a concurrent-syscall race
harness; residual limits are stated in each PASS detail.

Usage:  python3 -B qa/sec-023/acceptance.py [--root DIR] [--skip-self-test]
Exit:   0 every check passed, 1 at least one FAIL/GAP, 2 bad arguments.
"""
from __future__ import annotations

import argparse
import re
import sys
from pathlib import Path

IDS = ("REQ-SEC-023",)

CREATE_FILE = "crates/hics-fm-backend-local/src/create_file.rs"
RENAME = "crates/hics-fm-backend-local/src/rename.rs"
COPY = "crates/hics-fm-backend-local/src/copy.rs"
TRASH = "crates/hics-fm-backend-local/src/trash.rs"
NAMESPACE = "crates/hics-fm-backend-local/src/namespace.rs"
TRASH_LOCATION = "crates/hics-fm-backend-local/src/trash/location.rs"
TRASH_SIZES = "crates/hics-fm-backend-local/src/trash_sizes.rs"
SEARCH_DURABLE = "crates/hics-fm-search/src/durable.rs"
STORAGE_AUTH = "crates/hics-fm-storage/src/native/auth.rs"

TEST_CREATE_FILE = "crates/hics-fm-backend-local/tests/create_file.rs"
TEST_RENAME = "crates/hics-fm-backend-local/tests/rename.rs"
TEST_TRASH_NO_CLOBBER = "crates/hics-fm-backend-local/tests/trash_no_clobber.rs"
TEST_TRASH_SAFETY = "crates/hics-fm-backend-local/tests/trash_safety.rs"
TEST_TRASH = "crates/hics-fm-backend-local/tests/trash.rs"
TEST_TRASH_SIZES = "crates/hics-fm-backend-local/tests/trash_sizes.rs"
SFTP_ACCEPTANCE = "crates/hics-fm-storage/examples/sftp_acceptance.rs"

EXISTS_GUARD_RE = re.compile(r"\btry_exists\s*\(|\.\s*exists\s*\(")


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
            f"SUMMARY sec-023: {self.passes} PASS, "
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


def need_body(problems: list[str], label: str, body: str,
              tokens: tuple[str, ...]) -> None:
    if not body:
        problems.append(f"{label} not found")
        return
    problems.extend(f"{label} missing {token!r}" for token in missing(body, tokens))


def test_body(raw: str, name: str, tokens: tuple[str, ...],
              problems: list[str]) -> None:
    body = squash(fn_body(strip_comments(raw), name))
    if not body:
        problems.append(f"regression test {name} not found")
        return
    problems.extend(f"{name} missing {token!r}" for token in missing(body, tokens))


# ---------------------------------------------------------------------------
# Production and regression-test checks
# ---------------------------------------------------------------------------

def create_rename_problems(create: str, rename: str, copy: str, trash: str,
                           test_create: str, test_rename: str,
                           test_no_clobber: str) -> list[str]:
    problems: list[str] = []
    need_body(problems, "create_file create()", squash(fn_body(create, "create")), (
        "crate::namespace::opened(",
        "libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW",
        "Err(VfsError::DestinationChanged { uri })",
        "child.sync_all()?",
        "sync_parent.sync_all()?",
    ))
    need_body(problems, "rename()", squash(fn_body(rename, "rename")), (
        "rename_inner(from, to, flags, context, |_| {})",
    ))
    need_body(problems, "rename_inner()", squash(fn_body(rename, "rename_inner")), (
        "RenameFlags::NoReplace | RenameFlags::NoReplaceChecked { .. } => libc::RENAME_NOREPLACE",
        "crate::linux::rename(",
        "libc::O_PATH | libc::O_NOFOLLOW",
        "VfsError::DestinationChanged { uri: to.clone() }",
    ))
    if "fs::rename(" in rename:
        problems.append("rename.rs uses a plain replacing fs::rename")
    if ("libc::O_RDWR | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW | libc::O_CLOEXEC"
            not in copy):
        problems.append(
            "copy.rs direct target creation no longer uses O_CREAT|O_EXCL|O_NOFOLLOW"
        )
    need_body(problems, "trash claim_name()", squash(fn_body(trash, "claim_name")), (
        "crate::namespace::beneath(",
        "OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC",
        "Err(error) if error.kind() == io::ErrorKind::AlreadyExists =>",
    ))
    need_body(problems, "trash rename_noreplace()",
              squash(fn_body(trash, "rename_noreplace")), (
        "libc::RENAME_NOREPLACE",
        "crate::linux::rename(",
        "Some(libc::EEXIST) =>",
        "Some(libc::ENOSYS | libc::EINVAL | libc::EOPNOTSUPP) =>",
    ))
    need_body(problems, "trash trash_impl()", squash(fn_body(trash, "trash_impl")), (
        "rename_noreplace(parent, OsStr::from_bytes(source_name.as_bytes()), &target_dir, &name)",
        "rename_noreplace(&parent, source_name, &target_dir, &name)",
    ))
    if "fs::rename(" in trash:
        problems.append("trash.rs uses a plain replacing fs::rename")
    if ("rename_noreplace(&files_dir, entry_name, &destination_dir, destination_name)"
            not in squash(trash)):
        problems.append("trash restore no longer moves with rename_noreplace")
    for label, text in (
        ("create_file.rs", create),
        ("rename.rs", rename),
        ("copy.rs", copy),
        ("trash.rs", trash),
    ):
        guard = EXISTS_GUARD_RE.search(text)
        if guard:
            problems.append(
                f"{label}: existence check used in a creation/move path: {guard.group(0)!r}"
            )
    test_body(test_create, "exclusive_empty_file_raw_bytes_permissions_conflicts_and_preconditions", (
        "for existing in [&target, &directory, &link, &fifo]",
        ".create_file_checked(&uri(existing)?, 0o666, expected, context())",
        'assert_eq!(fs::read(&target)?, b"preserve me");',
        'assert_eq!(fs::read_link(&link)?, Path::new("missing"));',
    ), problems)
    test_body(test_rename, "all_existing_destination_kinds_are_preserved", (
        "for target in [&file, &folder, &link, &hardlink, &source]",
        "RenameFlags::NoReplace",
        "source.kind() == std::io::ErrorKind::AlreadyExists",
        'assert_eq!(fs::read(&file)?, b"destination");',
    ), problems)
    test_body(test_rename, "concurrent_destinations_have_exactly_one_winner", (
        "tokio::join!(",
        "RenameFlags::NoReplace",
        'assert_ne!(first.is_ok(), second.is_ok(), "exactly one of two racing renames may win");',
        "hics_fm_test_fs::assert_absent!",
    ), problems)
    test_body(test_no_clobber, "the_move_into_files_uses_rename_noreplace", (
        'let source = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/trash.rs"))?;',
        'trash_function_source(publication).ok_or("complete trash_impl() must exist")?',
        'trash_fn.contains("rename_noreplace("),',
        '!trash_fn.contains("fs::rename(")',
    ), problems)
    test_body(test_no_clobber,
              "trashing_never_overwrites_an_object_that_appeared_under_the_same_name", (
        "let existing = sandbox.trash(&first)?;",
        "let newcomer = sandbox.trash(&second)?;",
        '"the pre-existing trash object must not be replaced"',
        'assert_ne!(newcomer.trashed, existing.trashed, "the newcomer needs its own name");',
    ), problems)
    return problems


def catalog_problems(durable: str, durable_raw: str) -> list[str]:
    problems: list[str] = []
    obtain = squash(fn_body(durable, "obtain"))
    need_body(problems, "search durable::obtain()", obtain, (
        "let guard = exclusive(base)?;",
        "let result = build(&scope, base, respect, full, background, cancel, &guard);",
    ))
    obtain = squash(fn_body(durable, "build"))
    need_body(problems, "search durable::build()", obtain, (
        'let temp = tempfile::Builder::new().prefix(".catalog-").tempdir_in(base)?;',
        "fs::File::create_new(temp.path().join(MARK))?;",
        "rustix::fs::renameat_with(",
        "rustix::fs::RenameFlags::NOREPLACE,",
        '.map_err(crate::SearchError::Publish)?;',
    ))
    if obtain:
        mark = obtain.find("fs::File::create_new(temp.path().join(MARK))?;")
        publication = obtain.find("rustix::fs::renameat_with(")
        create = obtain.find("Index::create_in_dir(&dir, schema())?")
        if not (0 <= mark < publication < create):
            problems.append(
                "catalog marker is not created in the private temp dir before the "
                f"NOREPLACE publication and index creation (mark={mark}, "
                f"publication={publication}, create={create})"
            )
        if "fs::rename(" in obtain:
            problems.append("search catalog falls back to replacing fs::rename")
        guard = EXISTS_GUARD_RE.search(obtain)
        if guard:
            problems.append(
                "search catalog publication uses an existence check as a guard: "
                f"{guard.group(0)!r}"
            )
    test_body(durable_raw, "lost_events_invalidate_only_the_affected_generation", (
        "let scan = || obtain(root.path(), cache.path(), false, false, false, &|| false);",
        'let slot = fs::File::open(cache.path().join("catalog-v3"))?;',
        'assert!(scan()?.reused, "rebuilt index was not reusable");',
    ), problems)
    return problems


def namespace_problems(namespace: str) -> list[str]:
    problems: list[str] = []
    need_body(problems, "namespace::entry", squash(fn_body(namespace, "entry")), (
        "absolute(path, flags, 0).map(File::from)",
    ))
    need_body(problems, "namespace::absolute", squash(fn_body(namespace, "absolute")), (
        "openat2(", "CWD,", "path,",
        "OFlags::from_bits_retain(u32::from_ne_bytes(flags.to_ne_bytes())) | OFlags::CLOEXEC",
        "ResolveFlags::NO_MAGICLINKS",
    ))
    return problems


def trash_root_problems(location: str, trash: str, safety_raw: str,
                        trash_test_raw: str) -> list[str]:
    problems: list[str] = []
    need_body(problems, "trash open_private_dir()",
              squash(fn_body(location, "open_private_dir")), (
        "crate::namespace::entry(", "path.as_os_str().as_encoded_bytes(),",
        "libc::O_DIRECTORY | libc::O_NOFOLLOW",
    ))
    need_body(problems, "trash private_dir_meta()",
              squash(fn_body(location, "private_dir_meta")), (
        "let meta = dir.metadata()",
        "if !meta.is_dir() || meta.uid() != current_uid()",
    ))
    need_body(problems, "trash make_private_fd()",
              squash(fn_body(location, "make_private_fd")), (
        "dir.set_permissions(fs::Permissions::from_mode(0o700))",
        "if repaired.mode() & 0o077 != 0",
    ))
    need_body(problems, "trash open_child_dir()",
              squash(fn_body(location, "open_child_dir")), (
        "crate::namespace::beneath(parent, cname.as_c_str(), flags, rustix::fs::Mode::empty())",
        "rustix::fs::mkdirat(",
        "rustix::fs::OFlags::NOFOLLOW",
        "Err(rustix::io::Errno::NOENT) =>",
        "Err(rustix::io::Errno::EXIST)",
        "Err(rustix::io::Errno::LOOP | rustix::io::Errno::NOTDIR) =>",
    ))
    need_body(problems, "trash ensure_layout_fd()",
              squash(fn_body(location, "ensure_layout_fd")), (
        "open_child_dir(root, child, &dir_path)?",
        "private_dir_meta(&dir, &dir_path)?",
        "make_private_fd(&dir, &dir_path)?",
    ))
    need_body(problems, "trash ensure_layout()",
              squash(fn_body(location, "ensure_layout")), (
        "let dir = open_private_dir(root)?;",
        "private_dir_meta(&dir, root)?;",
        "ensure_layout_fd(&dir, root)",
    ))
    need_body(problems, "trash create_private_directory()",
              squash(fn_body(location, "create_private_directory")), (
        "let parent_dir = open_private_dir(parent)?;",
        "private_dir_meta(&parent_dir, parent)?;",
        "rustix::fs::mkdirat(",
        "Err(rustix::io::Errno::EXIST) =>",
        "crate::namespace::beneath(&parent_dir, cname.as_c_str(), flags, rustix::fs::Mode::empty())",
        "private_dir_meta(&dir, path)?;",
        "make_private_fd(&dir, path)?;",
        "ensure_layout_fd(&dir, path)",
    ))
    need_body(problems, "trash open_directory()",
              squash(fn_body(trash, "open_directory")), (
        "crate::namespace::entry(path.as_os_str().as_encoded_bytes(), libc::O_PATH | libc::O_DIRECTORY)",
    ))
    need_body(problems, "trash trash_impl() descriptors",
              squash(fn_body(trash, "trash_impl")), (
        "let claim_dir = crate::namespace::entry(", "info_dir.as_os_str().as_encoded_bytes(),",
        "libc::O_DIRECTORY | libc::O_NOFOLLOW",
        "let target_dir = trash_directory(&files_dir)?;",
        "let current_info = trash_directory(&info_dir)?;",
        "let parent = crate::namespace::open(parent_bytes, &uri).map_err(source_error)?;",
    ))
    for label, text in (("trash/location.rs", location), ("trash.rs", trash)):
        for pattern in ("create_dir_all", "fs::set_permissions", "fs::rename("):
            if pattern in text:
                problems.append(
                    f"{label}: path-based helper used for trash root layout: {pattern}"
                )
    guard = EXISTS_GUARD_RE.search(location)
    if guard:
        problems.append(
            f"trash/location.rs: existence check guard: {guard.group(0)!r}"
        )
    test_body(safety_raw, "ensure_layout_refuses_a_symlinked_files_directory", (
        'symlink(layout.neighbour().join("outside"), layout.files())?;',
        "trash::ensure_layout(&layout.root())",
        'error.to_string().contains("symbolic link")',
        'perms(&layout.neighbour().join("outside"))?, 0o755,',
        "fs::read_link(layout.files())?",
    ), problems)
    test_body(safety_raw, "ensure_layout_refuses_a_symlinked_root", (
        "trash::verify_trash_root(&layout.root(), trash::current_uid())",
        "symlink(&real, layout.root())?;",
        "trash::create_private_directory(&layout.root()).is_err()",
        "trash::ensure_layout(&layout.root()).is_err()",
        "hics_fm_test_fs::assert_absent!",
    ), problems)
    test_body(safety_raw, "ensure_layout_refuses_a_world_writable_root_and_a_foreign_owner", (
        "fs::set_permissions(layout.root(), fs::Permissions::from_mode(0o777))?;",
        "trash::create_private_directory(&layout.root())?;",
        "let foreign = uid + 1;",
        "trash::verify_trash_root(&layout.root(), foreign)",
    ), problems)
    test_body(safety_raw, "ensure_layout_converges_on_a_valid_private_root", (
        "trash::ensure_layout(&layout.root())?;",
        "assert_eq!(perms(&layout.files())?, 0o700",
    ), problems)
    test_body(trash_test_raw, "a_symlinked_shared_trash_or_private_trash_is_never_used", (
        "std::os::unix::fs::symlink(&target, &shared)?;",
        "let outcome = trash::mount_trash_for_tests(layout.path(), uid)",
        'assert_eq!(outcome, layout.path().join(format!(".Trash-{uid}")));',
        "hics_fm_test_fs::assert_absent!",
    ), problems)
    return problems


def known_hosts_problems(auth: str, sftp_raw: str) -> list[str]:
    problems: list[str] = []
    remember = squash(fn_body(auth, "remember_key"))
    need_body(problems, "storage remember_key()", remember, (
        "let path = app_hosts()?;",
        "if !path.is_absolute()",
        "std::fs::create_dir_all(directory)",
        "rustix::fs::flock(&dir, rustix::fs::FlockOperation::NonBlockingLockExclusive)",
        "let trusted = known_keys(host, port)?;",
        'return if trusted.contains(key) { Ok(()) } else { Err(crate::StorageError::HostKey) };',
        ".write(true)",
        ".create_new(true)",
        ".mode(0o600)",
        "rustix::fs::OFlags::NOFOLLOW.bits()",
        "rustix::fs::OFlags::CLOEXEC.bits()",
        ".open(&path)",
        "Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists =>",
        ".append(true)",
        "file.write_all(line.as_bytes())",
        "file.sync_all()",
        "dir.sync_all()",
    ))
    if remember:
        create = remember.find(".create_new(true)")
        exists = remember.find("ErrorKind::AlreadyExists")
        append = remember.find(".append(true)")
        write = remember.find("file.write_all(line.as_bytes())")
        if not (0 <= create < exists < append < write):
            problems.append(
                "known_hosts must try O_EXCL create before the AlreadyExists append "
                f"and write (create={create}, exists={exists}, append={append}, "
                f"write={write})"
            )
        for forbidden in (
            "try_exists",
            ".exists(",
            ".persist",
            "fs::rename(",
            ".truncate(",
            ".create(true)",
        ):
            if forbidden in remember:
                problems.append(
                    f"remember_key uses forbidden replace/existence primitive {forbidden!r}"
                )
    test_body(sftp_raw, "exercise", (
        'assert_eq!( login("local-fixture").await.err().map(hics_fm_storage::StorageError::code), Some("hostKey") );',
        "let (_, quota) = confirm(CertificateChoice::new(&digest, false)).await?;",
        'let local = home.join("data/hics-files/known_hosts");',
        "assert!(local.is_file());",
        "write_key(&other)?;",
    ), problems)
    return problems


def trash_sizes_problems(sizes: str, sizes_test_raw: str) -> list[str]:
    problems: list[str] = []
    need_body(problems, "trash_sizes::root()", squash(fn_body(sizes, "root")), (
        "crate::namespace::entry(", "location.root.as_os_str().as_bytes(),",
        "libc::O_PATH | libc::O_DIRECTORY | libc::O_NOFOLLOW",
    ))
    need_body(problems, "trash_sizes::write()", squash(fn_body(sizes, "write")), (
        "let dir = root(location)", "write_at(location, &dir, entries)",
    ))
    write = squash(fn_body(sizes, "write_at"))
    need_body(problems, "trash_sizes::write_at()", write, (
        "AtFlags::SYMLINK_NOFOLLOW", "named.st_dev != held.dev()", "named.st_ino != held.ino()",
        "named.st_nlink != 1", "verify(&file).and_then(",

        "let target = location.root.join(FILE_NAME);",
        'format!(".directorysizes.{}.tmp", std::process::id())',
        "crate::namespace::beneath(",
        "OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW",
        "file.write_all(body.as_bytes())",
        "file.sync_all()",
        "verify(&file)?;",
        "rustix::fs::renameat(dir, temporary.as_str(), dir, FILE_NAME)",
        "rustix::fs::unlinkat(dir, temporary.as_str(), AtFlags::empty())",
    ))
    guard = EXISTS_GUARD_RE.search(sizes)
    if guard:
        problems.append(
            f"trash_sizes.rs: existence check guard: {guard.group(0)!r}"
        )
    test_body(sizes_test_raw, "the_cache_round_trips_through_an_atomic_write", (
        "trash_sizes::write(&location, &entries)?;",
        "assert_eq!(trash_sizes::read(&location), entries);",
        "let leftovers: Vec<_> = fs::read_dir(&location.root)?",
        'assert!(leftovers.is_empty(), "temporary files left behind: {leftovers:?}");',
    ), problems)
    return problems


# ---------------------------------------------------------------------------
# Negative controls: deliberately break the sources/tests in memory and require
# the same oracle functions to reject them.
# ---------------------------------------------------------------------------

def self_tests(root: Path, report: Report) -> None:
    create_raw = read_text(root / CREATE_FILE)
    rename_raw = read_text(root / RENAME)
    copy_raw = (read_text(root / COPY) + "\n" + read_text((root / COPY).with_suffix("") / "execute.rs"))
    trash_raw = (read_text(root / TRASH) + "\n" + read_text((root / TRASH).with_suffix("") / "publish.rs") + "\n" + read_text((root / TRASH).with_suffix("") / "manage.rs") + "\n" + read_text((root / TRASH).with_suffix("") / "listing.rs") + "\n" + read_text((root / TRASH).with_suffix("") / "portal.rs"))
    location_raw = read_text(root / TRASH_LOCATION)
    sizes_raw = read_text(root / TRASH_SIZES)
    durable_raw = read_text(root / SEARCH_DURABLE)
    auth_raw = read_text(root / STORAGE_AUTH)

    test_create = read_text(root / TEST_CREATE_FILE)
    test_rename = read_text(root / TEST_RENAME)
    test_no_clobber = read_text(root / TEST_TRASH_NO_CLOBBER)
    safety_raw = read_text(root / TEST_TRASH_SAFETY)
    trash_test_raw = read_text(root / TEST_TRASH)
    sizes_test_raw = read_text(root / TEST_TRASH_SIZES)
    sftp_raw = read_text(root / SFTP_ACCEPTANCE)

    bad = create_raw.replace(
        "libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW",
        "libc::O_WRONLY | libc::O_CREAT | libc::O_NOFOLLOW",
        1,
    )
    found = create_rename_problems(
        production_rust(bad), production_rust(rename_raw), production_rust(copy_raw),
        production_rust(trash_raw), test_create, test_rename, test_no_clobber,
    )
    report.check(
        "REQ-SEC-023", "negative-control-create-file-o-excl",
        bad != create_raw and bool(found),
        "removing O_EXCL from create_file creation is rejected by the exclusive-create oracle",
        f"mutation={bad != create_raw}; problems={found[:4]}",
    )

    bad = create_raw.replace(
        "let child = crate::namespace::opened(",
        'let _guard = std::path::Path::new("/").exists();\n'
        "        let child = crate::namespace::opened(",
        1,
    )
    found = create_rename_problems(
        production_rust(bad), production_rust(rename_raw), production_rust(copy_raw),
        production_rust(trash_raw), test_create, test_rename, test_no_clobber,
    )
    report.check(
        "REQ-SEC-023", "negative-control-exists-guard",
        bad != create_raw and bool(found),
        "adding a path existence check before creation is rejected as a check-then-create guard",
        f"mutation={bad != create_raw}; problems={found[:4]}",
    )

    bad = trash_raw.replace(
        "OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC",
        "OFlags::WRONLY | OFlags::CREATE | OFlags::NOFOLLOW | OFlags::CLOEXEC",
        1,
    )
    found = create_rename_problems(
        production_rust(create_raw), production_rust(rename_raw),
        production_rust(copy_raw), production_rust(bad), test_create, test_rename,
        test_no_clobber,
    )
    report.check(
        "REQ-SEC-023", "negative-control-trash-claim-o-excl",
        bad != trash_raw and bool(found),
        "removing O_EXCL from the .trashinfo claim is rejected by the trash-claim oracle",
        f"mutation={bad != trash_raw}; problems={found[:4]}",
    )

    bad = trash_raw.replace("libc::RENAME_NOREPLACE,", "0,", 1)
    found = create_rename_problems(
        production_rust(create_raw), production_rust(rename_raw),
        production_rust(copy_raw), production_rust(bad), test_create, test_rename,
        test_no_clobber,
    )
    report.check(
        "REQ-SEC-023", "negative-control-trash-rename-noreplace",
        bad != trash_raw and bool(found),
        "dropping RENAME_NOREPLACE from the trash move/restore helper is rejected",
        f"mutation={bad != trash_raw}; problems={found[:4]}",
    )

    bad = durable_raw.replace(
        "rustix::fs::RenameFlags::NOREPLACE,",
        "rustix::fs::RenameFlags::EXCHANGE,",
        1,
    )
    found = catalog_problems(production_rust(bad), bad)
    report.check(
        "REQ-SEC-023", "negative-control-search-catalog-noreplace",
        bad != durable_raw and bool(found),
        "changing catalog publication from RENAME_NOREPLACE is rejected by the search oracle",
        f"mutation={bad != durable_raw}; problems={found[:4]}",
    )

    namespace = production_rust(read_text(root / NAMESPACE))
    for flag in ("OFlags::CLOEXEC", "ResolveFlags::NO_MAGICLINKS"):
        bad = namespace.replace(flag, "Default::default()")
        found = namespace_problems(bad)
        report.check("REQ-SEC-023", "negative-control-" + flag.split("::")[-1].lower(),
                     bad != namespace and bool(found), "missing namespace flag rejected", str(found))

    bad = location_raw.replace(
        "let parent_dir = open_private_dir(parent)?;",
        "let parent_dir = OpenOptions::new().read(true)"
        ".custom_flags(libc::O_DIRECTORY).open(parent)"
        ".map_err(|error| io_error(error, path))?;",
        1,
    )
    found = trash_root_problems(
        production_rust(bad), production_rust(trash_raw), safety_raw, trash_test_raw,
    )
    report.check(
        "REQ-SEC-023", "negative-control-trash-root-fd",
        bad != location_raw and bool(found),
        "opening the trash root parent without the fd-safe O_NOFOLLOW helper is rejected",
        f"mutation={bad != location_raw}; problems={found[:4]}",
    )

    bad = auth_raw.replace(".create_new(true)", ".create(true)", 1)
    found = known_hosts_problems(production_rust(bad), sftp_raw)
    report.check(
        "REQ-SEC-023", "negative-control-known-hosts-o-excl",
        bad != auth_raw and bool(found),
        "replacing known_hosts O_EXCL create with a replacing create is rejected",
        f"mutation={bad != auth_raw}; problems={found[:4]}",
    )

    bad = sizes_raw.replace("OFlags::EXCL | ", "", 1)
    found = trash_sizes_problems(production_rust(bad), sizes_test_raw)
    report.check(
        "REQ-SEC-023", "negative-control-trash-sizes-o-excl",
        bad != sizes_raw and bool(found),
        "replacing the directorysizes temp O_EXCL create is rejected",
        f"mutation={bad != sizes_raw}; problems={found[:4]}",
    )

    bad = sftp_raw.replace("assert!(local.is_file());", "assert!(true);", 1)
    found = known_hosts_problems(production_rust(auth_raw), bad)
    report.check(
        "REQ-SEC-023", "negative-control-known-hosts-regression",
        bad != sftp_raw and bool(found),
        "weakening the SFTP first-use known_hosts assertion is rejected",
        f"mutation={bad != sftp_raw}; problems={found[:4]}",
    )

    bad = safety_raw.replace(
        "trash::create_private_directory(&layout.root()).is_err()", "true", 1
    )
    found = trash_root_problems(
        production_rust(location_raw), production_rust(trash_raw), bad, trash_test_raw,
    )
    report.check(
        "REQ-SEC-023", "negative-control-trash-root-regression",
        bad != safety_raw and bool(found),
        "weakening the symlinked trash-root refusal assertion is rejected",
        f"mutation={bad != safety_raw}; problems={found[:4]}",
    )


def run(root: Path, report: Report, run_self_test: bool) -> None:
    create = production_rust(read_text(root / CREATE_FILE))
    rename = production_rust(read_text(root / RENAME))
    copy = production_rust((read_text(root / COPY) + "\n" + read_text((root / COPY).with_suffix("") / "execute.rs")))
    trash = production_rust((read_text(root / TRASH) + "\n" + read_text((root / TRASH).with_suffix("") / "publish.rs") + "\n" + read_text((root / TRASH).with_suffix("") / "manage.rs") + "\n" + read_text((root / TRASH).with_suffix("") / "listing.rs") + "\n" + read_text((root / TRASH).with_suffix("") / "portal.rs")))
    location = production_rust(read_text(root / TRASH_LOCATION))
    sizes = production_rust(read_text(root / TRASH_SIZES))
    durable = production_rust(read_text(root / SEARCH_DURABLE))
    auth = production_rust(read_text(root / STORAGE_AUTH))

    test_create = read_text(root / TEST_CREATE_FILE)
    test_rename = read_text(root / TEST_RENAME)
    test_no_clobber = read_text(root / TEST_TRASH_NO_CLOBBER)
    safety_raw = read_text(root / TEST_TRASH_SAFETY)
    trash_test_raw = read_text(root / TEST_TRASH)
    sizes_test_raw = read_text(root / TEST_TRASH_SIZES)
    sftp_raw = read_text(root / SFTP_ACCEPTANCE)
    durable_raw = read_text(root / SEARCH_DURABLE)

    problems = create_rename_problems(
        create, rename, copy, trash, test_create, test_rename, test_no_clobber,
    )
    report.check(
        "REQ-SEC-023", "exclusive-create-and-noreplace-move",
        not problems,
        "create_file/copy use O_CREAT|O_EXCL|O_NOFOLLOW on pinned parents; rename and "
        "trash use libc::RENAME_NOREPLACE via linux::rename, report EEXIST and refuse an "
        "unsupported filesystem on the no-clobber move; the .trashinfo claim is "
        "openat(CREATE|EXCL|NOFOLLOW); trash_impl and restore move with rename_noreplace; "
        "regression tests cover occupied destinations, a two-way racing rename and a trash "
        "name collision; no try_exists/.exists guard appears in these production paths. "
        "Residual: source oracle plus regression tests, not an exhaustive syscall-race harness",
        "; ".join(problems[:10]),
    )

    problems = catalog_problems(durable, durable_raw)
    report.check(
        "REQ-SEC-023", "search-catalog-published-with-noreplace",
        not problems,
        "durable::obtain holds the exclusive index lock, creates the marker with "
        "File::create_new inside a private .catalog-* temp directory, then publishes the "
        "catalog/text slot with rustix renameat_with(RenameFlags::NOREPLACE) and maps a "
        "failure to an error before Index::create_in_dir; no existence guard or replacing "
        "fs::rename in obtain; lost_events_invalidate_only_the_affected_generation exercises "
        "obtain publication and reuse. Residual: no deterministic concurrent catalog publisher test",
        "; ".join(problems[:10]),
    )

    problems = namespace_problems(production_rust(read_text(root / NAMESPACE)))
    problems.extend(trash_root_problems(location, trash, safety_raw, trash_test_raw))
    report.check(
        "REQ-SEC-023", "trash-root-created-through-descriptor",
        not problems,
        "create_private_directory opens the parent O_DIRECTORY|O_NOFOLLOW, mkdirat + openat "
        "O_NOFOLLOW relative to that fd, checks descriptor type/uid and tightens via fd "
        "set_permissions; ensure_layout/ensure_layout_fd build files/info the same way; no "
        "create_dir_all, fs::set_permissions or fs::rename guard in location.rs or production "
        "trash.rs; trash_safety/trash symlink tests assert refusal and untouched targets. "
        "Residual: no root-privileged foreign-owner end-to-end fixture",
        "; ".join(problems[:10]),
    )

    problems = known_hosts_problems(auth, sftp_raw)
    report.check(
        "REQ-SEC-023", "known-hosts-exclusive-create-then-append",
        not problems,
        "remember_key takes a nonblocking exclusive flock on the directory, rechecks "
        "known_keys, creates known_hosts with beneath + NOFOLLOW/CLOEXEC + mode 0600, and "
        "only on AlreadyExists opens append + NOFOLLOW/CLOEXEC, writes the key, then fsyncs "
        "the file and directory; no try_exists guard or replace primitive. The SFTP example "
        "asserts first-use confirmation writes data/hics-files/known_hosts and a changed key "
        "is refused. Residual: append-to-existing-file branch is source-verified, not separately raced",
        "; ".join(problems[:10]),
    )

    problems = trash_sizes_problems(sizes, sizes_test_raw)
    report.check(
        "REQ-SEC-023", "trash-sizes-exclusive-temporary",
        not problems,
        "trash_sizes::write creates the pid-suffixed .directorysizes.*.tmp with beneath "
        "(O_EXCL), writes and fsyncs it, atomically renames it over directorysizes, and removes "
        "the temporary on error; no existence-check guard; the atomic-write regression test "
        "round-trips the cache and asserts no temporary remains. Final atomic replacement of "
        "the cache is the trash-spec design; O_EXCL protects the temporary creation. Residual: "
        "no concurrent directorysizes writer test",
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
            f"qa/sec-023/acceptance.py: {root} is not a hics-files checkout",
            file=sys.stderr,
        )
        return 2
    report = Report()
    run(root, report, not args.skip_self_test)
    return report.emit()


if __name__ == "__main__":
    sys.exit(main(sys.argv))
