"""Audit the two independent reads in detached_pin_keeps_read_only_cursor_and_rejects_replacement_link."""
from pathlib import Path
import re
import sys

OPEN = re.compile(
    r'openat2\((\d+), "([^"]*)", \{flags=([^,}]+), (?:mode=[^,]+, )?resolve=([^}]+)\}, '
    r'\d+\)\s+= (-?\d+)(?: ([A-Z0-9_]+))?'
)
STAT = re.compile(r'statx\((\d+), "", [^,]*AT_EMPTY_PATH[^,]*, ([^,]+), .*\)\s+= 0')
IDENTITY = {"STATX_TYPE", "STATX_INO", "STATX_MNT_ID"}
STRICT = {"RESOLVE_NO_XDEV", "RESOLVE_BENEATH", "RESOLVE_NO_MAGICLINKS", "RESOLVE_NO_SYMLINKS"}
ACCESS = {"O_RDONLY", "O_NOCTTY", "O_CLOEXEC", "O_NONBLOCK"}
EMPTY = {"O_EMPTYPATH", "0x4000000"}


def require(ok, message):
    if not ok:
        raise ValueError(message)


def check_identity(lines):
    before = after = None
    reopened = set()
    for line in lines:
        stat = STAT.search(line)
        if stat:
            fd, mask = stat.groups()
            fields = set(mask.split("|"))
            require(fields != {"STATX_MNT_ID"}, "duplicate mount-only statx")
            if fd in reopened and "AT_STATX_DONT_SYNC" in line:
                require(fields == IDENTITY, "redundant cached statx on reopened source")
            if fields == IDENTITY:
                if after is None:
                    require(before is None, "duplicate source identity")
                    before = fd
                else:
                    require(fd == after, "wrong reopened identity")
                    reopened.add(fd)
                    after = None
        opened = OPEN.search(line)
        if opened:
            base, name, flags, _, result, _ = opened.groups()
            if result != "-1" and (not name or (name.isdecimal() and "O_PATH" not in flags)):
                require(before == (name or base), "missing source identity before reopen")
                before, after = None, result
    require(before is None and after is None, "missing or extra identity checks")


def check(lines, *, window=False):
    table = None
    pending = None
    checked = False
    retries = 0
    retry_key = None
    methods = []
    owner = link = None
    for line in lines:
        if window:
            if "openat2(" in line:
                tid = re.match(r"\s*(\d+)\s+openat2\(", line)
                require(tid and owner in (None, tid[1]), "unexpected window thread")
                owner = tid[1]
            if link is not None:
                require(not re.search(rf"close\({link}\)|dup[23]\(\d+, {link}[,)]", line),
                        "numeric guard closed or replaced")
            if table is not None and len(methods) < 3:
                require(not re.search(rf"close\({table}\)|close_range\(|dup[23]\(\d+, {table}[,)]", line),
                        "window table closed or replaced")
        require(not re.search(r'open(?:at2?)?\([^\n]*"/proc/(?:thread-)?self/fd', line),
                "absolute descriptor lookup")
        if "openat2(" not in line:
            continue
        match = OPEN.search(line)
        if not match:
            require('openat2(AT_FDCWD, "/", ' in line, "unparsed openat2")
            continue
        base, name, flags, resolve, result, error = match.groups()
        flags = set(re.sub(r" /\* [^*]*\*/", "", flags).split("|"))
        resolve = set(resolve.split("|"))
        key = (base, name, flags, resolve)
        if retry_key is not None:
            require(key == retry_key, "changed lookup during retry")
        if error == "EAGAIN":
            retries += 1
            require(retries <= 3, "more than three retries")
            retry_key = key
            continue
        retried = retries > 0
        retry_key, retries = None, 0
        if name == "" or (name.isdecimal() and "O_PATH" not in flags):
            require(not flags & {"O_PATH", "O_RDWR", "O_WRONLY", "O_CREAT", "O_TRUNC"},
                    "source opened with unsafe access")
        if name == "":
            require(pending is None and ACCESS <= flags and flags & EMPTY and STRICT <= resolve,
                    "invalid direct reopen")
            if result == "-1":
                require(not retried and error == "EINVAL", "fallback after non-capability error")
                pending, checked = base, False
                if not window:
                    table = None
            else:
                methods.append("direct")
        elif name == "thread-self/fd":
            require(pending and table is None and STRICT - {"RESOLVE_NO_SYMLINKS"} <= resolve
                    and {"O_PATH", "O_DIRECTORY", "O_CLOEXEC"} <= flags and result != "-1",
                    "unexpected descriptor table")
            table = result
        elif name.isdecimal():
            require(name == pending and base == table and result != "-1",
                    "numeric lookup outside the pinned table or wrong source")
            if "O_PATH" in flags:
                require(not checked and {"O_NOFOLLOW", "O_CLOEXEC"} <= flags and STRICT <= resolve,
                        "unchecked numeric link")
                checked = True
                link = result
            else:
                require(checked and ACCESS <= flags and resolve == {"0"}, "unguarded legacy read")
                link = None
                methods.append("legacy")
                pending = None
        else:
            require("0" not in resolve, "unrestricted lookup")
    require(not pending and retry_key is None and len(methods) == (3 if window else 2), "incomplete source reads")
    if window:
        require(len(set(methods)) == 1, "window changed capability route")
    return methods


def controls():
    strict = "|".join(sorted(STRICT))
    access = "|".join(sorted(ACCESS))
    attempt = f'openat2(9, "", {{flags={access}|O_EMPTYPATH, resolve={strict}}}, 24) = '
    direct = attempt + "12"
    legacy = [
        attempt + "-1 EINVAL (Invalid argument)",
        f'openat2(3, "thread-self/fd", {{flags=O_PATH|O_CLOEXEC|O_DIRECTORY, resolve={strict}}}, 24) = 4',
        f'openat2(4, "9", {{flags=O_PATH|O_CLOEXEC|O_NOFOLLOW, resolve={strict}}}, 24) = 5',
        f'openat2(4, "9", {{flags={access}, resolve=0}}, 24) = 6',
    ]
    retry = attempt + "-1 EAGAIN (Resource temporarily unavailable)"
    require(check([retry] * 3 + [direct, direct.replace("O_EMPTYPATH", "0x4000000 /* O_??? */")])
            == ["direct", "direct"], "direct control")
    require(check(legacy * 2) == ["legacy", "legacy"], "legacy control")
    shared = legacy + [legacy[0], *legacy[2:]] * 2
    require(check(["7 " + line for line in shared], window=True) == ["legacy"] * 3, "shared table")
    require(check(["7 " + direct] * 3, window=True) == ["direct"] * 3, "direct window")
    for case in (legacy * 3, shared[:4] + ["close(4) = 0"] + shared[4:],
                 shared[:3] + ["close(5) = 0"] + shared[3:],
                 shared[:5] + shared[6:], [retry] + shared, shared[:-1], [direct] * 2):
        try:
            check(["7 " + line for line in case], window=True)
        except ValueError:
            continue
        raise AssertionError("accepted invalid window")
    mount = 'statx(9, "", AT_EMPTY_PATH|AT_STATX_DONT_SYNC, STATX_MNT_ID, {}) = 0'
    identity = mount.replace("STATX_MNT_ID", "STATX_TYPE|STATX_INO|STATX_MNT_ID")
    after = identity.replace("statx(9", "statx(12")
    check_identity([identity, direct, after, identity, *legacy, after.replace("(12", "(6")])
    cached = after.replace("STATX_TYPE|STATX_INO|STATX_MNT_ID", "STATX_ALL|STATX_MNT_ID_UNIQUE")
    for case in ([identity, direct, after, cached], [identity, direct, after, mount], [identity, direct], [identity, direct, identity],
                 [direct, after]):
        try:
            check_identity(case)
        except ValueError:
            continue
        raise AssertionError("accepted invalid identity checks")
    bad = [[direct.replace("O_RDONLY", "O_RDONLY|O_RDWR"), direct],
           [retry] * 4 + [direct] * 2, [direct], [direct] * 3,
           [legacy[0].replace("EINVAL", "EPERM"), *legacy[1:], direct],
           [legacy[0], *legacy, direct],
           [*legacy[:2], legacy[-1], direct],
           [*legacy[:3], *legacy[2:], direct],
           [*legacy[:2], legacy[1].replace("= 4", "= 8"),
            legacy[2].replace("openat2(4", "openat2(8"), legacy[3], direct],
           [*legacy[:-1], legacy[-1].replace('"9"', '"8"'), direct],
           [*legacy[:-1], legacy[-1].replace("openat2(4", "openat2(8"), direct]]
    for flag in STRICT | ACCESS | {"O_NOFOLLOW"}:
        bad.append([line.replace(flag, "REMOVED") for line in legacy] + [direct])
    for case in bad:
        try:
            check(case)
        except ValueError:
            continue
        raise AssertionError("accepted invalid reopen sequence")


if __name__ == "__main__":
    controls()
    if sys.argv[1:] == ["--self-test"]:
        print("PASS synthetic copy reopen controls")
    else:
        trace, = sys.argv[1:]
        lines = Path(trace).read_text(errors="replace").splitlines()
        methods = check(lines)
        check_identity(lines)
        print("PASS copy reopen", *methods)
