"""SEC-022 regression check for direct filesystem canonicalization in production."""
from pathlib import Path
import re

ROOT = Path(__file__).resolve().parents[1]
CALL = re.compile(r"\b(realpath|canonicalize_file_name|canonicalFilePath|canonicalPath|canonicalize|weakly_canonical)\s*\(|\bfilesystem\s*::\s*canonical\s*\(")
# Uri::canonicalize parses a byte string without filesystem access.
URI = re.compile(r"\b(?:fn\s+|Uri::)canonicalize\s*\(")


def violations(path, source):
    if path == "crates/hics-fm-core/src/uri.rs":
        source = URI.sub("uri_parse(", source)
    if path == "crates/hics-fm-test-fs/src/lib.rs":
        # Only the configured second-disk fixture, never a production path.
        source = source.replace("let path = std::fs::canonicalize(configured)?;", "", 1)
    for match in CALL.finditer(source):
        yield f"{path}:{source.count(chr(10), 0, match.start()) + 1}"


def main():
    for example in ("p.canonicalize()", "fs::canonicalize\n(path)", "realpath(p, 0)",
                    "info.canonicalFilePath()", "std::filesystem::canonical(p)"):
        if not list(violations("sample", example)):
            raise SystemExit(f"missed control: {example}")
    errors = []
    for folder in ("crates", "qml"):
        for path in (ROOT / folder).rglob("*"):
            rel = path.relative_to(ROOT)
            if path.suffix not in {".rs", ".cpp", ".h", ".hpp", ".cc", ".c", ".inc", ".qml", ".js"}:
                continue
            if {"tests", "examples", "hics-fm-testkit"}.intersection(rel.parts):
                continue
            if str(rel) == "crates/hics-fm-qt/cpp/smoke_gallery.inc":
                continue
            errors.extend(violations(str(rel), path.read_text()))
    if errors:
        raise SystemExit("Review filesystem canonicalization at " + ", ".join(errors))
    print("PASS descriptor root policy")


if __name__ == "__main__":
    main()
