"""Audit the two independent reads in detached_pin_keeps_read_only_cursor_and_rejects_replacement_link."""
from pathlib import Path
import re
import sys

OPEN = re.compile(
    r'openat2\((\d+), "([^"]*)", \{flags=([^,}]+), (?:mode=[^,]+, )?resolve=([^}]+)\}, '
    r'\d+\)\s+= (-?\d+)(?: ([A-Z0-9_]+))?'
)
STRICT = {"RESOLVE_NO_XDEV", "RESOLVE_BENEATH", "RESOLVE_NO_MAGICLINKS", "RESOLVE_NO_SYMLINKS"}
ACCESS = {"O_RDONLY", "O_NOCTTY", "O_CLOEXEC", "O_NONBLOCK"}
EMPTY = {"O_EMPTYPATH", "0x4000000"}


def require(ok, message):
    if not ok:
        raise ValueError(message)


def check(lines):
    tables = set()
    pending = None
    checked = False
    retries = 0
    retry_key = None
    methods = []
    for line in lines:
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
        retry_key, retries = None, 0
        if name == "" or (name.isdecimal() and "O_PATH" not in flags):
            require(not flags & {"O_PATH", "O_RDWR", "O_WRONLY", "O_CREAT", "O_TRUNC"},
                    "source opened with unsafe access")
        if name == "":
            require(pending is None and ACCESS <= flags and flags & EMPTY and STRICT <= resolve,
                    "invalid direct reopen")
            if result == "-1":
                require(error == "EINVAL", "fallback after non-capability error")
                pending, checked = base, False
            else:
                methods.append("direct")
        elif name == "thread-self/fd":
            require(pending and STRICT - {"RESOLVE_NO_SYMLINKS"} <= resolve
                    and {"O_PATH", "O_DIRECTORY", "O_CLOEXEC"} <= flags and result != "-1",
                    "unexpected descriptor table")
            tables.add(result)
        elif name.isdecimal():
            require(name == pending and base in tables and result != "-1",
                    "numeric lookup outside the pinned table or wrong source")
            if "O_PATH" in flags:
                require({"O_NOFOLLOW", "O_CLOEXEC"} <= flags and STRICT <= resolve,
                        "unchecked numeric link")
                checked = True
            else:
                require(checked and ACCESS <= flags and resolve == {"0"}, "unguarded legacy read")
                methods.append("legacy")
                pending = None
        else:
            require("0" not in resolve, "unrestricted lookup")
    require(not pending and retry_key is None and len(methods) == 2, "incomplete source reads")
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
    bad = [[direct.replace("O_RDONLY", "O_RDONLY|O_RDWR"), direct],
           [retry] * 4 + [direct] * 2, [direct], [direct] * 3,
           [legacy[0].replace("EINVAL", "EPERM"), *legacy[1:], direct],
           [*legacy[:2], legacy[-1], direct],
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
        methods = check(Path(trace).read_text(errors="replace").splitlines())
        print("PASS copy reopen", *methods)
