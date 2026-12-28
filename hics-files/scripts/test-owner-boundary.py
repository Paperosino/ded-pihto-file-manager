#!/usr/bin/env python3
"""REQ-META-049 / SEC-061. Check direct ownership primitives, including Rust aliases.

Source-level tripwire only. This does not inspect generated code, dynamic symbol
construction or raw syscall numbers, and does not replace the security inventory.
"""
from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parents[1]
SUFFIXES = {".rs", ".c", ".h", ".cc", ".hh", ".cpp", ".hpp", ".cxx", ".hxx", ".inc", ".inl"}
EXPECTED = {
    "native/ownership/walk.cpp": ["fchownat"],
    "native/ownership/copy_owner.cpp": ["fchown"],
}
# Match references as well as calls. Renaming an import or taking a function
# pointer must not hide a new primitive from review.
TOKENS = re.compile(
    r'//[^\n]*|/\*[\s\S]*?\*/|"(?P<string>(?:[^"\\\n]|\\.)*)"'
    r'|\b(?P<symbol>(?:SYS_|__NR_)?(?:fchownat|[fl]?chown(?:32)?))\b'
)


def references(path: str, source: str) -> list[tuple[int, str]]:
    result = []
    for token in TOKENS.finditer(source):
        name = token["symbol"]
        # Integration tests use unshare + chown for a disposable ACL fixture.
        if token["string"] and "tests" not in Path(path).parts:
            if re.fullmatch(r'(?:.*/)?(?:fchownat|[fl]?chown)', token["string"]):
                name = token.group()
        if name:
            result.append((source.count("\n", 0, token.start()) + 1, name))
    return result


def violation(path: str, source: str) -> str | None:
    refs = references(path, source)
    expected = EXPECTED.get(path, [])
    if [name for _, name in refs] != expected:
        return f"{path}: expected {expected}, found {refs} (line, reference)"
    return None


def self_test() -> None:
    rust = "crates/example/src/copy.rs"
    walk, copy = EXPECTED
    for path, source in (
        (rust, "libc::fchown\n(fd, u, g);"),
        (rust, "use std::os::unix::fs::chown as change;"),
        (rust, "libc::syscall(libc::SYS_fchownat, fd);"),
        (rust, 'Command::new("/usr/bin/chown");'),
        ("crates/example/cpp/a.inc", "auto fn = &::lchown;"),
        ("native/other.cpp", "fchownat /* comment */ (fd, p, u, g, 0);"),
        (walk, "fchown(fd, u, g);"),
        (copy, "fchown(fd, u, g); fchown(fd2, u, g);"),
        (copy, "// fchown(fd, u, g);"),
    ):
        if not violation(path, source):
            raise SystemExit(f"missed regression in {path}: {source}")
    for path, source in (
        (rust, '// chown\nlet action = "org.hics.files.chown";'),
        (walk, 'fchownat(fd, "", u, g, AT_EMPTY_PATH);'),
        (copy, "fchown(fd, u, g);"),
    ):
        if error := violation(path, source):
            raise SystemExit(error)


def main() -> int:
    self_test()
    paths = {
        file.relative_to(ROOT).as_posix()
        for directory in ("crates", "native")
        for file in (ROOT / directory).rglob("*")
        if file.suffix.lower() in SUFFIXES and file.is_file()
    }
    errors = [f"missing {path}" for path in EXPECTED.keys() - paths]
    if not any(path.startswith("crates/") for path in paths):
        errors.append("missing crate sources")
    for path in sorted(paths):
        if error := violation(path, (ROOT / path).read_text(encoding="utf-8")):
            errors.append(error)
    for error in errors:
        print(error, file=sys.stderr)
    if not errors:
        print(f"PASS: owner boundary ({len(paths)} sources, two helper references)")
    return int(bool(errors))


if __name__ == "__main__":
    sys.exit(main())
