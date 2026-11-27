#!/usr/bin/env python3
"""Generate the pseudolocale catalog (REQ-I18N-042/043).

Every message becomes accented text padded to roughly 130–140 % of the source length, the
spec's §4.10 recipe («Ĥíĉš Fíĺéš» + 30–40 %). That exposes truncation, fixed widths,
concatenation without a space, and badly aligned buttons before a translator ever sees it.

The output is `i18n/hics-files_qps-ploc.ts` and is *not* embedded in a release build: the
probe script loads it explicitly and `check-translations.py` ignores it.

Usage: python3 scripts/make-pseudolocale.py [source.ts] [output.ts]
Exit: 0 ok, 1 nothing to do, 2 bad arguments.
"""
from __future__ import annotations

import sys
import xml.etree.ElementTree as ET
from pathlib import Path

# Accented variants keep the text readable while making every glyph wider than Latin.
ACCENTS = {
    "a": "á", "b": "ƀ", "c": "ĉ", "d": "đ", "e": "é", "f": "ƒ", "g": "ĝ", "h": "ĥ",
    "i": "í", "j": "ĵ", "k": "ķ", "l": "ĺ", "m": "m", "n": "ń", "o": "ó", "p": "ṕ",
    "q": "q", "r": "ŕ", "s": "š", "t": "ţ", "u": "ú", "v": "ṽ", "w": "ŵ", "x": "ẋ",
    "y": "ý", "z": "ž",
    "A": "Á", "B": "Ɓ", "C": "Ĉ", "D": "Đ", "E": "É", "F": "Ƒ", "G": "Ĝ", "H": "Ĥ",
    "I": "Í", "J": "Ĵ", "K": "Ķ", "L": "Ĺ", "M": "M", "N": "Ń", "O": "Ó", "P": "Ṕ",
    "Q": "Q", "R": "Ŕ", "S": "Š", "T": "Ţ", "U": "Ú", "V": "Ṽ", "W": "Ŵ", "X": "Ẋ",
    "Y": "Ý", "Z": "Ž",
}

# The spec's sample prefix, shown once per message so the pseudolocale is obvious.
PREFIX = "Ĥíĉš Fíĺéš: "
TARGET_RATIO = 1.35


def pseudo(text: str) -> str:
    """Accent every letter and pad to ~135 % of the original length.

    Placeholders (`%1`, `%n`) are preserved verbatim: a pseudolocale that breaks them
    would test the wrong thing.
    """
    if not text.strip():
        return text
    # Split on placeholders so they survive untouched.
    parts: list[tuple[bool, str]] = []
    buffer = ""
    index = 0
    while index < len(text):
        char = text[index]
        if char == "%":
            marker = text[index:index + 2]
            if len(marker) == 2 and (marker[1].isdigit() or marker[1] == "n" or marker[1] == "%"):
                if buffer:
                    parts.append((True, buffer))
                    buffer = ""
                parts.append((False, marker))
                index += 2
                continue
        buffer += char
        index += 1
    if buffer:
        parts.append((True, buffer))

    accented = "".join(
        "".join(ACCENTS.get(letter, letter) for letter in chunk) if translatable else chunk
        for translatable, chunk in parts
    )
    # Pad with a repeated accent so the string is visibly longer than the source.
    wanted = int(len(text) * TARGET_RATIO)
    padding = wanted - len(accented)
    if padding > 0:
        accented += "·" * padding
    return PREFIX + accented


def main(argv: list[str]) -> int:
    source = Path(argv[1]) if len(argv) > 1 else Path("i18n/hics-files_ru.ts")
    output = Path(argv[2]) if len(argv) > 2 else Path("i18n/hics-files_qps-ploc.ts")
    if not source.is_file():
        print(f"make-pseudolocale: {source} not found", file=sys.stderr)
        return 2
    tree = ET.parse(source)
    root = tree.getroot()
    root.set("language", "qps-ploc")
    count = 0
    for message in root.iter("message"):
        source_el = message.find("source")
        translation_el = message.find("translation")
        if source_el is None or translation_el is None:
            continue
        # Pseudolocalize the *source* text: the point is to widen what the developer
        # wrote, independently of which real translation exists.
        source_text = "".join(source_el.itertext()) or ""
        forms = [form.text or "" for form in translation_el.findall("numerusform")]
        for child in list(translation_el):
            translation_el.remove(child)
        translation_el.attrib.pop("type", None)
        if forms:
            translation_el.text = None
            for _ in forms:
                ET.SubElement(translation_el, "numerusform").text = pseudo(source_text)
        else:
            translation_el.text = pseudo(source_text)
        count += 1
    ET.indent(tree, space="    ")
    tree.write(output, encoding="utf-8", xml_declaration=True)
    print(f"make-pseudolocale: wrote {count} messages to {output}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))