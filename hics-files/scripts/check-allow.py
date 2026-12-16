"""Audit local Rust lint exceptions, including conditional exceptions."""
from fixture_checks import fixture_check
import re
from pathlib import Path

ATTR = re.compile(r"(?m)^[ \t]*#!?\s*\[\s*(?:allow\s*\(|cfg_attr\s*\([^\]]*?\ballow\s*\()[^\]]*\]")
ISSUE = re.compile(r"#\d+|https?://\S+/issues/\d+")


def problems(source):
    for match in ATTR.finditer(source):
        prefix = source[:match.start()].rstrip("\n").rsplit("\n", 1)[-1].strip()
        suffix = source[match.end():].split("\n", 1)[0].strip()
        comment = suffix if suffix.startswith("//") else prefix
        if not comment.startswith("//") or not comment.strip("/ \t"):
            yield match.start(), "missing rationale"
        elif "waiver" in comment.lower() and not ISSUE.search(comment):
            yield match.start(), "waiver needs issue"


def main():
    for attr in ["#[allow(dead_code)]", "#![allow(\n dead_code\n)]",
                 '#[cfg_attr(feature="a", allow(dead_code))]']:
        fixture_check(list(problems(attr)))
        fixture_check(list(problems("// waiver\n" + attr)))
        fixture_check(not list(problems("// waiver #12\n" + attr)))
        fixture_check(not list(problems(attr + " // platform ABI")))
    errors = []
    for path in sorted(Path("crates").rglob("*.rs")):
        text = path.read_text()
        for offset, reason in problems(text):
            line = text.count("\n", 0, offset) + 1
            errors.append(f"{path}:{line} {reason}")
    if errors:
        raise SystemExit("\n".join(errors))
    print("PASS local lint rationales and waiver references")


if __name__ == "__main__":
    main()
