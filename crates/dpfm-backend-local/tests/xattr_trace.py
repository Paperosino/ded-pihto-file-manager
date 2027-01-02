"""Audit single-test-thread strace -f -yy, including close and all pathname xattr calls."""
from pathlib import Path
import re
import sys

FLAGS = ("O_PATH", "RESOLVE_BENEATH", "RESOLVE_NO_XDEV", "RESOLVE_NO_MAGICLINKS")
RESULT = {"get": r"-1 ENODATA ", "set": r"-1 (EPERM|EOPNOTSUPP) ", "list": r"\d+$"}


def check(lines):
    opened = set()
    verified = {}
    seen = set()
    for line in lines:
        if re.search(r'\bl?(?:get|set|list)xattr\(', line):
            raise ValueError("pathname xattr")
        closed = re.search(r'close\((\d+)<', line)
        if closed:
            fd = closed[1]
            opened = {key for key in opened if key.split("<")[0] != fd}
            verified = {k: v for k, v in verified.items() if k in opened and fd not in v}
        table = re.search(r'openat2\(\d+</proc>, "self/fd", .*\)\s+= (\d+</proc/\d+/fd>)', line)
        if table and all(flag in line for flag in (*FLAGS, "O_DIRECTORY")):
            opened.add(table[1])
            verified.pop(table[1], None)
        leaf = re.search(r'openat2\((\d+</proc/\d+/fd>), "(\d+)", (.*)\)\s+= (\d+)<', line)
        if leaf and leaf[1] in opened and all(token in leaf[3] for token in
                (*FLAGS, "O_NOFOLLOW", "RESOLVE_NO_SYMLINKS")):
            verified[leaf[1]] = (leaf[2], leaf[4])
        if not re.search(r'\b(?:get|set|list)xattrat\(', line):
            continue
        call = re.search(r'\b(get|set|list)xattrat\((\d+</proc/\d+/fd>), "(\d+)", 0, ', line)
        if not call or verified.pop(call[2], (None,))[0] != call[3]:
            raise ValueError(f"unverified descriptor lookup: {line}")
        if not re.search(r'\)\s+= ' + RESULT[call[1]], line):
            raise ValueError(f"unexpected result: {line}")
        opened.remove(call[2])
        seen.add(call[1])
    if seen != set(RESULT):
        raise ValueError("missing symlink operation")


def controls(lines):
    for pattern, replacement in (
        (r'"self/fd"', '"wrong/fd"'),
        (r'RESOLVE_BENEATH', "0"),
        (r'RESOLVE_NO_MAGICLINKS', "0"),
        (r'RESOLVE_NO_SYMLINKS', "0"),
        (r'RESOLVE_NO_XDEV', "0"),
        (r'listxattrat\(', 'llistxattr('),
        (r'ENODATA', 'ENOSYS'),
        (r'(xattrat\([^,]+, ")\d+', r'\g<1>99999999'),
        (r'(listxattrat\((\d+)<)', r'close(\2<early>) = 0\n\1'),
    ):
        changed = [re.sub(pattern, replacement, line) for line in lines]
        try:
            check(changed)
        except ValueError:
            continue
        raise AssertionError(f"accepted invalid trace: {pattern}")


if __name__ == "__main__":
    calls = Path(sys.argv[1]).read_text().splitlines()
    check(calls)
    controls(calls)
    print("PASS symlink xattrs via verified descriptor table")
