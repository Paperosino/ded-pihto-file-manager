"""Lint direct input declarations even when no GUI probe reached the screen."""
from pathlib import Path
import re
import sys

QML = Path(__file__).resolve().parents[2] / "qml/Hics/Files"
TOKEN = re.compile(r"""(?<!\\)//[^\n]*|/\*.*?\*/|"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'|`(?:\\.|[^`\\])*`""", re.S)
FIELD = re.compile(r"\b(TextField|TextArea|TextInput|TextEdit)\s*\{")


def scan(text):
    clean = TOKEN.sub(lambda m: re.sub(r"[^\n]", " ", m.group()), text)
    for match in FIELD.finditer(clean):
        depth = 1
        body = []
        for c in clean[match.end():]:
            if c == "}":
                depth -= 1
            if depth == 0:
                break
            if depth == 1:
                body.append(c)
            if c == "{":
                depth += 1
        keys = set(re.findall(r"(?<![.\w])(\w+)\s*:", "".join(body)))
        if re.search(r"(?m)^\s*opacity:\s*0\s*;?\s*$", "".join(body)):
            continue  # invisible keyboard-only sink
        required = {"color"}
        if match[1] in ("TextField", "TextArea"):
            required.add("background")
        if "placeholderText" in keys:
            required.add("placeholderTextColor")
        yield clean.count("\n", 0, match.start())+1, match[1], sorted(required-keys)


def main():
    files = sorted(QML.rglob("*.qml"))
    count = errors = 0
    for path in files:
        for line, kind, missing in scan(path.read_text()):
            count += 1
            if missing:
                print(f"{path.name}:{line} {kind} missing {', '.join(missing)}")
                errors += 1
    print(len(files), "QML files;", count, "inputs;", errors, "incomplete styles")
    return int(bool(errors) or not count)


if __name__ == "__main__":
    sys.exit(main())
