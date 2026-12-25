#!/usr/bin/env python3
"""Audit the naming tables of docs/spec/29-engineering-guidelines.md §4.5."""
from pathlib import Path
import re

ROOT = Path(__file__).resolve().parents[1]
problems = []
snake = re.compile(r"^[a-z][a-z0-9_]*$")
upper = re.compile(r"^[A-Z][A-Za-z0-9]*$")
const = re.compile(r"^[A-Z][A-Z0-9_]*$")
for path in sorted((ROOT / "crates").rglob("*.rs")):
    if "examples" in path.parts or "benches" in path.parts:
        continue
    if path.name in {"mod.rs"}:
        problems.append(f"{path}: mod.rs is forbidden")
    if not snake.fullmatch(path.stem):
        problems.append(f"{path}: module/file name must be snake_case")
    text = path.read_text(errors="ignore")
    # Strip strings and line comments so examples do not create false positives.
    code = re.sub(r'"(?:\\.|[^"\\])*"', '""', text, flags=re.S)
    code = re.sub(r"(?m)//.*$", "", code)
    for m in re.finditer(r"(?m)^\s*(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?fn\s+([A-Za-z_][A-Za-z0-9_]*)", code):
        name = m.group(1)
        if not snake.fullmatch(name):
            problems.append(f"{path}: function {name} is not snake_case")
    for m in re.finditer(r"(?m)^\s*(?:pub(?:\([^)]*\))?\s+)?(?:struct|enum|trait|type)\s+([A-Za-z_][A-Za-z0-9_]*)", code):
        name = m.group(1)
        if not upper.fullmatch(name):
            problems.append(f"{path}: type {name} is not UpperCamelCase")
    for m in re.finditer(r"(?m)^\s*(?:pub(?:\([^)]*\))?\s+)?(?:const|static)\s+(?!fn\b)([A-Za-z_][A-Za-z0-9_]*)", code):
        name = m.group(1)
        if name != "_" and not const.fullmatch(name):
            problems.append(f"{path}: constant {name} is not SCREAMING_SNAKE_CASE")
    for m in re.finditer(r"(?m)#\[(?:\w+::)*test(?:\([^\]]*\))?\]\s*(?:async\s+)?fn\s+([A-Za-z_][A-Za-z0-9_]*)", code):
        name = m.group(1)
        if name.startswith("test_") or re.fullmatch(r"test\d+", name):
            problems.append(f"{path}: test name {name} is numbered/test_-prefixed")
    for m in re.finditer(r"(?m)^\s*(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?fn\s+(into_[A-Za-z0-9_]*)\s*\(\s*&(?:mut\s+)?self", code):
        problems.append(f"{path}: {m.group(1)} takes &self")
for path in sorted((ROOT / "qml/Hics/Files").glob("*.qml")):
    if not upper.fullmatch(path.stem):
        problems.append(f"{path}: QML type/file must be UpperCamelCase")
    text = path.read_text(errors="ignore")
    if re.search(r"(?m)^\s*component\s+[A-Za-z_]", text):
        continue
    for m in re.finditer(r"(?m)^\s*signal\s+([A-Za-z_][A-Za-z0-9_]*)", text):
        if not re.fullmatch(r"[a-z][A-Za-z0-9]*", m.group(1)):
            problems.append(f"{path}: QML signal {m.group(1)} is not camelCase")
if problems:
    print("\n".join(problems[:40]), file=__import__("sys").stderr)
    raise SystemExit("naming convention violations")
print("PASS naming tables rust modules/types/functions/constants/tests and QML types/signals")
