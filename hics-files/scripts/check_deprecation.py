#!/usr/bin/env python3
"""Check CHANGELOG deprecation history (REQ-API-126).

Every release section is `## <version>`. A feature may be listed under
`### Removed` only after the same token appeared under `### Deprecated` in at
least two earlier release sections. Release sections are ordered oldest first.
"""
from __future__ import annotations
import re
import sys
from pathlib import Path


def release_sections(text: str) -> list[tuple[str, str]]:
    sections: list[tuple[str, str]] = []
    current: str | None = None
    body: list[str] = []
    for line in text.splitlines():
        match = re.match(r"^##\s+(.+?)\s*$", line)
        if match:
            if current is not None:
                sections.append((current, "\n".join(body)))
            current = match.group(1).strip()
            body = []
        elif current is not None:
            body.append(line)
    if current is not None:
        sections.append((current, "\n".join(body)))
    return sections


def bullets(body: str, heading: str) -> list[str]:
    match = re.search(r"(?ms)^###\s+" + re.escape(heading) + r"\s*$(.*?)(?=^###\s|\Z)", body)
    if not match:
        return []
    items = []
    for line in match.group(1).splitlines():
        item = re.match(r"^\s*[-*+]\s+(.+?)\s*$", line)
        if item:
            value = item.group(1).strip("`* ")
            key = value.split(":", 1)[0].split("—", 1)[0].strip("`* ")
            if key:
                items.append(key)
    return items


def errors(text: str) -> list[str]:
    problems: list[str] = []
    history: dict[str, int] = {}
    for version, body in release_sections(text):
        if version.lower().startswith(("deprecation", "unreleased")):
            continue
        removed = bullets(body, "Removed")
        for item in removed:
            if history.get(item, 0) < 2:
                problems.append(
                    f"{version}: {item!r} removed after {history.get(item, 0)} warning releases (need 2)"
                )
        for item in set(bullets(body, "Deprecated")):
            history[item] = history.get(item, 0) + 1
    return problems


def main(argv: list[str]) -> int:
    path = Path(argv[1]) if len(argv) > 1 else Path("CHANGELOG.md")
    if not path.is_file():
        print(f"check-deprecation: missing {path}", file=sys.stderr)
        return 1
    problems = errors(path.read_text(encoding="utf-8"))
    for problem in problems:
        print(problem, file=sys.stderr)
    print("PASS deprecation history" if not problems else "BLOCKED deprecation history")
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
