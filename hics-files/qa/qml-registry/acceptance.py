#!/usr/bin/env python3
"""Independent acceptance for REQ-ENG-069 (QML module registration).

REQ-ENG-069: all QML types MUST be registered in ``qml/Hics/Files/qmldir`` and
imported as ``import Hics.Files 1.0``.

The oracle reads the real QML sources and qmldir, parses them independently of
``scripts/qml_contracts.py``, and additionally invokes the repository's
``qml_contracts.audit()`` gate used by ``scripts/check-test-suite.py``.  It
verifies that every ``*.qml`` file under ``qml/Hics/Files`` is registered
one-to-one with a matching type name, that every declaration and every QML
module import uses version 1.0, that type names are unique, and that the
repository contract audit reports no problems.  Synthetic registry and import
fixtures exercise the negative controls for each parser.

Nothing is built, executed, or written; ``--root`` may point at another
checkout.  Comments and string literals do not create or hide module imports.

Usage:  python3 -B qa/qml-registry/acceptance.py [--root DIR] [--skip-self-test]
Exit:   0 every check passed, 1 at least one FAIL/GAP, 2 bad arguments.
"""
from __future__ import annotations

import argparse
import importlib.util
import re
import sys
from collections import Counter
from dataclasses import dataclass
from pathlib import Path

# Loading scripts/qml_contracts.py must not leave __pycache__ in the checkout.
sys.dont_write_bytecode = True

IDS = ("REQ-ENG-069",)
MODULE_DIR = Path("qml/Hics/Files")
MODULE_VERSION = "1.0"


class Report:
    def __init__(self) -> None:
        self.lines: list[tuple[str, str, str, str]] = []
        self.failures = 0
        self.passes = 0

    def pass_(self, rid: str, name: str, detail: str) -> None:
        self.passes += 1
        self.lines.append(("PASS", rid, name, detail))

    def fail(self, rid: str, name: str, detail: str) -> None:
        self.failures += 1
        self.lines.append(("FAIL", rid, name, detail))

    def check(self, rid: str, name: str, ok: bool, pass_detail: str,
              fail_detail: str) -> bool:
        if ok:
            self.pass_(rid, name, pass_detail)
        else:
            self.fail(rid, name, fail_detail)
        return ok

    def emit(self) -> int:
        for status, rid, name, detail in self.lines:
            print(f"{status} {rid} {name}: {detail}", flush=True)
        print(
            f"SUMMARY qml-registry: {self.passes} PASS, {self.failures} FAIL/GAP; "
            f"{len(IDS)} ids covered",
            flush=True,
        )
        return 1 if self.failures else 0


@dataclass(frozen=True)
class Declaration:
    line: int
    name: str
    version: str
    filename: str
    singleton: bool


@dataclass(frozen=True)
class ModuleImport:
    line: int
    version: str | None
    alias: str | None
    tail: str


@dataclass
class Analysis:
    declarations: list[Declaration]
    parse_problems: list[str]
    duplicate_names: list[str]
    duplicate_files: list[str]
    missing_from_qmldir: list[str]
    missing_on_disk: list[str]
    mismatched_names: list[str]
    wrong_declaration_versions: list[str]
    import_problems: list[str]


QMLDIR_DECL = re.compile(
    r"(?:(singleton)\s+)?(?:internal\s+)?"
    r"([A-Za-z_]\w*)\s+(\d+\.\d+)\s+([A-Za-z_]\w*\.qml)"
)
QMLDIR_DIRECTIVE = re.compile(
    r"(?:plugin|classname|typeinfo|depends|import|optional|designersupported|prefer)\b"
)
HICS_FILES_IMPORT = re.compile(r"^[ \t]*import[ \t]+Hics\.Files\b(.*)$")


def parse_qmldir(text: str) -> tuple[list[Declaration], list[str]]:
    """Parse type declarations from a qmldir, keeping non-type directives out."""
    declarations: list[Declaration] = []
    problems: list[str] = []
    for lineno, raw in enumerate(text.splitlines(), 1):
        line = raw.split("#", 1)[0].strip()
        if not line:
            continue
        if QMLDIR_DIRECTIVE.match(line):
            continue
        match = QMLDIR_DECL.fullmatch(line)
        if match is None:
            problems.append(
                f"line {lineno}: unexpected qmldir declaration {line!r}"
            )
            continue
        singleton, name, version, filename = match.groups()
        declarations.append(
            Declaration(lineno, name, version, filename, bool(singleton))
        )
    return declarations, problems


def strip_qml_trivia(text: str) -> str:
    """Blank QML comments and string literals while preserving line numbers."""
    out = list(text)
    n = len(text)
    i = 0

    def blank(start: int, end: int) -> None:
        for pos in range(start, min(end, n)):
            if out[pos] not in "\r\n":
                out[pos] = " "

    while i < n:
        if text.startswith("//", i):
            end = text.find("\n", i)
            if end < 0:
                end = n
            blank(i, end)
            i = end
            continue
        if text.startswith("/*", i):
            end = text.find("*/", i + 2)
            end = n if end < 0 else end + 2
            blank(i, end)
            i = end
            continue
        char = text[i]
        if char in "\"'`":
            quote = char
            end = i + 1
            while end < n:
                if text[end] == "\\":
                    end += 2
                    continue
                if text[end] == quote:
                    end += 1
                    break
                end += 1
            blank(i, end)
            i = end
            continue
        i += 1
    return "".join(out)


def hics_files_imports(text: str) -> list[ModuleImport]:
    """Return every literal import of Hics.Files with its parsed version."""
    code = strip_qml_trivia(text)
    imports: list[ModuleImport] = []
    for lineno, line in enumerate(code.splitlines(), 1):
        match = HICS_FILES_IMPORT.match(line)
        if match is None:
            continue
        tail = match.group(1).strip()
        if tail.endswith(";"):
            tail = tail[:-1].rstrip()
        alias_match = re.search(r"(?:^|\s)as\s+([A-Za-z_]\w*)\s*$", tail)
        alias = None
        remainder = tail
        if alias_match is not None:
            alias = alias_match.group(1)
            remainder = tail[:alias_match.start()].strip()
        version = remainder if re.fullmatch(r"\d+\.\d+", remainder) else None
        imports.append(ModuleImport(lineno, version, alias, tail))
    return imports


def analyze_module(sources: dict[str, str], qmldir_text: str) -> Analysis:
    declarations, parse_problems = parse_qmldir(qmldir_text)
    names = [item.name for item in declarations]
    files = [item.filename for item in declarations]

    duplicate_names = [
        f"{name}: declared {count} times"
        for name, count in sorted(Counter(names).items()) if count > 1
    ]
    duplicate_files = [
        f"{filename}: declared {count} times"
        for filename, count in sorted(Counter(files).items()) if count > 1
    ]
    source_files = set(sources)
    declared_files = set(files)
    missing_from_qmldir = [
        f"{filename}: QML file absent from qmldir"
        for filename in sorted(source_files - declared_files)
    ]
    missing_on_disk = [
        f"{filename}: declared in qmldir but no such QML file"
        for filename in sorted(declared_files - source_files)
    ]
    mismatched_names = [
        f"line {item.line}: {item.name} points to {item.filename}, "
        f"expected {item.name}.qml"
        for item in declarations if item.filename != f"{item.name}.qml"
    ]
    wrong_declaration_versions = [
        f"line {item.line}: {item.name} uses {item.version}, "
        f"expected {MODULE_VERSION}"
        for item in declarations if item.version != MODULE_VERSION
    ]

    import_problems: list[str] = []
    for filename, text in sorted(sources.items()):
        imports = hics_files_imports(text)
        if not imports:
            import_problems.append(f"{filename}: no Hics.Files import")
            continue
        for item in imports:
            if item.version == MODULE_VERSION:
                continue
            if item.version is None:
                detail = f"unversioned or malformed import {item.tail!r}"
            else:
                detail = f"version {item.version}"
            import_problems.append(
                f"{filename}:{item.line}: Hics.Files {detail}, "
                f"expected {MODULE_VERSION}"
            )

    return Analysis(
        declarations=declarations,
        parse_problems=parse_problems,
        duplicate_names=duplicate_names,
        duplicate_files=duplicate_files,
        missing_from_qmldir=missing_from_qmldir,
        missing_on_disk=missing_on_disk,
        mismatched_names=mismatched_names,
        wrong_declaration_versions=wrong_declaration_versions,
        import_problems=import_problems,
    )


def all_clear(analysis: Analysis) -> bool:
    return not any((
        analysis.parse_problems,
        analysis.duplicate_names,
        analysis.duplicate_files,
        analysis.missing_from_qmldir,
        analysis.missing_on_disk,
        analysis.mismatched_names,
        analysis.wrong_declaration_versions,
        analysis.import_problems,
    ))


def load_contracts(root: Path):
    path = root / "scripts/qml_contracts.py"
    if not path.is_file():
        return None, "scripts/qml_contracts.py is missing"
    try:
        spec = importlib.util.spec_from_file_location(
            "_hics_qml_contracts_acceptance", path,
        )
        if spec is None or spec.loader is None:
            return None, "scripts/qml_contracts.py has no import loader"
        module = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(module)
    except Exception as exc:  # report import failure as evidence, never skip
        return None, (
            f"scripts/qml_contracts.py could not be imported: "
            f"{type(exc).__name__}: {exc}"
        )
    module_root = Path(module.ROOT).resolve()
    if module_root != root.resolve():
        return None, (
            f"qml_contracts ROOT is {module_root}, expected {root.resolve()}"
        )
    return module, None


def read_module(root: Path) -> tuple[dict[str, str], str, list[str]]:
    qml_dir = root / MODULE_DIR
    sources: dict[str, str] = {}
    problems: list[str] = []
    if not qml_dir.is_dir():
        problems.append(f"{MODULE_DIR} is not a directory")
    else:
        for path in sorted(qml_dir.glob("*.qml")):
            try:
                sources[path.name] = path.read_text(encoding="utf-8")
            except (OSError, UnicodeDecodeError) as exc:
                problems.append(
                    f"{path.name}: unreadable QML source ({type(exc).__name__})"
                )
    try:
        qmldir_text = (qml_dir / "qmldir").read_text(encoding="utf-8")
    except (OSError, UnicodeDecodeError) as exc:
        qmldir_text = ""
        problems.append(f"qmldir unreadable ({type(exc).__name__})")
    return sources, qmldir_text, problems


def self_test_registry(report: Report) -> None:
    base_sources = {
        "Alpha.qml": "import QtQuick\nimport Hics.Files 1.0\nItem {}\n",
        "Beta.qml": (
            "pragma Singleton\nimport Hics.Files 1.0 as Files\nQtObject {}\n"
        ),
    }
    base_qmldir = "Alpha 1.0 Alpha.qml\nsingleton Beta 1.0 Beta.qml\n"
    good = analyze_module(base_sources, base_qmldir)
    missing = analyze_module(base_sources, "Alpha 1.0 Alpha.qml\n")
    duplicate = analyze_module(
        base_sources,
        "Alpha 1.0 Alpha.qml\nAlpha 1.0 Alpha.qml\nBeta 1.0 Beta.qml\n",
    )
    bad_version = analyze_module(
        base_sources, "Alpha 1.0 Alpha.qml\nBeta 1.1 Beta.qml\n",
    )
    mismatch = analyze_module(
        base_sources, "Alpha 1.0 Beta.qml\nBeta 1.0 Alpha.qml\n",
    )
    malformed = analyze_module(base_sources, base_qmldir + "not a declaration\n")
    extra = analyze_module(
        {"Alpha.qml": base_sources["Alpha.qml"]},
        "Alpha 1.0 Alpha.qml\nGhost 1.0 Ghost.qml\n",
    )
    ok = (
        all_clear(good)
        and any("Beta.qml" in item for item in missing.missing_from_qmldir)
        and bool(duplicate.duplicate_names)
        and bool(duplicate.duplicate_files)
        and bool(bad_version.wrong_declaration_versions)
        and bool(mismatch.mismatched_names)
        and bool(malformed.parse_problems)
        and any("Ghost.qml" in item for item in extra.missing_on_disk)
    )
    report.check(
        "SELF-TEST", "registry-oracle-negative-controls", ok,
        "a complete two-file qmldir fixture passes; omitting a file, repeating "
        "a name/file, using 1.1, mismatching a type/file name, malformed text "
        "and registering a missing file are each rejected",
        f"good={all_clear(good)} missing={missing.missing_from_qmldir} "
        f"duplicate_names={duplicate.duplicate_names} "
        f"duplicate_files={duplicate.duplicate_files} "
        f"bad_version={bad_version.wrong_declaration_versions} "
        f"mismatch={mismatch.mismatched_names} "
        f"malformed={malformed.parse_problems} "
        f"extra={extra.missing_on_disk}",
    )


def self_test_imports(report: Report) -> None:
    registry = "Alpha 1.0 Alpha.qml\n"
    good = analyze_module(
        {
            "Alpha.qml": (
                "// import Hics.Files 2.0\nimport QtQuick\n"
                "    import Hics.Files 1.0 as Files\nItem {}\n"
            )
        },
        registry,
    )
    no_import = analyze_module(
        {"Alpha.qml": "import QtQuick\nItem {}\n"}, registry,
    )
    wrong_version = analyze_module(
        {"Alpha.qml": "import Hics.Files 2.0\nItem {}\n"}, registry,
    )
    unversioned = analyze_module(
        {"Alpha.qml": "import Hics.Files\nItem {}\n"}, registry,
    )
    mixed = analyze_module(
        {
            "Alpha.qml": (
                "import Hics.Files 1.0\nimport Hics.Files 1.1\nItem {}\n"
            )
        },
        registry,
    )
    fake_lines = analyze_module(
        {
            "Alpha.qml": (
                "// import Hics.Files 9.9\nimport QtQuick\n"
                'Item { property string note: "import Hics.Files 2.0" }\n'
            )
        },
        registry,
    )
    ok = (
        all_clear(good)
        and any("no Hics.Files import" in item for item in no_import.import_problems)
        and bool(wrong_version.import_problems)
        and bool(unversioned.import_problems)
        and bool(mixed.import_problems)
        and any("no Hics.Files import" in item for item in fake_lines.import_problems)
    )
    report.check(
        "SELF-TEST", "import-version-negative-controls", ok,
        "an indented, aliased import Hics.Files 1.0 passes and a commented 2.0 "
        "import is ignored; a missing import, a 2.0 import, an unversioned "
        "import, a mixed 1.0/1.1 pair and fake imports in comments or strings "
        "are rejected",
        f"good={good.import_problems} no_import={no_import.import_problems} "
        f"wrong={wrong_version.import_problems} "
        f"unversioned={unversioned.import_problems} "
        f"mixed={mixed.import_problems} fake={fake_lines.import_problems}",
    )


def self_test_contracts(report: Report, contracts, load_problem: str | None) -> None:
    if contracts is None:
        report.check(
            "SELF-TEST", "qml-contracts-negative-control", False,
            "",
            f"qml_contracts unavailable: {load_problem}",
        )
        return
    names = (
        "Hics.Files 1.0 Alpha qml",
        "Hics.Files 1.0 Beta qml",
    )
    removed = contracts.check_exports(names[:1], names)
    kept = contracts.check_exports(names, names)
    ok = bool(removed) and not kept and any("Beta" in item for item in removed)
    report.check(
        "SELF-TEST", "qml-contracts-negative-control", ok,
        "the real qml_contracts.check_exports reports a removed v1 export and "
        "accepts the unchanged export set",
        f"removed={removed} kept={kept}",
    )


def run(root: Path, report: Report, run_self_test: bool) -> None:
    sources, qmldir_text, read_problems = read_module(root)
    analysis = analyze_module(sources, qmldir_text)

    registration_problems = (
        read_problems
        + analysis.parse_problems
        + analysis.missing_from_qmldir
        + analysis.missing_on_disk
        + analysis.mismatched_names
        + analysis.duplicate_files
    )
    report.check(
        "REQ-ENG-069", "all-qml-files-registered",
        bool(sources) and not registration_problems,
        f"all {len(sources)} QML files under {MODULE_DIR} have one matching "
        f"declaration in qmldir ({len(analysis.declarations)} type declarations); "
        f"every declared file exists, type name matches filename, and no file is "
        f"registered twice",
        "; ".join(registration_problems[:12]) or "no QML files found",
    )

    report.check(
        "REQ-ENG-069", "no-duplicate-type-names",
        bool(analysis.declarations) and not analysis.duplicate_names,
        f"{len(analysis.declarations)} qmldir declarations use unique QML type "
        f"names",
        "; ".join(analysis.duplicate_names[:12]) or "qmldir has no declarations",
    )

    version_problems = (
        read_problems
        + analysis.parse_problems
        + analysis.wrong_declaration_versions
    )
    report.check(
        "REQ-ENG-069", "qmldir-only-version-1.0",
        bool(analysis.declarations) and not version_problems,
        f"all {len(analysis.declarations)} qmldir type declarations register "
        f"module version {MODULE_VERSION}",
        "; ".join(version_problems[:12]) or "qmldir has no declarations",
    )

    import_problems = read_problems + analysis.import_problems
    report.check(
        "REQ-ENG-069", "qml-files-import-hics-files-1.0",
        bool(sources) and not import_problems,
        f"all {len(sources)} QML files import Hics.Files {MODULE_VERSION} and "
        f"no file imports any other Hics.Files version",
        "; ".join(import_problems[:12]) or "no QML files found",
    )

    contracts, load_problem = load_contracts(root)
    contract_problems: list[str] = []
    if contracts is None:
        contract_problems.append(load_problem or "qml_contracts unavailable")
    else:
        try:
            problems = contracts.audit()
        except Exception as exc:  # an audit crash is a failed gate, not a skip
            contract_problems.append(
                f"qml_contracts.audit() raised {type(exc).__name__}: {exc}"
            )
        else:
            contract_problems.extend(
                f"qml_contracts.audit(): {problem}" for problem in problems
            )
    report.check(
        "REQ-ENG-069", "qml-contracts-passes",
        not contract_problems,
        "scripts/qml_contracts.py::audit() passes: every QML file is bundled "
        "with a matching qmldir type/singleton declaration, the module and "
        "native registrations are complete, v1 exports are preserved, QML I/O "
        "rules hold and model publication checks pass",
        "; ".join(contract_problems[:12]),
    )

    if run_self_test:
        self_test_registry(report)
        self_test_imports(report)
        self_test_contracts(report, contracts, load_problem)


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--root", type=Path,
        default=Path(__file__).resolve().parents[2],
    )
    parser.add_argument("--skip-self-test", action="store_true")
    args = parser.parse_args(argv)
    root = args.root.resolve()
    if not (root / MODULE_DIR).is_dir():
        print(f"not a hics-files checkout: {root}", file=sys.stderr)
        return 2
    report = Report()
    run(root, report, not args.skip_self_test)
    return report.emit()


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
