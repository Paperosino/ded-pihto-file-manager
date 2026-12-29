"""Trace only synthetic filesystem fixtures. Never capture file contents."""
import hashlib
import json
import os
import re
import subprocess
import tempfile
from pathlib import Path

CASES = {
    "qt": {
        "bookmarks::edit_keeps_directory_and_refuses_a_replaced_lock":
            (r'openat2\(\d+, "bookmarks\.lock", .*RESOLVE_NO_MAGICLINKS.*RESOLVE_BENEATH',
             r'renameat2\((\d+), "\.hics-pending-[^"]+", \1, "bookmarks\.toml", RENAME_NOREPLACE'),
        "places::section_state_is_bounded_and_never_redirects":
            (r'renameat2\((\d+), "\.hics-pending-[^"]+", \1, "places-sections", RENAME_NOREPLACE',
             r'renameat2\((\d+), "\.hics-pending-[^"]+", \1, "places-sections", 0'),
        "preferences::persistence::config_and_backup_follow_pinned_parent":
            (r'openat2\(\d+, "config\.toml", .*RESOLVE_NO_MAGICLINKS.*RESOLVE_BENEATH',
             r'renameat2\((\d+), "\.hics-pending-[^"]+", \1, "config\.toml\.bak\.1", RENAME_NOREPLACE',
             r'renameat2\((\d+), "\.hics-pending-[^"]+", \1, "config\.toml", 0'),
    },
    "backend-local": {
        "namespace::tests::root_entry_preserves_raw_absolute_chains_and_creation_flags":
            (r'openat2\(\d+, "via-parent", .*RESOLVE_NO_MAGICLINKS.*RESOLVE_BENEATH',),
        "mime::source::mime_probe_refuses_substitution_and_retains_parent":
            (r'openat2\(\d+, "item", .*RESOLVE_NO_MAGICLINKS.*RESOLVE_BENEATH',),
        "trash::publish::claim_probes_and_rollback_stay_with_the_original_pair":
            (r'openat2\(\d+, "files", .*RESOLVE_NO_MAGICLINKS.*RESOLVE_BENEATH',
             r'unlinkat\(\d+, "item\.1\.trashinfo", 0'),
        "watch::tests::registration_observes_pinned_directory_after_name_replacement":
            (r'unshare\(CLONE_FS\)', r'fchdir\(\d+\)', r'inotify_add_watch\(\d+, "\.",'),
    },
    "ops": {
        "journal::retention::tests::rotation_keeps_directory_and_rejects_replaced_leaf":
            (r'renameat\((\d+), "\.journal-[^"]+", \1, "undo-',),
    },
    "search": {
        "durable::directory::catalog_writes_and_mappings_survive_slot_replacement":
            (r'renameat2\((\d+), "\.hics-pending-[^"]+", \1, "one",',
             r'openat2\(\d+, "one", .*RESOLVE_NO_MAGICLINKS.*RESOLVE_BENEATH'),
        "recent::tests::recent_reveal_checks_pinned_target_but_reports_symlink_identity":
            (r'faccessat2\(\d+, "", R_OK, [^)]*AT_EMPTY_PATH',),
        "recent::record::tests::history_merge_survives_directory_swap_without_touching_replacement":
            (r'renameat2\((\d+), "\.hics-pending-[^"]+", \1, "recently-used.xbel", RENAME_NOREPLACE',),
        "recovery::tests::replay_acknowledgement_stays_with_original_generation":
            (r'unlinkat\(\d+, "\.replaying", 0\)',),
        "durable::slot::tests::catalog_retirement_refuses_alias_and_stays_with_locked_parent":
            (r'unlinkat\(\d+, "catalog-v3", AT_REMOVEDIR\)',),
    },
    "storage": {
        "native::transfer::positioned::tests::concurrent_puts_ignore_shared_cursor_and_replacement":
            (r'pread64\(\d+, "ab", 2, 0\)', r'pread64\(\d+, "abcd", 4, 0\)'),
        "native::auth::hosts::tests::pinned_lookup_matches_openssh_hashes_aliases_and_multiple_keys":
            (r'pread64\(\d+, "# ignored.*", \d+, 0\)\s+= [1-9]',),
        "native::auth::hosts::tests::host_file_swaps_and_concurrent_creation_never_receive_an_append":
            (r'openat2\(\d+, "known_hosts", .*RESOLVE_NO_MAGICLINKS.*RESOLVE_BENEATH',),
        "native::bridge::tests::lease::pinned_cleanup_ignores_replaced_runtime_and_mount":
            (r'unlinkat\(\d+, "[^/"]+\.bridge", 0\)',),
    },
}


def binary(package):
    result = subprocess.run(["cargo", "test", "--offline", "--locked", "--lib",
                             "--no-run", "--message-format=json", "-p", "hics-fm-" + package],
                            stdout=subprocess.PIPE, text=True, timeout=600, check=True)
    found = [row["executable"] for row in map(json.loads, result.stdout.splitlines())
             if row.get("executable") and row["profile"]["test"] and
             row["target"]["name"] == "hics_fm_" + package.replace("-", "_")]
    if len(found) != 1:
        raise RuntimeError(f"expected exactly one libtest for {package}")
    return found[0]


def check(log, patterns):
    calls = log.splitlines()
    for pattern in patterns:
        if not any(re.search(pattern, line) and re.search(r' = [0-9]+$', line) for line in calls):
            raise RuntimeError(f"missing successful call: {pattern}")
    for line in calls:
        if re.search(r'(?:rename|renameat2?|unlink|unlinkat|open|openat2?)\(.*?"/[^"]*/(?:\.journal-|\.hics-pending-)', line):
            raise RuntimeError("absolute staging operation")
        if re.search(r'rename(?:at2?)?\(.*?, (?:AT_FDCWD, )?"/[^"]*/recently-used\.xbel"', line):
            raise RuntimeError("absolute history publication")
        if re.search(r'(?:renameat2?|unlinkat)\(AT_FDCWD, "[^"]*/(?:\.hics-pending-|\.replaying|recently-used\.xbel)', line):
            raise RuntimeError("absolute state mutation")


def check_catalog_scans(log, parent):
    scans = 0
    required = {"O_DIRECTORY", "O_CLOEXEC", "RESOLVE_NO_XDEV", "RESOLVE_NO_SYMLINKS",
                "RESOLVE_NO_MAGICLINKS", "RESOLVE_BENEATH"}
    for match in re.finditer(rf'openat2\({parent}, "\.", ([^\n]*)\)\s+= (\d+)$', log, re.M):
        if not required.issubset(re.findall(r'[A-Z_]+', match[1])):
            raise RuntimeError("weak catalog cursor flags")
        # A later open may reuse this fd. Require the directory read before it.
        window = re.split(r'\bopen(?:at2?)?\(', log[match.end():], maxsplit=1)[0]
        if re.search(rf'getdents64\({match[2]}, [^\n]*\)\s+= [1-9]\d*$', window, re.M):
            scans += 1
    if scans < 2:
        raise RuntimeError("missing independent reads of pinned catalog directory")


with tempfile.TemporaryDirectory(prefix="fm-trace-") as directory:
    print("KERNEL", os.uname().release, flush=True)
    trace = Path(directory) / "operations"
    for package, cases in CASES.items():
        exe = binary(package)
        with open(exe, "rb") as stream:
            digest = hashlib.file_digest(stream, "sha256").hexdigest()
        print("LIBTEST", package, digest, exe, flush=True)
        for test, expected in cases.items():
            output = subprocess.check_output(
                ["strace", "-f", "-qq", "-s", "512", "-o", str(trace),
                 "-e", "trace=unshare,fchdir,getdents64,pread64,open,openat,rename,unlink,openat2,renameat,renameat2,unlinkat,inotify_add_watch,faccessat2",
                 exe, "--exact", test], text=True, timeout=40)
            if f"test {test} ... ok" not in output.splitlines():
                raise RuntimeError("no passing test: " + test)
            log = trace.read_text()
            if test.startswith(("native::auth::hosts::", "native::transfer::positioned::")) and re.search(
                    r'open(?:at2?)?\([^\n]*"/proc/(?:thread-)?self/fd/\d+"', log):
                raise RuntimeError("pinned input reopened by pathname")
            if test.startswith("namespace::tests::root_entry") and re.search(
                    r'openat2\(AT_FDCWD, "/[^"]+', log):
                raise RuntimeError("absolute entry bypassed the pinned root")
            if test.startswith(("durable::directory::", "watch::tests::registration_")) and re.search(
                    r'(?:open(?:at2?)?|inotify_add_watch)\([^\n]*"/proc/(?:thread-)?self/fd(?:/\d+)?"', log):
                raise RuntimeError("unexpected procfs descriptor lookup")
            if test.startswith("durable::directory::"):
                opened = re.search(r'openat2\((\d+), "one", [^\n]*O_RDONLY[^\n]*\)\s+= (\d+)', log)
                if not opened or not re.search(
                        rf'pread64\({opened[2]}, "efo", 3, 1\)\s+= 3$', log[opened.end():], re.M):
                    raise RuntimeError("missing positional read on original segment fd")
                check_catalog_scans(log[opened.end():], opened[1])
                if re.search(r'openat2\(\d+, "thread-self/fd"', log):
                    raise RuntimeError("segment reopened through descriptor table")
            check(log, expected)
            print("PASS descriptor", test, flush=True)
