"""Static TEST-027 inventory. Does not compile examples or certify the public API."""
from pathlib import Path
import re
import sys

SRC = Path(__file__).resolve().parents[1] / "crates/hics-fm-core/src"
DECL = re.compile(r"^(?P<indent>    |)pub (?:(?:const |async |unsafe )*fn|struct|enum|type|const|trait) (\w+)")
IMPL = re.compile(r"^impl(?:<[^>]+>)? (\w+)(?:<[^>]+>)? \{")
FENCE = re.compile(r"^\x60{3}(?:rust|compile_fail(?:,E[0-9]+)?|should_panic)?[ \t]*\n(.+?)^\x60{3}[ \t]*$", re.M | re.S)


def reexports(source):
    aliases = {}
    for module, items in re.findall(r"pub use (\w+)::\{([^}]*)\}", source):
        for item in items.split(","):
            old, sep, new = item.strip().partition(" as ")
            if sep:
                aliases[(module, old)] = new
    return aliases


def inventory(source, module="", aliases=None):
    owner = None
    docs = []
    for line in source.splitlines():
        if match := IMPL.match(line):
            owner = match[1]
        elif line == "}":
            owner = None
        stripped = line.strip()
        if stripped.startswith("///"):
            docs.append(stripped[3:].lstrip())
            continue
        if stripped.startswith(("#[", "//")) or not stripped:
            continue
        if match := DECL.match(line):
            name = match[2]
            if match["indent"]:
                if not owner:
                    raise ValueError(f"unresolved public declaration {line}")
                name = owner + "::" + name
            examples = FENCE.findall("\n".join(docs))
            public = (aliases or {}).get((module, match[2]), match[2])
            # Bound and Comparison are reachable through Query fields, but
            # their declaring module is private and neither is re-exported.
            reference = {
                ("query", "Bound"): r"\.(?:size|mtime)\[0\]\.value\b",
                ("query", "Comparison"): r"\.comparison\b",
            }.get((module, name), r"\b" + re.escape(public) + r"\b")
            yield name, any(re.search(reference, re.sub(r"(?m)^\s*//.*$", "", ex))
                            for ex in examples)
        docs.clear()


def report(src=SRC):
    aliases = reexports((src / "lib.rs").read_text())
    total = gaps = 0
    for path in sorted(src.glob("*.rs")):
        items = list(inventory(path.read_text(), path.stem, aliases))
        missing = [name for name, present in items if not present]
        total += len(items)
        gaps += len(missing)
        print(f"{path.stem}: {len(items)-len(missing)}/{len(items)}", *missing)
    print(f"Static declarations with example references: {total-gaps}/{total}")
    return int(not total or bool(gaps))


if __name__ == "__main__":
    sys.exit(report(Path(sys.argv[1]) if len(sys.argv) > 1 else SRC))
