"""Count effective read checks on pinned sources in testkit verify many-small."""
from collections import Counter
import json
from pathlib import Path
import re
import runpy
import sys

stat = runpy.run_path(str(Path(__file__).with_name("copy_small_stat.py")))
window = stat["window"]
reopen = stat["reopen"]
require = stat["require"]
ACCESS = re.compile(r'faccessat2\((\d+), "", R_OK, ([A-Z_|]+)\)\s+= 0$')
PROBE = reopen["STRICT"] - {"RESOLVE_NO_SYMLINKS"}


def admissions(lines):
    names = Counter()
    pending = None
    for line in lines:
        opened = reopen["OPEN"].match(line)
        if opened:
            _, name, flags, resolve, fd, error = opened.groups()
            if (name.isdecimal() and "O_PATH" in flags and set(resolve.split("|")) == PROBE
                    and error != "EAGAIN"):
                require(fd != "-1" and pending is None and "O_NOFOLLOW" in flags,
                        "overlapping or invalid source pin")
                pending = (name, fd)
                typed = False
        if pending:
            info = reopen["STAT"].match(line)
            if info:
                require(info.groups() == (pending[1], "STATX_TYPE") and not typed
                        and "stx_mode=S_IFREG" in line, "wrong or redundant type probe")
                typed = True
        if line.startswith("faccessat2("):
            check = ACCESS.fullmatch(line)
            require(pending and typed and check and check[1] == pending[1]
                    and set(check[2].split("|")) == {"AT_EACCESS", "AT_EMPTY_PATH"},
                    "missing pinned effective read check or repeated name lookup")
            names[pending[0]] += 1
            pending = None
    require(pending is None, "unfinished access check")
    return names


def controls():
    flags = "O_RDONLY|O_PATH|O_NOFOLLOW|O_CLOEXEC"
    resolve = "|".join(sorted(PROBE))
    pin = f'openat2(3, "17", {{flags={flags}, resolve={resolve}}}, 24) = 8'
    info = 'statx(8, "", AT_EMPTY_PATH, STATX_TYPE, {stx_mode=S_IFREG|0600}) = 0'
    check = 'faccessat2(8, "", R_OK, AT_EACCESS|AT_EMPTY_PATH) = 0'
    require(admissions([pin, info, check]) == {"17": 1}, "missing admitted leaf")
    for bad in ([pin, check], [pin, info], [pin, info, check, check],
                [pin, info, check.replace('8, ""', '3, "17"')],
                [pin, info, check.replace("8,", "9,")],
                [pin, info, check.replace("AT_EACCESS|", "")],
                [pin, info.replace("S_IFREG", "S_IFLNK"), check],
                [pin, info.replace("STATX_TYPE", "STATX_ALL"), check]):
        try:
            admissions(bad)
        except ValueError:
            continue
        raise AssertionError("accepted wrong type, fd or permission check")


if __name__ == "__main__":
    controls()
    if sys.argv[1:] == ["--self-test"]:
        print("PASS synthetic pinned admission controls")
    else:
        directory, = map(Path, sys.argv[1:])
        report = json.loads((directory / "verify.json").read_text())
        window["batch_result"](report)
        traces = {int(p.suffix[1:]): p.read_text(errors="replace").splitlines()
                  for p in directory.glob("calls.[0-9]*")}
        window["counts"](traces, report["files"])
        names = Counter()
        for lines in window["workers"](traces):
            names.update(admissions(lines))
        require(names == Counter(map(str, range(5000))), "missing or repeated admission")
        print("PASS VFS 5000 pinned read checks, no name rewalk")
