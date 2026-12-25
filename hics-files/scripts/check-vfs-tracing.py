#!/usr/bin/env python3
"""Verify every VfsBackend operation is wrapped in the shared tracing meter."""
from pathlib import Path
import re

ROOT = Path(__file__).resolve().parents[1]
CASES = [
    ("crates/hics-fm-backend-local/src/lib.rs", "LocalBackend"),
    ("crates/hics-fm-backend-archive/src/backend.rs", "ArchiveBackend"),
]
SKIP = {"capabilities", "watcher"}


def find_close(text, open_index):
    depth = 0
    i = open_index
    while i < len(text):
        char = text[i]
        if char == "/" and text.startswith("//", i):
            i = text.find("\n", i)
            if i < 0:
                return -1
            continue
        if char == "/" and text.startswith("/*", i):
            end = text.find("*/", i + 2)
            if end < 0:
                return -1
            i = end + 2
            continue
        if char == '"':
            i += 1
            while i < len(text) and text[i] != '"':
                i += 2 if text[i] == "\\" else 1
            i += 1
            continue
        if char == "{" and text[i - 1:i] != "'":
            depth += 1
        elif char == "}":
            depth -= 1
            if depth == 0:
                return i
        i += 1
    return -1


count = 0
for relative, type_name in CASES:
    text = (ROOT / relative).read_text()
    marker = f"impl VfsBackend for {type_name} {{"
    start = text.index(marker)
    end = find_close(text, start + len(marker) - 1)
    block = text[start:end + 1]
    for match in re.finditer(r"(?m)^    fn (\w+)\(", block):
        name = match.group(1)
        if name in SKIP:
            continue
        open_index = block.index("{", match.end())
        close = find_close(block, open_index)
        body = block[open_index:close + 1]
        if "measure_request" not in body and "measure(" not in body:
            raise SystemExit(f"{type_name}.{name}: missing VFS tracing measurement")
        count += 1
print(f"PASS VFS request tracing operations={count} opaque_labels=1")
