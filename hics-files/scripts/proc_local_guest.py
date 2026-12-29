"""Validate the backend-local portion of the isolated procfs guest report."""
from pathlib import Path
import re
import runpy
import sys

HERE = Path(__file__).resolve().parent
TESTS = HERE.parent / "crates/hics-fm-backend-local/tests"
RULES = runpy.run_path(str(HERE / "test-path-boundaries.py"))
COPY = "copy::reopen::tests::detached_pin_keeps_read_only_cursor_and_rejects_replacement_link"
XATTR = ["sys::xattr_fd::tests::" + name for name in (
    "procfs_alias_is_trusted_procfs_only", "regular_descriptor_never_uses_symlink_procfs_exception",
    "pinned_symlink_alias_survives_path_substitution", "removed_symlink_keeps_pinned_procfs_alias",
    "dangling_symlink_never_touches_target", "symlink_fd_xattrs_never_operate_on_referent")]


def section(lines, label, names):
    start, trace, finish = "BEGIN " + label, "TRACE " + label, "END " + label + " 0"
    if [line for line in lines if line.startswith((start, trace, "END " + label))] != [start, trace, finish]:
        raise ValueError(f"{label}: missing unique successful run")
    begin, middle, end = map(lines.index, (start, trace, finish))
    if not begin < middle < end - 1:
        raise ValueError(f"{label}: missing trace")
    output = lines[begin + 1:middle]
    summary = f"test result: ok. {len(names)} passed; 0 failed; 0 ignored; 0 measured;"
    if (sorted(line for line in output if line.startswith("test ") and not line.startswith("test result:"))
            != sorted(f"test {name} ... ok" for name in names)
            or sum(line.startswith("test result:") for line in output) != 1
            or sum(line.startswith(summary) for line in output) != 1
            or any(re.match(r"\s*(?:SKIP(?:PED)?|BLOCKED)\b", line, re.I) for line in output)):
        raise ValueError(f"{label}: test selection, skip or failure")
    return lines[middle + 1:end]


def detached(lines, leaf):
    log = "\n".join(lines)
    pin = re.search(r'openat2\((\d+), "([^"]*)", ([^\n]*)\)\s+= (\d+)$', log, re.M)
    flags = {"O_PATH", "O_CLOEXEC", "RESOLVE_BENEATH", "RESOLVE_NO_MAGICLINKS"}
    if leaf == "input":
        flags.add("O_NOFOLLOW")
    if not pin or not flags <= set(re.findall(r'[A-Z_]+', pin[3])):
        raise ValueError("unconfined initial pin")
    if leaf == "input":
        parents = list(re.finditer(rf'openat\(AT_FDCWD, "(/tmp/[^"/]+)", O_RDONLY[^\n]*\)\s+= {pin[1]}$',
                                    log[:pin.start()], re.M))
        if (not parents or pin[2] != leaf or
                re.search(rf'close\({pin[1]}\)', log[parents[-1].end():pin.start()])):
            raise ValueError("missing copy fixture directory")
        path = parents[-1][1] + "/" + leaf
    else:
        path = "/" + pin[2]
        if not re.fullmatch(r"/tmp/[^/]+/item", path):
            raise ValueError("wrong namespace fixture")
    reopen = re.search(r'openat2\((\d+), "",', log)
    if not reopen or reopen[1] != pin[4]:
        raise ValueError("wrong initial reopen fd")
    if leaf == "item":
        calls = list(re.finditer(r'openat2\((\d+), "",', log))
        if (len(calls) != 2 or calls[-1][1] != pin[4]
                or re.search(rf'close\({pin[4]}\)', log[pin.end():calls[-1].start()])):
            raise ValueError("cursor source changed between opens")
    window = log[pin.end():reopen.start()]
    filename = re.escape(path)
    removed = re.search(rf'(?:unlink\("{filename}"|unlinkat\(AT_FDCWD, "{filename}", 0)\)\s+= 0$',
                        window, re.M)
    if not removed or re.search(rf'close\({pin[4]}\)', window):
        raise ValueError("expected live unlinked pin")
    replacement = (r'symlink(?:at)?\("other", (?:AT_FDCWD, )?"' + re.escape(path) + r'"\)\s+= 0$'
                   if leaf == "input" else
                   rf'openat\(AT_FDCWD, "{re.escape(path)}", [^\n]*O_CREAT[^\n]*\)\s+= \d+$')
    if not re.search(replacement, window[removed.end():], re.M):
        raise ValueError("replacement did not precede reopen")


def validate(release, lines, probe="local"):
    if [line for line in lines if line.startswith("Guest kernel ")] != ["Guest kernel " + release]:
        raise ValueError("guest kernel mismatch")
    audit = runpy.run_path(str(TESTS / "copy_reopen_trace.py"))
    if probe == "window":
        name = "copy::reopen::tests::window_slot_never_reuses_the_previous_source_or_cursor"
        trace = section(lines, "window", [name])
        methods = audit["check"](trace, window=True)
        audit["check_identity"](trace)
        if methods[0] == "legacy":
            raise ValueError("NOT STRICT: three sources reused one procfs table with numeric resolve=0")
        print("PASS strict guest window", release, "sources=3 tables=0")
        return
    attrs = section(lines, "xattr", XATTR)
    xattr = runpy.run_path(str(TESTS / "xattr_trace.py"))
    xattr["check"](attrs)
    xattr["controls"](attrs)
    print("PASS guest verified symlink xattrs", release, flush=True)
    copy = section(lines, "copy", [COPY])
    detached(copy, "input")
    methods = audit["check"](copy)
    audit["check_identity"](copy)
    cursors = section(lines, "cursors", [RULES["CURSORS"]])
    detached(cursors, "item")
    log = "\n".join(cursors)
    route = RULES["reopen_route"](log)
    print("GUEST ROUTES", release, "copy", *methods, "cursors", route, flush=True)
    if methods != ["direct", "direct"] or route != "empty-path":
        raise ValueError("NOT STRICT: backend-local numeric descriptor fallback")
    RULES["check"](log, RULES["CASES"]["local"][RULES["CURSORS"]])
    print("PASS strict guest detached copy and cursors", release)


if __name__ == "__main__":
    validate(sys.argv[1], Path(sys.argv[2]).read_text().splitlines(), *sys.argv[3:])
