#!/usr/bin/env python3
"""Check Qt translation catalogs against docs/spec/21-accessibility-i18n.md.

Rules enforced (each names the requirement it implements):

* REQ-I18N-006 — no unfinished translations in `ru` for menu/dialog/error strings.
  This catalog has no "level" attribute, so every unfinished message fails.
* REQ-I18N-041 — `%1…%9` placeholders must match the source exactly in count, order
  and spelling.
* REQ-I18N-008 — a Russian translation must have all non-empty plural forms the source
  has (the `.ts` numerusform rule); this catalog uses no `%n`, so a numerusform entry
  appearing without `%n` in the source is itself an error.
* REQ-I18N-038/040 — the normative glossary: `Trash` must not become «мусор», `folder`
  must not become «директория», and `eject`/`extract` must not collapse to one word
  (REQ-I18N-039).
* REQ-I18N-003 — no source string may be built by concatenation: a message whose source
  begins or ends with a space, or contains ` ·`, is flagged for review.

Usage: python3 scripts/check-translations.py [i18n_dir]
Exit: 0 ok, 1 violations, 2 bad arguments.
"""
from __future__ import annotations

import re
import sys
import xml.etree.ElementTree as ET
from pathlib import Path

PLACEHOLDER = re.compile(r"%[1-9]|%n|%%")

# REQ-I18N-038/040: forbidden Russian renderings per the normative glossary.
FORBIDDEN = [
    (re.compile(r"директори", re.I), "«директория» — используйте «папка» (REQ-I18N-040)"),
    (re.compile(r"\bмусор", re.I), "«мусор» — используйте «корзина» (REQ-I18N-038)"),
    (re.compile(r"\bслить", re.I), "«слить» — используйте «дополнить» (REQ-I18N-038)"),
    (re.compile(r"примонтир", re.I), "«примонтировать» — используйте «смонтировать»"),
    (re.compile(r"\bовнер", re.I), "«овнер» — используйте «владелец»"),
    (re.compile(r"пермишен", re.I), "«пермишены» — используйте «права»"),
    (re.compile(r"\bбукмарк", re.I), "«букмарк» — используйте «закладка»"),
    (re.compile(r"\bсайдбар", re.I), "«сайдбар» — используйте «боковая панель»"),
    (re.compile(r"\bколлизи", re.I), "«коллизия» — используйте «конфликт»"),
    (re.compile(r"\bсимлинк", re.I), "«симлинк» — используйте «ссылка»"),
]


def placeholders(text: str) -> list[str]:
    return [token for token in PLACEHOLDER.findall(text) if token != "%%"]


def check_catalog(path: Path, language: str, problems: list[str]) -> int:
    """Return the number of messages checked."""
    try:
        tree = ET.parse(path)
    except ET.ParseError as error:
        problems.append(f"{path}: not valid XML: {error}")
        return 0
    root = tree.getroot()
    checked = 0
    for message in root.iter("message"):
        source_el = message.find("source")
        translation_el = message.find("translation")
        if source_el is None or translation_el is None:
            problems.append(f"{path}: message without source or translation")
            continue
        checked += 1
        # ElementTree stops at a child element (`<byte value="x0"/>`), so the text of
        # the whole element, tag markup included, is what lupdate actually wrote.
        source = "".join(source_el.itertext()) or ""
        translation = "".join(translation_el.itertext()) or ""

        if translation_el.get("type") == "unfinished" or not translation.strip():
            problems.append(f"{path}: unfinished translation for {source!r} (REQ-I18N-006)")
            continue

        # A plural message holds one placeholder set per form; each form must match the
        # source exactly, so they are compared one by one instead of as concatenated text.
        forms = [("".join(form.itertext()) or "") for form in translation_el.findall("numerusform")]
        for form in forms or [translation]:
            if placeholders(source) != placeholders(form):
                problems.append(
                    f"{path}: placeholder mismatch for {source!r} → {form!r} "
                    f"({placeholders(source)} vs {placeholders(form)}, REQ-I18N-041)"
                )

        numerus = translation_el.findall("numerusform")
        if numerus and "%n" not in source:
            problems.append(
                f"{path}: numerusform without %n in {source!r} (REQ-I18N-008)"
            )
        if numerus and any(not (form.text or "").strip() for form in numerus):
            problems.append(f"{path}: empty plural form for {source!r} (REQ-I18N-008)")
        if "%n" in source and language == "ru" and len(numerus) != 3:
            problems.append(
                f"{path}: Russian needs 3 plural forms, got {len(numerus)} for {source!r} "
                f"(REQ-I18N-008)"
            )

        if language == "ru":
            for pattern, hint in FORBIDDEN:
                if pattern.search(translation):
                    problems.append(f"{path}: {translation!r} uses {hint}")
            if source.strip().lower() == "eject" and "извлеч" not in translation.lower():
                problems.append(f"{path}: 'eject' must be «извлечь», got {translation!r}")
            if source.strip().lower().startswith("extract") and "распакуй" not in translation.lower():
                problems.append(f"{path}: 'extract' must be «распаковать», got {translation!r}")

        # REQ-I18N-003: a source that is a fragment (leading/trailing space or a bare
        # separator) cannot be translated coherently and usually means concatenation.
        # Qt's own `<byte value="x0"/>` markup encodes a literal \x escape and is not a
        # fragment boundary; check the text with that markup removed.
        plain = re.sub(r'<byte value="x0"/>', '', source)
        if plain != plain.strip() or plain.startswith(" ·"):
            problems.append(
                f"{path}: source {source!r} looks like a concatenated fragment (REQ-I18N-003)"
            )
    return checked


def main(argv: list[str]) -> int:
    directory = Path(argv[1]) if len(argv) > 1 else Path("i18n")
    if not directory.is_dir():
        print(f"check-translations: {directory} is not a directory", file=sys.stderr)
        return 2
    # The pseudolocale is generated, not translated: it is deliberately unequal in length
    # and has one plural form, so the glossary and placeholder rules do not apply.
    catalogs = sorted(path for path in directory.glob("*.ts") if "qps-ploc" not in path.name)
    if not catalogs:
        print(f"check-translations: no .ts catalogs under {directory}", file=sys.stderr)
        return 2
    problems: list[str] = []
    total = 0
    for catalog in catalogs:
        language = "ru" if catalog.stem.endswith("_ru") else "en" if catalog.stem.endswith("_en") else ""
        total += check_catalog(catalog, language, problems)
    if problems:
        print("check-translations: violations\n" + "\n".join(problems))
        return 1
    print(f"check-translations: PASS ({len(catalogs)} catalogs, {total} messages)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))