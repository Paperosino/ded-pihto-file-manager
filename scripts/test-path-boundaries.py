"""Trace targeted prebuilt libtests without compiling or changing the shared acceptance contract."""
import argparse
import hashlib
import os
from pathlib import Path
import re
import subprocess
import tempfile

TABLE = r'openat2\(\d+, "thread-self/fd", .*RESOLVE_NO_XDEV.*RESOLVE_NO_MAGICLINKS.*RESOLVE_BENEATH'
STRICT = r'RESOLVE_NO_MAGICLINKS.*RESOLVE_NO_SYMLINKS.*RESOLVE_BENEATH'
LINK = r'openat2\(\d+, "\d+", .*O_NOFOLLOW.*O_PATH.*RESOLVE_NO_XDEV.*' + STRICT
REOPEN = (r'openat2\(\d+, "", (?=[^\n]*O_NONBLOCK)(?=[^\n]*(?:O_EMPTYPATH|0x4000000\b))'
          r'.*RESOLVE_NO_XDEV.*' + STRICT)
PROBE = "shares::tests::probe_refuses_redirected_ancestor_and_foreign_mount_id"
UUID = "mounts::volume::tests::device_alias_uses_path_handle"
CURSORS = "namespace::tests::reopening_survives_unlink_and_keeps_offsets_independent"
META = "file::tests::metadata_rejects_redirects_and_keeps_original_inode"
WATCH = "watch::tests::registration_observes_pinned_directory_after_name_replacement"
ALIAS = "sys::inotify::tests::application_watch_accepts_alias_but_rejects_descriptor_redirect"
REGULAR = "watch::tests::registration_rejects_regular_file_without_changing_cwd"
CASES = {
    "vfs": {
        UUID: [
            r'openat2\(\d+, "null", .*O_PATH.*RESOLVE_NO_XDEV.*RESOLVE_NO_MAGICLINKS.*RESOLVE_BENEATH',
            TABLE, LINK, r'readlinkat\(\d+, "", "/dev/null",',
        ],
    },
    "meta": {
        META: [
            r'openat2\(AT_FDCWD, "/", .*O_PATH.*RESOLVE_NO_MAGICLINKS.*RESOLVE_NO_SYMLINKS',
            r'openat2\(\d+, "[^"]*/root/original", .*O_PATH.*' + STRICT,
            REOPEN,
            r'openat2\(\d+, "\.", .*O_DIRECTORY.*' + STRICT,
        ],
    },
    "storage": {
        PROBE: [
            r'openat2\(\d+, "[^"]*/mounted", .*O_DIRECTORY.*' + STRICT,
            r'openat2\(\d+, "[^"]*/mounted", .*O_PATH.*' + STRICT,
        ],
        "shares::isolated::tests::unexpected_open_descriptor_refuses_worker_entry": [
            TABLE, r'openat2\(\d+, "\.", .*O_DIRECTORY.*RESOLVE_NO_XDEV.*' + STRICT,
        ],
    },
    "local": {
        CURSORS: [REOPEN, REOPEN],
        "namespace::tests::fallback_rejects_numeric_symlink_outside_procfs": [LINK],
        ALIAS: [
            r'openat2\(\d+, "[^"]*/alias", .*RESOLVE_NO_MAGICLINKS.*RESOLVE_BENEATH',
            r'unshare\(CLONE_FS', r'fchdir\(\d+', r'inotify_add_watch\(\d+, "\.",',
        ],
        REGULAR: [r"unshare\(CLONE_FS"],
        WATCH: [
            r'openat2\(\d+, "[^"]*/initial", .*RESOLVE_NO_MAGICLINKS.*RESOLVE_BENEATH',
            r'unshare\(CLONE_FS', r'fchdir\(\d+', r'inotify_add_watch\(\d+, "\.",',
        ],
        "handle::tests::stalled_read_times_out_before_worker_returns": [],
        "handle::tests::earlier_deadline_and_cancellation_survive_read_limit": [],
    },
}


def check_watch(log, case):
    # These three fixtures create exactly one inotify instance each. Match
    # every transition, including errors, so a later success cannot hide one.
    rows = [line.split(maxsplit=1) for line in log.splitlines()]
    steps = [(i, tid, call) for i, (tid, call) in enumerate(rows)
             if call.startswith(("unshare(", "fchdir(", "chdir(", "inotify_add_watch("))]
    instances = [(i, tid, call) for i, (tid, call) in enumerate(rows) if call.startswith("inotify_init1(")]
    if len(instances) != 1 or len(steps) != {WATCH: 3, ALIAS: 6, REGULAR: 2}[case]:
        raise ValueError("unexpected inotify registration sequence")
    start, owner, init = instances[0]
    observer = re.fullmatch(r'inotify_init1\([^)]*\)\s+= (\d+)', init)
    if not observer or start >= steps[0][0]:
        raise ValueError("missing observer before registration")
    previous = -1
    directory = None
    for offset in range(0, len(steps), 3):
        at, worker, split = steps[offset]
        _, entrant, enter = steps[offset + 1]
        if (worker == owner or worker != entrant or not re.fullmatch(r'unshare\(CLONE_FS\)\s+= 0', split)):
            raise ValueError("watch cwd not private to a separate worker")
        if case == REGULAR:
            if not re.fullmatch(r'fchdir\(\d+\)\s+= -1 ENOTDIR .*', enter):
                raise ValueError("regular file did not fail at fchdir")
            return
        end, installer, mark = steps[offset + 2]
        if installer != worker or not re.fullmatch(
                rf'inotify_add_watch\({observer[1]}, "\.", [^)]*\bIN_ONLYDIR\b[^)]*\)\s+= \d+', mark):
            raise ValueError("unexpected watch owner, instance, target or mask")
        pins = []
        for i in range(previous + 1, at):
            tid, call = rows[i]
            pin = re.fullmatch(r'openat2\((\d+), "([^"]+)", (.*)\)\s+= (\d+)', call)
            if tid == owner and pin and 'O_DIRECTORY' in pin[3] and 'O_PATH' in pin[3]:
                pins.append((i, pin))
        if len(pins) != 1:
            raise ValueError("expected one directory pin before registration")
        pos, pin = pins[0]
        if (pin[2].startswith("/") or not {"RESOLVE_NO_MAGICLINKS", "RESOLVE_BENEATH"}.issubset(
                re.findall(r'RESOLVE_[A-Z_]+', pin[3])) or not re.fullmatch(rf'fchdir\({pin[4]}\)\s+= 0', enter)):
            raise ValueError("worker did not enter the strict directory pin")
        root_flags = {"O_DIRECTORY", "O_PATH", "RESOLVE_NO_MAGICLINKS", "RESOLVE_NO_SYMLINKS"}
        roots = [i for i in range(previous + 1, pos) if rows[i][0] == owner
                 and re.fullmatch(rf'openat2\(AT_FDCWD, "/", .*\)\s+= {pin[1]}', rows[i][1])
                 and root_flags.issubset(re.findall(r'[A-Z_]+', rows[i][1]))]
        if len(roots) != 1:
            raise ValueError("unverified root of watch lookup")
        if case == WATCH:
            initial = "/" + pin[2]
            moved = initial.removesuffix("/initial") + "/moved"
            if not initial.endswith("/initial") or not any(
                    tid == owner and re.fullmatch(rf'rename\("{re.escape(initial)}", "{re.escape(moved)}"\)\s+= 0', call)
                    for tid, call in rows[pos + 1:at]):
                raise ValueError("missing replacement after pin and before isolation")
        elif not offset:
            if not pin[2].endswith("/alias"):
                raise ValueError("first watch did not pin the alias")
            directory = pin[2].removesuffix("/alias")
        elif pin[2] != directory:
            raise ValueError("second watch did not pin the alias target")
        for fd, opened, until in ((pin[1], roots[0], pos), (pin[4], pos, end), (observer[1], start, end)):
            if any(re.match(rf'close\({fd}\)|close_range\(|dup[23]\(\d+, {fd}[,)]', call)
                   for _, call in rows[opened + 1:until]):
                raise ValueError("descriptor lifetime interrupted before registration")
        previous = end


def check_named_metadata(log):
    # The integrated metadata test opens and revalidates the name on both
    # sides of a replacement. Require every lookup on the original dirfd.
    if re.search(r'openat2\(\d+, "(?:\d*|thread-self/fd)"', log):
        raise ValueError("unexpected descriptor reopen in named metadata path")
    lines = log.splitlines()
    calls = [i for i, line in enumerate(lines)
             if re.search(r'openat2\([^"]*"[^"]*/root/original"', line)]
    if len(calls) != 5:
        raise ValueError("expected initial metadata pin and two pin/read pairs")
    between = "\n".join(lines[calls[2] + 1:calls[3]])
    anchors = set()
    for i, pin in zip(calls, (True, True, False, True, False), strict=True):
        line = lines[i]
        call = re.search(r'openat2\((\d+), "([^"]+/root/original)", '
                         r'\{flags=([^,]+), resolve=([^}]+)\}, \d+\)\s+= \d+$', line)
        if not call:
            raise ValueError("missing successful relative metadata lookup")
        anchors.add(call.group(1, 2))
        flags = {"O_RDONLY", "O_NOFOLLOW", "O_CLOEXEC"}
        flags.update({"O_PATH"} if pin else {"O_NOCTTY", "O_NONBLOCK"})
        required = {"RESOLVE_NO_MAGICLINKS", "RESOLVE_NO_SYMLINKS", "RESOLVE_BENEATH"}
        if set(call[3].split("|")) - {"O_LARGEFILE"} != flags or not required <= set(call[4].split("|")):
            raise ValueError("incorrect metadata flags or resolution policy")
    if len(anchors) != 1:
        raise ValueError("metadata lookup changed directory or name")
    _, name = anchors.pop()
    if not re.search(r'openat\(AT_FDCWD, "/' + re.escape(name) +
                     r'", O_WRONLY\|O_CREAT\|O_TRUNC\|O_CLOEXEC, \d+\)\s+= \d+', between):
        raise ValueError("missing replacement between metadata lookups")


def check(log, patterns):
    if re.search(r'open(?:at2?)?\([^\n]*"/proc/(?:thread-)?self/fd(?:/\d+)?"', log):
        raise ValueError("absolute descriptor lookup")
    if re.search(r'inotify_add_watch\(\d+, "(?!\.")', log):
        raise ValueError("watch registration bypassed private cwd")
    if reopen_route(log) == "numeric-resolve=0":
        raise ValueError("numeric procfs reopen with resolve=0 is not a strict lookup")
    if patterns == CASES["meta"][META] and not re.search(r'openat2\(\d+, ""', log):
        check_named_metadata(log)
        patterns = [*patterns[:2], r'openat2\(\d+, "[^"]*/root/original", .*O_NONBLOCK.*' + STRICT,
                    r'openat2\(\d+, "\.", .*O_DIRECTORY.*RESOLVE_NO_XDEV.*' + STRICT]
    if REOPEN in patterns:
        attempts = list(re.finditer(REOPEN + r'[^\n]*\)\s+= ([^\n]+)', log))
        empty = re.findall(r'openat2\(\d+, ""', log)
        if len(attempts) != len(empty) or len(attempts) != patterns.count(REOPEN):
            raise ValueError("unexpected number of strict empty-path reopens")
        for i, attempt in enumerate(attempts):
            flags = set(re.findall(r'\bO_[A-Z_]+\b', attempt[0]))
            access = "O_RDONLY" if i == 0 else "O_RDWR"
            if flags - {"O_EMPTYPATH", "O_LARGEFILE"} != {access, "O_CLOEXEC", "O_NONBLOCK", "O_NOCTTY"}:
                raise ValueError("unexpected mode or flags for independent reopen")
        if any(m[1].startswith("-1 EINVAL ") for m in attempts):
            raise ValueError("O_EMPTYPATH rejected with EINVAL; legacy reopen cannot prove strict resolution")
        if re.search(TABLE, log):
            raise ValueError("unexpected procfs fallback")
        if any(not m[1].isdigit() for m in attempts):
            raise ValueError("empty-path reopen failed")
    for pattern in patterns:
        match = re.search(pattern + r'[^\n]*\)\s+= \d+', log)
        if not match:
            raise ValueError("missing successful syscall: " + pattern)
        log = log[match.end():]


def retry_position(log, pattern):
    # strace counts injections per thread, including unsuccessful lookups.
    counts = {}
    for line in log.splitlines():
        task = re.match(r'\s*(\d+)\s+openat2\(', line)
        if task:
            tid = task[1]
            counts[tid] = counts.get(tid, 0) + 1
            if re.search(pattern, line) and re.search(r'\)\s+= \d+$', line):
                return counts[tid]
    raise ValueError("missing injection target")


def verify_retries(log, pattern, count):
    calls = [s for s in log.splitlines() if re.search(pattern, s)]
    injected = [line for line in calls if "EAGAIN" in line and "INJECTED" in line]
    if len(injected) != count or calls[:count] != injected or log.count("INJECTED") != count:
        raise ValueError("EAGAIN did not affect the selected lookup")
    if len({re.split(r'\)\s+= ', line, maxsplit=1)[0] for line in calls[:4]}) != 1:
        raise ValueError("retry changed thread or lookup arguments")
    if count == 3:
        if len(calls) < 4 or not re.search(r'\)\s+= \d+$', calls[3]):
            raise ValueError("third retry did not succeed")
    elif len(calls) != 4:
        raise ValueError("lookup exceeded three retries")


def reopen_route(log):
    if re.search(r'openat2\(\d+, "\d+", [^\n]*resolve=0[,}]', log):
        return "numeric-resolve=0"
    if re.search(r'openat2\(\d+, ""', log):
        return "empty-path"
    return "named"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for package in CASES:
        parser.add_argument("--" + package, type=Path, required=True)
    parser.add_argument("--trace-dir", type=Path, help="new private directory for raw syscall traces")
    args = vars(parser.parse_args())
    archive = args.pop("trace_dir")
    if archive is not None:
        archive.mkdir(mode=0o700)
    print("KERNEL", os.uname().release, flush=True)
    with tempfile.TemporaryDirectory(prefix="path-trace-") as directory:
        trace = Path(directory) / "trace"
        for package, cases in CASES.items():
            binary = args[package].resolve(strict=True)
            with binary.open("rb") as stream:
                digest = hashlib.file_digest(stream, "sha256").hexdigest()
            print("LIBTEST", package, digest, binary, flush=True)
            for case, patterns in cases.items():
                stem = package + "-" + case.replace("::", "-")
                if archive is not None:
                    trace = archive / (stem + ".trace")
                command = [
                    "strace", "-f", "-qq", "-s", "512", "-o", str(trace),
                    "-e", "trace=unshare,fchdir,open,openat,openat2,readlinkat,inotify_add_watch",
                ]
                watch = case in (WATCH, ALIAS, REGULAR)
                if watch:
                    command[-1] += ",inotify_init1,chdir,close,close_range,dup2,dup3,rename"
                test = [str(binary), "--exact", case]
                output = subprocess.check_output(command + test, text=True, timeout=40)
                if f"test {case} ... ok" not in output.splitlines():
                    raise ValueError("missing libtest: " + case)
                log = trace.read_text()
                if case in (META, CURSORS):
                    print("REOPEN", case, reopen_route(log), flush=True)
                check(log, patterns)
                if watch:
                    check_watch(log, case)
                if case in (PROBE, UUID, WATCH):
                    start = retry_position(log, patterns[0])
                    for count in (3, 4):
                        inject = f"--inject=openat2:error=EAGAIN:when={start}..{start+count-1}"
                        if archive is not None:
                            trace = archive / f"{stem}-eagain-{count}.trace"
                            command[command.index("-o") + 1] = str(trace)
                        result = subprocess.run(command + [inject] + test, text=True,
                                                capture_output=True, timeout=40)
                        code, verdict = (0, "ok") if count == 3 else (101, "FAILED")
                        if result.returncode != code or f"test {case} ... {verdict}" not in result.stdout.splitlines():
                            raise ValueError(f"{case} {count} injected faults: {result}")
                        retry_log = trace.read_text()
                        verify_retries(retry_log, patterns[0], count)
                        if case == WATCH:
                            if count == 3:
                                check(retry_log, patterns)
                                check_watch(retry_log, case)
                            elif re.search(r"\b(?:inotify_init1|inotify_add_watch|fchdir)\(", retry_log):
                                raise ValueError("registered a watch after exhausted retries")
                print("PASS", case)


if __name__ == "__main__":
    main()
