#!/usr/bin/env bash
# Reject commented-out source statements; comments that explain prose are fine.
set -euo pipefail
ROOT="${1:-$(cd "$(dirname "$0")/.." && pwd)}"
export ROOT
python3 -B - <<'PY'
import os, re, sys
from pathlib import Path
root = Path(os.environ["ROOT"])
patterns = [
    re.compile(r"^\s*//\s*(?:fn\s+\w+\s*\(|let\s+\w+\s*[:=]|impl\s|struct\s+\w+\s*\{|enum\s+\w+\s*\{|pub\s+(?:fn|struct|enum|mod|use)\b|match\s+[^;]*\{|if\s*\(|for\s*\(|while\s*\(|return\s+[^;]+;|assert(?:_eq|_ne)?!\s*\(|println!\s*\(|eprintln!\s*\(|static\s+\w+|const\s+\w+\s*[:=]|type\s+\w+\s*=|trait\s+\w+|unsafe\s*\{|self\.[A-Za-z_]+\s*[=(]|std::[A-Za-z_:]+\s*[:(]|QString\s+\w+|panic!\s*\(|todo!\s*\(|unimplemented!\s*\(|property\s+\w+\s+\w+\s*:|function\s+\w+\s*\(|import\s+[A-Za-z.]+\s+1\.0|on[A-Z]\w*\s*:|const\s+\w+\s*=|var\s+\w+\s*=)"),
    re.compile(r"^\s*#\s*(?:def\s+\w+\(|class\s+\w+[:(]|import\s+[\w.]+|from\s+\w+\s+import|return\s+\w+|if\s+.*:|for\s+.*:|while\s+.*:|with\s+.*:|try\s*:|except\s|print\s*\(|assert\s+.*[=:(])"),
]
found = []
for ext in ("*.rs", "*.cpp", "*.h", "*.c", "*.cc", "*.qml", "*.py", "*.js", "*.sh"):
    for path in sorted(root.rglob(ext)):
        if any(part in {".git", "target", "build", "node_modules"} for part in path.parts):
            continue
        try:
            text = path.read_text(encoding="utf-8")
        except (OSError, UnicodeDecodeError):
            continue
        if path.suffix == ".py":
            import io, tokenize
            try:
                for tok in tokenize.generate_tokens(io.StringIO(text).readline):
                    if tok.type != tokenize.COMMENT:
                        continue
                    if any(pattern.search(tok.string) for pattern in patterns):
                        found.append(f"{path.relative_to(root)}:{tok.start[0]}: {tok.string.strip()}")
            except tokenize.TokenError:
                continue
            continue
        if path.suffix == ".sh":
            for lineno, line in enumerate(text.splitlines(), 1):
                stripped = line.strip()
                if stripped.startswith("#") and not stripped.startswith("#!"):
                    candidate = "// " + stripped[1:].strip()
                    if any(pattern.search(candidate) for pattern in patterns):
                        found.append(f"{path.relative_to(root)}:{lineno}: {stripped}")
            continue
        # Extract // and /* */ comments outside string literals; also catch
        # trailing comments after live code.
        in_block = False
        block_line = 0
        block_parts: list[str] = []
        in_string = None
        escape = False
        for lineno, line in enumerate(text.splitlines(), 1):
            i = 0
            comment_start = None
            while i < len(line):
                ch = line[i]
                if in_block:
                    end = line.find("*/", i)
                    if end < 0:
                        block_parts.append(line[i:])
                        i = len(line)
                        break
                    block_parts.append(line[i:end])
                    comment = "// " + " ".join(block_parts)
                    if any(pattern.search(comment) for pattern in patterns):
                        found.append(f"{path.relative_to(root)}:{block_line}: {comment.strip()}")
                    in_block = False
                    block_parts = []
                    i = end + 2
                    continue
                if in_string:
                    if escape:
                        escape = False
                    elif ch == "\\":
                        escape = True
                    elif ch == in_string:
                        in_string = None
                    i += 1
                    continue
                if ch in ("\"", "'"):
                    in_string = ch
                    i += 1
                    continue
                if line.startswith("//", i):
                    comment = "// " + line[i + 2:]
                    if any(pattern.search(comment) for pattern in patterns):
                        found.append(f"{path.relative_to(root)}:{lineno}: {line.strip()}")
                    break
                if line.startswith("/*", i):
                    end = line.find("*/", i + 2)
                    if end < 0:
                        in_block = True
                        block_line = lineno
                        block_parts = [line[i + 2:]]
                        break
                    comment = "// " + line[i + 2:end]
                    if any(pattern.search(comment) for pattern in patterns):
                        found.append(f"{path.relative_to(root)}:{lineno}: {line.strip()}")
                    i = end + 2
                    continue
                i += 1
            if in_block and block_line == 0:
                block_line = lineno
for item in found:
    print(item)
if found:
    print(f"check-commented-code: FAIL ({len(found)} commented-out code lines)")
    sys.exit(1)
print("check-commented-code: PASS")
PY
