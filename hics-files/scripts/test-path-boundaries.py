"""Trace targeted prebuilt libtests without compiling or changing the shared acceptance contract."""
import argparse
from pathlib import Path
import re
import subprocess
import tempfile

TABLE = r'openat2\(\d+, "thread-self/fd", .*RESOLVE_NO_XDEV.*RESOLVE_NO_MAGICLINKS.*RESOLVE_BENEATH'
STRICT = r'RESOLVE_NO_MAGICLINKS.*RESOLVE_NO_SYMLINKS.*RESOLVE_BENEATH'
LINK = r'openat2\(\d+, "\d+", .*O_NOFOLLOW.*O_PATH.*RESOLVE_NO_XDEV.*' + STRICT
CASES = {
    "meta": {
        "file::tests::metadata_rejects_redirects_and_keeps_original_inode": [
            r'openat2\(\d+, "[^"]*/root/original", .*O_PATH.*' + STRICT,
            TABLE, r'openat2\(\d+, "\d+", .*O_NONBLOCK.*resolve=0,?\}',
            r'openat2\(\d+, "\.", .*O_DIRECTORY.*' + STRICT,
        ],
    },
    "storage": {
        "shares::tests::probe_refuses_redirected_ancestor_and_foreign_mount_id": [
            r'openat2\(\d+, "[^"]*/mounted", .*O_DIRECTORY.*' + STRICT,
            r'openat2\(\d+, "[^"]*/mounted", .*O_PATH.*' + STRICT,
        ],
        "shares::isolated::tests::unexpected_open_descriptor_refuses_worker_entry": [
            TABLE, r'openat2\(\d+, "\.", .*O_DIRECTORY.*RESOLVE_NO_XDEV.*' + STRICT,
        ],
    },
    "local": {
        "namespace::tests::watch_path_rejects_regular_targets_and_substituted_entries": [TABLE, LINK],
        "watch::tests::registration_observes_pinned_directory_after_name_replacement": [
            TABLE, LINK, r'inotify_add_watch\(\d+, "/proc/thread-self/fd/\d+",',
        ],
        "handle::tests::stalled_read_times_out_before_worker_returns": [],
        "handle::tests::earlier_deadline_and_cancellation_survive_read_limit": [],
    },
}


def check(log, patterns):
    if re.search(r'open(?:at2?)?\([^\n]*"/proc/(?:thread-)?self/fd(?:/\d+)?"', log):
        raise ValueError("absolute descriptor lookup")
    for pattern in patterns:
        match = re.search(pattern + r'[^\n]*\)\s+= \d+', log)
        if not match:
            raise ValueError("missing successful syscall: " + pattern)
        log = log[match.end():]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for package in CASES:
        parser.add_argument("--" + package, type=Path, required=True)
    args = vars(parser.parse_args())
    with tempfile.TemporaryDirectory(prefix="path-trace-") as directory:
        trace = Path(directory) / "trace"
        for package, cases in CASES.items():
            for case, patterns in cases.items():
                output = subprocess.check_output([
                    "strace", "-f", "-qq", "-s", "512", "-o", str(trace),
                    "-e", "trace=open,openat,openat2,inotify_add_watch",
                    str(args[package].resolve(strict=True)), "--exact", case,
                ], text=True, timeout=40)
                if f"test {case} ... ok" not in output.splitlines():
                    raise ValueError("missing libtest: " + case)
                check(trace.read_text(), patterns)
                print("PASS", case)


if __name__ == "__main__":
    main()
