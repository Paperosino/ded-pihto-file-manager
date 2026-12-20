#!/usr/bin/env python3
"""Generate and validate the HICS Files release issue against QA §17.1."""
import argparse
from pathlib import Path
import re
import sys
from urllib.parse import urlsplit

ROOT = Path(__file__).resolve().parents[1]
SPEC = ROOT / "docs/spec/22-testing-qa.md"
TEMPLATE = ROOT.parent / ".github/ISSUE_TEMPLATE/hics-files-release.md"
MANDATORY = ("ext4", "btrfs", "xfs", "tmpfs")
OPTIONAL = ("vfat", "exfat", "ntfs3", "f2fs")
DEPRECATION = ("Deprecation policy (REQ-API-126): ни одна функция не удалена без "
               "двух релизов предупреждения и записи в CHANGELOG")
EXTRA = {
    1: "T0 на 8 физических ядрах за ≤ 20 с",
    6: " ".join(f"{fs}=PASS" for fs in MANDATORY),
    7: "Для каждой ФС указать PASS или SKIP(причина)",
    18: "Приложить снимки RTL с зеркальными панелями и направлением прогресса",
    22: "Без визуального контроля по hics-files/docs/qa/ORCA.md, приложить протокол",
    30: "Записано на release-сборке этого коммита",
}


def criteria():
    table = SPEC.read_text().split("### 17.1.", 1)[1].split("### 17.2.", 1)[0]
    rows = [line.strip("|").split("|") for line in table.splitlines() if re.match(r"^\| \d+ \|", line)]
    if [int(row[0]) for row in rows] != list(range(1, 31)):
        raise ValueError("Expected the 30 release criteria of §17.1 in order")
    for row in rows:
        number, item, threshold, owner = map(str.strip, row)
        n = int(number)
        suffix = f". {EXTRA[n]}" if n in EXTRA else ""
        yield n, f"{number}. {item} — {threshold} ({owner}){suffix}"


def template():
    text = """---
name: Приёмка релиза HICS Files
about: Проверки по разделу 17.1 ТЗ
title: '[HICS Files] Приёмка релиза '
---

Коммит: SHA

Замените SHA полным хешем проверяемой сборки. После каждой проверки
отметьте пункт и замените ссылку после стрелки на HTTPS-адрес отчёта.
Один отчёт может подтверждать несколько пунктов. Для необязательной ФС
допустим SKIP(причина). Пропуски обязательных ФС блокируют выпуск.

"""
    for n, label in criteria():
        text += f"- [ ] {label} → URL\n"
        if n == 7:
            text += "Дополнительные ФС: " + " ".join(f"{fs}=TODO" for fs in OPTIONAL) + "\n"
    text += f"- [ ] {DEPRECATION} → URL\n"
    return text


def evidence(url):
    try:
        parts = urlsplit(url)
        return bool(parts.scheme == "https" and parts.hostname and not parts.username
                    and not parts.password and parts.path.strip("/") and not re.search(r"\s", url))
    except ValueError:
        return False


def errors(text, sha):
    lines = text.splitlines()
    if not re.fullmatch("[0-9a-f]{40}", sha) or [s for s in lines if s.startswith("Коммит:")] != [f"Коммит: {sha}"]:
        yield "Нужен точный SHA проверяемого коммита"
    entries = [s for s in lines if re.match(r"^- \[.\] ", s)]
    if len(entries) != 31:
        yield f"Ожидалось 30 пунктов и deprecation-проверка, найдено {len(entries)}"
    for n, label in criteria():
        prefix = f"- [x] {label} → "
        if len(entries) < n or not entries[n-1].startswith(prefix) or not evidence(entries[n-1][len(prefix):]):
            yield f"Пункт {n} не подтверждён или изменён"
    deprecation_prefix = f"- [x] {DEPRECATION} → "
    if len(entries) >= 31 and (not entries[30].startswith(deprecation_prefix)
                               or not evidence(entries[30][len(deprecation_prefix):])):
        yield "Deprecation-политика не подтверждена: покажите два релиза предупреждения и запись в CHANGELOG"
    optional = [s for s in lines if s.startswith("Дополнительные ФС:")]
    rule = "Дополнительные ФС: " + " ".join(fr"{fs}=(?:PASS|SKIP\([^()]*[^()\s][^()]*\))" for fs in OPTIONAL)
    if len(optional) != 1 or not re.fullmatch(rule, optional[0]):
        yield "Для vfat, exfat, ntfs3 и f2fs нужны результаты или обоснования пропуска"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--template", action="store_true")
    parser.add_argument("--commit")
    args = parser.parse_args()
    if args.template:
        print(template(), end="")
        return 0
    if not args.commit:
        parser.error("--commit SHA required when reading the release issue on stdin")
    issues = list(errors(sys.stdin.read(), args.commit))
    if not args.template:
        import check_deprecation
        issues.extend(check_deprecation.errors((ROOT / "CHANGELOG.md").read_text(encoding="utf-8")))
    for issue in issues:
        print(issue, file=sys.stderr)
    print("BLOCKED" if issues else "PASS", "release ticket §17.1")
    return int(bool(issues))


if __name__ == "__main__":
    sys.exit(main())
