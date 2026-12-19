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
for ext in ("*.rs", "*.cpp", "*.h", "*.qml", "*.py", "*.js"):
    for path in sorted(root.rglob(ext)):
        if any(part in {".git", "target", "build", "vendor", "node_modules"} for part in path.parts):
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
        for lineno, line in enumerate(text.splitlines(), 1):
            if any(pattern.search(line) for pattern in patterns):
                found.append(f"{path.relative_to(root)}:{lineno}: {line.strip()}")
for item in found:
    print(item)
if found:
    print(f"check-commented-code: FAIL ({len(found)} commented-out code lines)")
    sys.exit(1)
print("check-commented-code: PASS")
PY
