#!/usr/bin/env python3
"""Check Qt translation catalogs against docs/spec/21-accessibility-i18n.md.

Rules enforced (each names the requirement it implements):

* REQ-I18N-006 — no unfinished translations in `ru` for menu/dialog/error strings.
  This catalog has no "level" attribute, so every unfinished message fails.
* REQ-I18N-041 — placeholders must match the source exactly in count, order
  and spelling (also recognize Qt %10..%99, %L1..%L99 and %Ln).
* REQ-I18N-008 — numerus messages need non-empty forms: Russian 3, English 2.
  Check numerus metadata and duplicate Qt message identities as catalog integrity gates.
* REQ-I18N-038/040 — the normative glossary: `Trash` must not become «мусор», `folder`
  must not become «директория», and `eject`/`extract` must not collapse to one word
  (REQ-I18N-039).
* REQ-I18N-003 — no source string may be built by concatenation: a message whose source
  begins or ends with a space, or contains ` ·`, is flagged for review.

* All embedded QM catalogs (including pseudolocale) must match a fresh Qt 6
  lrelease compilation semantically, checked with Qt 6 lconvert.

Usage: python3 scripts/check-translations.py [i18n_dir]
Exit: 0 ok, 1 violations, 2 bad arguments.
"""
from __future__ import annotations

import os
import re
import shutil
import subprocess
import tempfile
import sys
import xml.etree.ElementTree as ET
from pathlib import Path

# QString::arg accepts %1..%99 and localized %L1..%L99; numerus uses %n/%Ln.
# A percent sign is not a general escape in Qt ("% " remains ordinary text).
PLACEHOLDER = re.compile(r"%L?(?:[1-9][0-9]?|n)")

# REQ-I18N-038/040: forbidden Russian renderings per the normative glossary.
FORBIDDEN = [
    (re.compile(r"\bкаталог", re.I), "«каталог» — используйте «папка» (REQ-I18N-040)"),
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
    return PLACEHOLDER.findall(text)


def read_glossary(path: Path) -> dict[str, str]:
    terms = {}
    for line in path.read_text(encoding="utf-8").splitlines():
        if not line.startswith("| ") or line.startswith("| English |"):
            continue
        source, target = (cell.strip().casefold() for cell in line.strip("|").split("|"))
        if not source or not target or source in terms:
            raise ValueError(f"{path}: invalid glossary entry {line!r}")
        terms[source] = target
    if not {"folder", "trash", "eject", "extract"} <= terms.keys():
        raise ValueError(f"{path}: incomplete glossary")
    return terms


def check_catalog(path: Path, language: str, problems: list[str]) -> int:
    """Return the number of messages checked."""
    try:
        tree = ET.parse(path)
    except ET.ParseError as error:
        problems.append(f"{path}: not valid XML: {error}")
        return 0
    root = tree.getroot()
    terms = read_glossary(Path(__file__).resolve().parents[1] / "i18n/glossary.md")
    # TS language metadata is authoritative; retain the caller's filename fallback.
    language = root.get("language", language).replace("-", "_").split("_")[0]
    checked = 0
    ids: set[str] = set()
    contents: dict[tuple[str, str, str], set[str]] = {}
    contexts = {message: context.findtext("name", "")
                for context in root.findall("context") for message in context.findall("message")}
    # A matching TS/QM pair still fails at runtime if a bridge message was
    # accidentally appended to a QML component's context. Check simple literals.
    bridge = path.parent.parent / "crates/hics-fm-qt/cpp/messages.cpp"
    if bridge.is_file() and language in ("en", "ru"):
        expected = set(re.findall(r'\btr\("([^"\\]+)"\)', bridge.read_text()))
        actual = {m.findtext("source") for m, context in contexts.items() if context == "hics"}
        for source in sorted(expected - actual):
            problems.append(f"{path}: missing hics context translation for {source!r}")
    for message in root.iter("message"):
        source_el = message.find("source")
        translation_el = message.find("translation")
        if source_el is None or translation_el is None:
            problems.append(f"{path}: message without source or translation")
            continue
        checked += 1
        # itertext omits Qt byte nodes; reject corrupted NUL keys before flattening.
        # Literal escaped markup was also left by an earlier broken hint migration.
        for element in (source_el, translation_el):
            nul_node = any(re.fullmatch(r"x0+|0+", byte.get("value", ""), re.I)
                           for byte in element.iter("byte"))
            nul_markup = re.search(r'''<byte\b[^>]*\bvalue\s*=\s*["'](?:x0+|0+)["']''',
                                   "".join(element.itertext()), re.I)
            if nul_node or nul_markup:
                problems.append(f"{path}: corrupt NUL byte in catalog source/translation")
        source = "".join(source_el.itertext()) or ""
        translation = "".join(translation_el.itertext()) or ""

        # Qt Translator::resolveDuplicates: numerus is not part of identity;
        # distinct nonempty IDs may share content. <extracomment> is not disambiguation.
        # https://code.qt.io/cgit/qt/qttools.git/tree/src/linguist/shared/translator.cpp
        identity = (contexts.get(message, ""), source,
                    message.findtext("comment", "") if source else "")
        message_id = message.get("id", "")
        previous = contents.setdefault(identity, set())
        if ((message_id and message_id in ids)
                or (previous and (not message_id or "" in previous))):
            problems.append(f"{path}: duplicate message identity {identity!r}, id={message_id!r}")
        previous.add(message_id)
        if message_id:
            ids.add(message_id)

        if translation_el.get("type") in {"vanished", "obsolete"}:
            problems.append(f"{path}: stale translation {source!r} (REQ-ENG-167)")
        numerus = translation_el.findall("numerusform")
        plural = message.get("numerus") == "yes"
        has_n = any(token in ("%n", "%Ln") for token in placeholders(source))
        if (numerus or has_n) and not plural:
            problems.append(f"{path}: plural message without numerus=yes for {source!r} (REQ-I18N-008)")
        expected = {"en": 2, "ru": 3}.get(language)
        if plural and expected is not None and len(numerus) != expected:
            problems.append(
                f"{path}: {language} needs {expected} plural forms, got {len(numerus)} "
                f"for {source!r} (REQ-I18N-008)"
            )
        if numerus and any(not "".join(form.itertext()).strip() for form in numerus):
            problems.append(f"{path}: empty plural form for {source!r} (REQ-I18N-008)")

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

        if language == "ru":
            for pattern, hint in FORBIDDEN:
                if pattern.search(translation):
                    problems.append(f"{path}: {translation!r} uses {hint}")
            # Check the action verb, including menu mnemonics and ellipses.
            action = source.replace("&", "").strip().casefold().replace("…", "...")
            label = translation.replace("&", "").strip().casefold()
            # Match complete action labels, not substrings in descriptive sentences.
            term = terms.get(action.rstrip("."))
            context = contexts.get(message, "")
            if action == "cut" and (message.findtext("comment") == "state"
                                    or (source == "cut" and context == "FileDelegate")):
                term = "вырезано"
            if action == "rename" and context in {"NewFolderEditor", "RecoveryDialog"}:
                term = "переименование"  # dialog title
            if action == "permissions" and label == "права доступа":
                term = label
            if term and label.rstrip("….") != term:
                problems.append(f"{path}: {source!r} must be «{term}», got {translation!r}")
            for verb in ("eject", "extract"):
                expected = terms[verb]
                if re.match(rf"^{verb}\b", action) and not re.match(rf"^{expected}\b", label):
                    problems.append(f"{path}: '{verb}' must be «{expected}», got {translation!r}")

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


def check_compiled_catalog(path: Path, problems: list[str]) -> None:
    """Compare actual QM lookups with a fresh Qt 6 compilation, not mtimes.

    Dump both QMs with the same lconvert so different Qt serialization versions
    do not create false failures. Compare all compiled identities and values,
    including disambiguation and plural forms; TS metadata remains checked above.
    """
    tools = {}
    for name in ("lrelease", "lconvert"):
        tools[name] = shutil.which(name + "6") or shutil.which(name, path="/usr/lib/qt6/bin")
        if not tools[name]:
            problems.append(f"{path}: Qt 6 {name} is required to verify compiled catalogs")
            return
    compiled = path.with_suffix(".qm")
    if not compiled.is_file():
        problems.append(f"{compiled}: missing compiled catalog; regenerate with Qt 6 lrelease")
        return
    # Honor an explicit scratch location, but reject RAM-backed storage before
    # invoking Qt. /var/tmp is the portable disk-scratch fallback, never /tmp.
    scratch = Path(os.environ.get("TMPDIR", "/var/tmp"))
    try:
        filesystem = subprocess.run(["findmnt", "-n", "-o", "FSTYPE", "-T", str(scratch)],
                                    capture_output=True, text=True, timeout=10, check=True).stdout.strip()
        if not scratch.is_dir() or not filesystem or filesystem in ("tmpfs", "ramfs"):
            raise ValueError(f"{scratch} is not an existing disk scratch directory ({filesystem})")
    except (OSError, subprocess.SubprocessError, ValueError) as error:
        problems.append(f"{path}: set TMPDIR to an existing disk directory to verify catalogs: {error}")
        return
    with tempfile.TemporaryDirectory(dir=scratch, prefix="catalog-freshness-") as directory:
        generated = Path(directory) / compiled.name
        try:
            subprocess.run([tools["lrelease"], str(path), "-qm", str(generated)],
                           capture_output=True, text=True, timeout=30, check=True)
            contents = []
            for index, qm in enumerate((compiled, generated)):
                dump = Path(directory) / f"{index}.ts"
                subprocess.run([tools["lconvert"], "-i", str(qm), "-o", str(dump)],
                               capture_output=True, text=True, timeout=30, check=True)
                root = ET.parse(dump).getroot()
                contents.append(sorted(
                    (context.findtext("name", ""), ET.canonicalize(ET.tostring(message, encoding="unicode")))
                    for context in root.findall("context") for message in context.findall("message")))
            if contents[0] != contents[1]:
                problems.append(f"{compiled}: stale compiled catalog; regenerate with Qt 6 lrelease {path} -qm {compiled}")
        except (OSError, subprocess.SubprocessError, ET.ParseError) as error:
            problems.append(f"{compiled}: cannot verify compiled catalog: {error}")


def lookup_keys(path: Path):
    return {(context.findtext("name", ""), message.findtext("source", ""),
             message.findtext("comment", ""), message.get("numerus", "no"))
            for context in ET.parse(path).findall("context")
            for message in context.findall("message")
            if message.find("translation") is None or message.find("translation").get("type") not in ("vanished", "obsolete")}


def check_message_construction(root: Path, problems: list[str]) -> None:
    """Catch the fragment and raw diagnostic paths that bypass lupdate."""
    qml = root / "qml/Hics/Files"
    rust = root / "crates/hics-fm-qt/src"
    # Literal visible labels bypass extraction. TextMetrics only measures symbol
    # widths, and a list of protocol schemes is data, not a localizable label.
    labels = re.compile(r"""(?:^|[;{])\s*(?:text|title|placeholderText|toolTip|ToolTip\.text|Accessible\.(?:name|description))\s*:\s*(["'])([^"'\n]+)\1""", re.M)
    for path in sorted(qml.rglob("*.qml")):
        text = path.read_text(encoding="utf-8")
        for match in labels.finditer(text):
            value = match[2]
            if value == "{name}-#" and path.name == "BatchRenameDialog.qml":
                continue  # executable rename expression, not a label
            if not any(c.isalpha() for c in value) or re.fullmatch(r"[a-z0-9+.-]+://(?: · [a-z0-9+.-]+://)*", value):
                continue
            block = text[:match.start(1)].rsplit("{", 1)
            if len(block) == 2 and block[0].rstrip().endswith("TextMetrics") and "}" not in block[1]:
                continue
            line = text.count("\n", 0, match.start()) + 1
            problems.append(f"{path}:{line}: untranslated visible label {value!r} (REQ-ENG-168)")
    rules = [
        (qml, "*.qml", r'\+\s*qsTr\s*\(|\bqsTr\s*\("(?:[^"\\]|\\.)*"\)\s*\+'),
        (rust, "*.rs", r'\bset_\w*(?:error|status)\(\s*QString::from\(\s*(?:&error\.to_string\(\)|"[^"\n]*\s[^"\n]*")'),
        (rust, "*.rs", r'(?:Err|invalid|ok_or|failure|format!)\(\s*"[^"\n]*[А-Яа-яЁё]'),
    ]
    for directory, pattern, rule in rules:
        for path in sorted(directory.rglob(pattern)):
            text = path.read_text(encoding="utf-8")
            if path.suffix == ".rs":
                # Keep line offsets and any production items after an inline test module.
                text = re.sub(r"(?ms)^#\[cfg\(test\)\]\s*mod tests\s*\{.*?^\}",
                              lambda m: "\n" * m[0].count("\n"), text)
            for match in re.finditer(rule, text):
                line = text.count("\n", 0, match.start()) + 1
                problems.append(f"{path}:{line}: use one translated template with parameters (REQ-I18N-003)")


def check_source_notes(path: Path, problems: list[str]) -> None:
    for message in ET.parse(path).findall(".//message"):
        text = message.findtext("source", "")
        if re.search("[А-Яа-яЁё]", text):
            problems.append(f"non-English source {text!r} (REQ-ENG-165)")
        if placeholders(text) and not message.findtext("extracomment", "").strip():
            problems.append(f"missing translator note for {text!r} (REQ-I18N-005)")


def check_qml_contexts(directory: Path, problems: list[str]) -> None:
    qml = directory.parent / "qml/Hics/Files"
    if not qml.is_dir():  # isolated catalog checker fixtures
        return
    check_message_construction(directory.parent, problems)
    tool = shutil.which("lupdate6") or shutil.which("lupdate", path="/usr/lib/qt6/bin")
    if not tool:
        problems.append("Qt 6 lupdate is required for QML context verification")
        return
    with tempfile.TemporaryDirectory(dir=os.environ.get("TMPDIR", "/var/tmp")) as scratch:
        source = Path(scratch) / "qml.ts"
        inputs = [str(qml)]
        cpp = directory.parent / "crates/hics-fm-qt/cpp"
        inputs.extend(str(unit) for unit in sorted(cpp.glob("*.cpp")))
        subprocess.run([tool, *inputs, "-no-obsolete", "-ts", str(source)],
                       check=True, capture_output=True, timeout=60)
        check_source_notes(source, problems)
        required = lookup_keys(source)
        if not required:
            problems.append("lupdate found no QML messages")
        for language in ("en", "ru"):
            path = directory / ("hics-files_" + language + ".ts")
            if not path.is_file():
                problems.append(f"missing {path}")
                continue
            for key in sorted(required - lookup_keys(path)):
                problems.append(f"{path}: missing QML lookup {key!r}")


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
    for catalog in sorted(directory.glob("*.ts")):
        check_compiled_catalog(catalog, problems)
    if not problems:
        check_qml_contexts(directory.resolve(), problems)
    if problems:
        print("check-translations: violations\n" + "\n".join(problems))
        return 1
    print(f"check-translations: PASS ({len(catalogs)} catalogs, {total} messages)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
