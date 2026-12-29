"""Supplement the four fd-relative plans on prebuilt libtests. Does not publish receipts."""
import argparse
import hashlib
import os
from pathlib import Path
import re
import runpy
import subprocess
import tempfile

SCRIPTS = Path(__file__).resolve().parent
LOCAL = SCRIPTS.parent / "crates/hics-fm-backend-local/tests"
RULES = runpy.run_path(str(SCRIPTS / "test-path-boundaries.py"))
XATTR = ["sys::xattr_fd::tests::" + name for name in (
    "procfs_alias_is_trusted_procfs_only", "regular_descriptor_never_uses_symlink_procfs_exception",
    "pinned_symlink_alias_survives_path_substitution", "removed_symlink_keeps_pinned_procfs_alias",
    "dangling_symlink_never_touches_target", "symlink_fd_xattrs_never_operate_on_referent")]
COPY = "copy::reopen::tests::detached_pin_keeps_read_only_cursor_and_rejects_replacement_link"


def require(ok, message):
    if not ok:
        raise ValueError(message)


def verdict(text, status, names, failed=False):
    result = "FAILED" if failed else "ok"
    require(status == (101 if failed else 0), "unexpected exit status")
    require(not re.search(r"(?im)^\s*(?:SKIP(?:PED)?|BLOCKED)\b", text), "skipped scenario")
    actual = [line for line in text.splitlines() if line.startswith("test ")]
    summary = (f"test result: {result}. {0 if failed else len(names)} passed; "
               f"{int(failed)} failed; 0 ignored; 0 measured;")
    require(len(actual) == len(names) + 1 and actual[-1].startswith(summary)
            and sorted(actual[:-1]) == sorted(f"test {name} ... {result}" for name in names),
            f"unexpected libtest verdict: {actual}")


def probe(out, tag, exe, names, calls="", faults=0):
    print("PROBE", tag, flush=True)
    trace = out / (tag + ".trace")
    args = []
    if calls:
        args = ["strace", "-f", "-qq", "-s", "512", "-o", str(trace), "-e", "trace=" + calls]
        if names == XATTR:
            args.append("-yy")
        if faults:
            args.append(f"--inject=openat2:error=EAGAIN:when=2..{1+faults}")
    cmd = args + [str(exe), "--exact", *names, "--test-threads=1", "--format", "pretty", "--show-output", "--color", "never"]
    done = subprocess.run(cmd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, timeout=90)
    (out / (tag + ".log")).write_text(done.stdout)
    verdict(done.stdout, done.returncode, names, faults == 4)
    return trace.read_text() if calls else ""


def copy_retries(out, exe):
    audit = runpy.run_path(str(LOCAL / "copy_reopen_trace.py"))
    for count in (3, 4):
        log = probe(out, f"copy-{count}", exe, [COPY], "open,openat,openat2,readlinkat,statx", count)
        RULES["verify_retries"](log, RULES["REOPEN"], count)
        if count == 3:
            lines = log.splitlines()
            require(audit["check"](lines) == ["direct", "direct"], "legacy copy route")
            audit["check_identity"](lines)
        else:
            require("thread-self/fd" not in log and "resolve=0" not in log and
                    len(re.findall(r'openat2\(\d+, ""', log)) == 4, "fallback after EAGAIN")


def check_publication(log):
    table = re.search(RULES["TABLE"] + r'.*\)\s+= (\d+)$', log, re.M)
    source = re.search(r'openat2\(\d+, "[^"]+/source", .*O_PATH.*RESOLVE_NO_MAGICLINKS.*RESOLVE_BENEATH.*\)\s+= (\d+)$',
                       log, re.M)
    require(source and table and source.end() < table.start(), "missing source or descriptor table")
    leaf = rf'openat2\({table[1]}, "{source[1]}", '
    checks = list(re.finditer(leaf + r'.*\)\s+= (\d+)$', log, re.M))
    require(len(checks) == 3 and table.end() < checks[0].start() and
            all(re.match(RULES["LINK"], call[0]) for call in checks), "unexpected numeric lookups")
    require(re.search(rf'readlinkat\({checks[0][1]}, "", ".*moved-.*\)\s+= [1-9]',
                      log[checks[0].end():checks[1].start()]), "missing name of moved inode")
    for i, name, result in ((1, "source", "-1 EEXIST"), (2, "copy", "0")):
        window = log[checks[i].end():checks[i+1].start() if i == 1 else None]
        require(re.search(rf'linkat\({table[1]}, "{source[1]}", \d+, "{name}", AT_SYMLINK_FOLLOW\)\s+= {result}\b',
                          window), "missing publication through verified table")


def check_readers(log):
    matches = re.findall(RULES["REOPEN"] + r'.*\)\s+= \d+$', log, re.M)
    require(len(matches) == len(re.findall(r'openat2\(\d+, ""', log)) == 2 and
            RULES["reopen_route"](log) == "empty-path" and
            len({call.split(",", 1)[0] for call in matches}) == 1 and
            all({"O_RDONLY", "O_CLOEXEC", "O_NOCTTY", "O_NONBLOCK"} <= set(re.findall(r"O_[A-Z_]+", call))
                and not re.search(r'O_(?:WRONLY|RDWR|PATH)', call) for call in matches)
            and not re.search(RULES["TABLE"], log), "expected two strict read-only cursors")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    inputs = ("local", "vfs", "search", "qt", "recursive", "copy")
    for name in (*inputs, "out"):
        parser.add_argument("--" + name, type=Path, required=True)
    args = parser.parse_args()
    out = args.out
    os.umask(0o077)
    for path in (out.parent, tempfile.gettempdir()):
        fs = subprocess.check_output(["findmnt", "-n", "-o", "FSTYPE", "-T", path], text=True).strip()
        require(fs and fs not in ("tmpfs", "ramfs"), "disk-backed fixtures required")
    out.mkdir(mode=0o700)
    revision = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=SCRIPTS, text=True).strip()
    print("HEAD", revision, "KERNEL", os.uname().release, flush=True)
    binaries = {name: getattr(args, name).resolve(strict=True) for name in inputs}
    local, vfs, search = binaries["local"], binaries["vfs"], binaries["search"]
    stamps = {binary: binary.stat() for binary in binaries.values()}
    for name, binary in binaries.items():
        with binary.open("rb") as stream:
            print("LIBTEST", name, hashlib.file_digest(stream, "sha256").hexdigest(), binary, flush=True)
    probe(out, "sources", local, [
        "copy::execute::tests::window_source_rewalks_swapped_parents_and_pins_leaf_links",
        "copy::reopen::tests::direct_reopen_requires_same_inode_kind_and_mount",
        "copy::reopen::tests::only_unknown_flag_allows_legacy_reopen",
        "copy::tests::path_replacement_does_not_switch_pinned_source",
        "copy::tests::rename_of_pinned_source_continues_operation",
        "permission_edit::tests::revoked_setgid_is_not_reapplied_to_the_same_inode",
        "watch::tests::exhausted_instance_budget_selects_real_polling_and_errno_policy_is_explicit"])
    probe(out, "portal", binaries["copy"], ["portal_copy_uses_only_the_granted_inode"])
    probe(out, "tree", binaries["recursive"], ["new_moved_deleted_and_recreated_subtrees_respect_depth_and_links"])
    probe(out, "xdg", binaries["qt"], [
        "view_store::important_places_watch::tests::event_read_errors_preserve_policy_and_corrupt_preferences",
        "view_store::important_places_watch::tests::real_events_replace_delete_recreate_and_preserve_view_state"])
    probe(out, "resolution", vfs, ["resolution::tests::descriptor_leaf_must_be_a_procfs_link",
                                   "resolution::tests::only_initial_einval_can_select_numeric_reopen"])
    probe(out, "mounts", vfs, ["mounts::tests::mount_tables_use_one_proc_task_and_refuse_redirects",
                               "mounts::tests::native_refresh_preserves_procfs_throttle"])
    probe(out, "watch", local, ["sys::inotify::tests::mountinfo_events_stay_with_the_pinned_task"])
    probe(out, "catalog", search, ["durable::slot::tests::catalog_parent_exchange_never_enters_a_redirected_tree",
                                    "durable::directory::tests::segment_rejects_overrun_and_truncated_reads"])
    audit = runpy.run_path(str(LOCAL / "xattr_trace.py"))
    xattrs = probe(out, "xattr", local, XATTR, "close,openat2,listxattr,getxattr,setxattr,lgetxattr,"
                   "lsetxattr,llistxattr,listxattrat,getxattrat,setxattrat").splitlines()
    audit["check"](xattrs)
    audit["controls"](xattrs)
    pin = probe(out, "pin", local, ["namespace::tests::published_inode_and_raw_name_survive_replacement"],
                "openat2,readlinkat,linkat")
    check_publication(pin)
    move = probe(out, "move", local, [
        "tests::guarded_directory_move_cancels_before_rename_and_reports_committed_name_afterwards"],
        "openat2,statx,renameat2")
    require(len(re.findall(r'renameat2\(\d+, "src", \d+, "dst", RENAME_NOREPLACE\)\s+= 0', move)) == 1,
            "expected one committed directory rename")
    retry = runpy.run_path(str(SCRIPTS / "test-resolution-retry.py"))
    for faults in (3, 4):
        retry["run"](local, faults, out / f"exchange-{faults}")
    check_readers(probe(out, "readers", vfs, [
        "resolution::tests::read_pin_opens_path_only_file_with_independent_cursors"], "openat2,statx"))
    copy_retries(out, local)
    probe(out, "owner", local, [
        "copy::tests::owner_sgid_sticky_and_privilege_bits_follow_the_required_stage_order"])
    require(subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=SCRIPTS, text=True).strip() == revision,
            "revision changed during the run")
    for binary, before in stamps.items():
        after = binary.stat()
        require(os.path.samestat(before, after) and before.st_ctime_ns == after.st_ctime_ns,
                f"binary changed during the run: {binary}")
    print("PASS supplemental proc checks", revision)


if __name__ == "__main__":
    main()
