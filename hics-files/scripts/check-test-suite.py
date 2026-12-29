#!/usr/bin/env python3
"""Audit the test suite against the T0 rules in docs/spec/22-testing-qa.md.

The specification makes several claims about the fast test level that are properties of
the *suite*, not of the product: it must run without root, without a network, without a
display, without writing outside the temporary directory, and inside a time budget. Those
rules rot silently — someone adds a `sleep`, someone opens a socket, and nobody notices
until CI is slow or flaky.

This script checks what can be checked by reading the sources, and reports what it cannot
check rather than assuming it holds.

Exit status is 0 when every automated check passes.
"""
from __future__ import annotations

import ast
import pathlib
import re
import subprocess
import sys
import time
import tomllib
import os
import quality_health
import qml_contracts

from test_level import outer_test_summaries, parse_test_results, summarize

ROOT = pathlib.Path(__file__).resolve().parent.parent
CRATES = ROOT / "crates"

# REQ-TEST-008: the fast level must contain no sleeps or real timers.
SLEEP_PATTERN = re.compile(r"(?:std::)?thread::sleep|(?<!time::)sleep\(")
# A `sleep_until` against a deadline is a waiting primitive of the scheduler under test,
# not a fixed delay; it is counted separately and reported.
DEADLINE_PATTERN = re.compile(r"sleep_until")


def rust_files() -> list[pathlib.Path]:
    return sorted(CRATES.rglob("*.rs"))


def is_test_code(path: pathlib.Path, text: str) -> bool:
    """Whether a file holds test code, judged by its location or its contents."""
    if "tests" in path.parts or path.name == "tests.rs":
        return True
    return "#[cfg(test)]" in text or "#[test]" in text or "#[tokio::test]" in text


def strip_comments(text: str) -> str:
    """Remove comment lines so a commented-out example does not count."""
    return "\n".join(line for line in text.splitlines() if not line.strip().startswith("//"))


def check_vfs_contracts():
    """Freeze the legacy surface. Every extension needs an executable C-NN contract."""
    source = (CRATES / "hics-fm-vfs/src/lib.rs").read_text()
    tests = (CRATES / "hics-fm-vfs/tests/contracts.rs").read_text()
    return vfs_contract_problems(source, tests)


def vfs_contract_problems(source, tests):
    trait = re.search(r"pub trait VfsBackend\b[^{}]*\{(.*?)^}", strip_comments(source), re.M | re.S)
    if not trait:
        return ["cannot locate VfsBackend"]
    legacy = set("""watcher observe sync_directory check_tree_destination copy_file rename
                    mkdir copy_symlink set_directory_metadata hard_link mkdir_checked
                    create_file_checked set_mode""".split())
    methods = set(re.findall(r"\bfn\s+(\w+)", trait[1]))
    cases = re.findall(r"#\[(?:tokio::)?test\]\s+(?:async\s+)?fn c[0-9]{2}_\w+.*?^}",
                       strip_comments(tests), re.M | re.S)
    return [f"VfsBackend::{name} needs a C-NN test in tests/contracts.rs"
            for name in sorted(methods - legacy)
            if not any(re.search(rf"\.\s*{name}\s*\(", case) for case in cases)]


def check_integration_waits():
    problems = []
    for path in CRATES.glob("*/tests/**/*.rs"):
        if re.search(r"\bsleep\s*\(", strip_comments(path.read_text())):
            problems.append(f"{path.relative_to(ROOT)}: use channel or barrier for worker readiness")
    return problems


def check_no_sleeps() -> list[str]:
    """REQ-TEST-008: no `sleep` in test code."""
    problems: list[str] = []
    for path in rust_files():
        text = path.read_text(encoding="utf-8", errors="replace")
        if not is_test_code(path, text):
            continue
        code = strip_comments(text)
        for number, line in enumerate(code.splitlines(), 1):
            if SLEEP_PATTERN.search(line) and not DEADLINE_PATTERN.search(line):
                problems.append(f"{path.relative_to(ROOT)}:{number}: {line.strip()}")
    return problems


def loopback_fixture(path: pathlib.Path, code: str) -> set[str]:
    """T3 integration fixtures may connect only to their own ephemeral listener."""
    if path.parent.parent.parent != CRATES or path.parent.name != "tests":
        return set()
    lines = [line.strip() for line in code.splitlines()]
    bind = 'let listener = TcpListener::bind(("127.0.0.1", 0))?;'
    connect = 'let stream = TcpStream::connect_timeout(&listener.local_addr()?, timeout)?;'
    if lines.count(bind) != 1 or lines.count(connect) != 1:
        return set()
    start, end = lines.index(bind), lines.index(connect)
    if start >= end or any("listener" in line for line in lines[start+1:end]):
        return set()
    return {bind, connect, "net::{TcpListener, TcpStream},"}


def check_no_network() -> list[str]:
    """REQ-TEST-001: no network in the fast level."""
    problems: list[str] = []
    patterns = ("TcpListener", "TcpStream", "UdpSocket", "reqwest::", "http://", "https://")
    for path in rust_files():
        text = path.read_text(encoding="utf-8", errors="replace")
        if not is_test_code(path, text):
            continue
        code = strip_comments(text)
        loopback = loopback_fixture(path, code)
        for number, line in enumerate(code.splitlines(), 1):
            if line.strip() in loopback:
                continue
            for pattern in patterns:
                if pattern in ("http://", "https://") and re.fullmatch(
                    r'\s*"https?://[^"\s]+",?\s*// audit: URI parser fixture, never dereferenced', line
                ):
                    continue
                if pattern in line:
                    problems.append(f"{path.relative_to(ROOT)}:{number}: {line.strip()}")
                    break
    return problems


def check_no_display() -> list[str]:
    """REQ-TEST-001: no display required by the fast level."""
    problems: list[str] = []
    for path in rust_files():
        text = path.read_text(encoding="utf-8", errors="replace")
        if not is_test_code(path, text):
            continue
        for number, line in enumerate(strip_comments(text).splitlines(), 1):
            if re.search(r"\bDISPLAY\b|\bWAYLAND_DISPLAY\b", line):
                problems.append(f"{path.relative_to(ROOT)}:{number}: {line.strip()}")
    return problems


def check_no_root() -> list[str]:
    """REQ-TEST-001: no test may require root."""
    problems: list[str] = []
    for path in rust_files():
        text = path.read_text(encoding="utf-8", errors="replace")
        if not is_test_code(path, text):
            continue
        for number, line in enumerate(strip_comments(text).splitlines(), 1):
            if "geteuid" in line and "> 0" in line:
                problems.append(f"{path.relative_to(ROOT)}:{number}: {line.strip()}")
    return problems


def check_skip_reporting() -> list[str]:
    """REQ-TEST-009: a skipped test must be counted, not merely printed.

    `eprintln!` hides its message unless `--nocapture` is passed, so a suite of green dots
    can contain tests that proved nothing. Every skip must go through the counter.
    """
    problems: list[str] = []
    for path in rust_files():
        text = path.read_text(encoding="utf-8", errors="replace")
        for number, line in enumerate(text.splitlines(), 1):
            if "SKIPPED" not in line or line.strip().startswith("//"):
                continue
            # The helper itself and the audit's own description are exempt.
            if path.name == "test_support.rs" or path.name == "check-test-suite.py":
                continue
            problems.append(f"{path.relative_to(ROOT)}:{number}: a raw skip message")
    return problems


def bare_assertions(text: str):
    """Report assert! calls without context, including multiline and nested predicates."""
    def mask(match):
        value = match[0]
        # Keep a token for string arguments, including a message on the next line.
        # Only a nonempty string can explain a failed assertion. Keep
        # commas inside raw byte strings and comments out of the parser.
        if value.startswith("/"):
            token = " "
        elif value.startswith(('"', 'r')) and value.split('"', 1)[-1].rsplit('"', 1)[0].strip():
            token = "§"
        else:
            token = "X"
        return token + "\n" * value.count("\n")

    code = _RUST_LITERAL.sub(mask, text)
    for call in re.finditer(r"\bassert\s*!\s*[(\[{]", code):
        depth = 1
        for token in re.compile(r"[(){}\[\],]").finditer(code, call.end()):
            char = token[0]
            if char in "([{":
                depth += 1
            elif char in ")]}":
                depth -= 1
                if not depth:
                    yield code.count("\n", 0, call.start()) + 1
                    break
            elif depth == 1 and re.compile(r"\s*§").match(code, token.end()):
                break


def ambiguous_absence(text: str):
    """Path::exists follows symlinks and maps lookup failures to false."""
    code = _RUST_LITERAL.sub(lambda m: " " + "\n" * m[0].count("\n"), text)
    # Match the asserted predicate, not surrounding setup or strings.
    # An arbitrary lstat failure (EACCES, EIO, ...) cannot establish absence.
    predicate = re.compile(
        r"\bassert\s*!\s*\(\s*(?:!\s*[^;\n]*?\.(?:try_)?exists\s*\(\s*\)"
        r"|matches!\s*\([^;\n]*?\.try_exists\s*\(\s*\)\s*,\s*Ok\(false\)"
        r"|[\w.:&() \t]*?\bsymlink_metadata\s*\([^;\n]*?\)\s*\.is_err\s*\(\s*\))"
    )
    for match in predicate.finditer(code):
        yield code.count("\n", 0, match.start()) + 1


def native_exit_errors(path: pathlib.Path, source: str) -> list[str]:
    """A raw Qt exit loses the call site when several probes reuse one code."""
    if path.name == "application.cpp":
        prefix, marker, source = source.partition("void SmokeProbe::check()")
        if not marker:
            return [f"{path.name}: missing SmokeProbe::check boundary"]
        offset = prefix.count("\n")
    else:
        offset = 0
    return [f"{path.name}:{offset + source.count(chr(10), 0, match.start()) + 1}: use finishSmoke"
            for match in re.finditer(r"QCoreApplication\s*::\s*exit\s*\(", source)]


def check_assertion_messages() -> list[str]:
    """Require failure context at every assert! site, including new files."""
    count = 0
    problems = []
    for path in rust_files():
        text = path.read_text(encoding="utf-8", errors="replace")
        if is_test_code(path, text):
            for line in ambiguous_absence(text):
                problems.append(f"{path}:{line}: use assert_absent! to distinguish missing entries from lookup errors")
            for line in bare_assertions(text):
                count += 1
                problems.append(f"{path.relative_to(ROOT)}:{line}: assert! needs a nonempty failure message")
    for path in (ROOT / "scripts").rglob("*.py"):
        for node in ast.walk(ast.parse(path.read_bytes(), filename=str(path))):
            if isinstance(node, ast.Assert) and (node.msg is None or isinstance(node.msg, ast.Constant)):
                count += 1
                problems.append(f"{path.name}:{node.lineno}: supply dynamic failure context or use fixture_check")
    native = CRATES / "hics-fm-qt/cpp"
    for path in [native / "application.cpp", *native.glob("smoke*.inc")]:
        problems.extend(native_exit_errors(path, path.read_text()))
    print(f"INFO REQ-TEST-006 {count} bare assertions")
    return problems


def check_contrast() -> list[str]:
    """QA-03: the palette pairs the design requirements name meet their thresholds.

    VIS-025 asks 3:1 for outlines and focus rings, VIS-026 4.5:1 for text. The
    check reads the real Theme.qml, so it follows the product.
    """
    result = subprocess.run(
        ["python3", str(ROOT / "scripts" / "check-contrast.py")],
        capture_output=True,
        text=True,
        timeout=120,
        check=False,
    )
    if result.returncode == 0:
        return []
    return [line.strip() for line in result.stdout.splitlines() if "FAIL" in line]


def check_discarded_writes() -> list[str]:
    """A `let _ =` on a fallible write hides the case where it did not happen.

    `state.tree` is a OnceLock; `let _ = state.tree.set(...)` failed silently on every
    reset after the first and the tree kept a stale snapshot. A discarded `set`/`try_*`
    result is worth a second look every time.
    """
    problems: list[str] = []
    for path in rust_files():
        for number, line in enumerate(path.read_text(encoding="utf-8", errors="replace").splitlines(), 1):
            if line.strip().startswith("//"):
                continue
            # A `set` that cannot fail is called out on the line above it; tests may
            # discard freely.
            if "tests" in path.parts:
                continue
            if "let _ =" in line and (".set(" in line or ".try_" in line):
                context = path.read_text(encoding="utf-8", errors="replace").splitlines()
                previous = context[number - 2].strip() if number >= 2 else ""
                if previous.startswith("//") and "cannot fail" in previous:
                    continue
                problems.append(f"{path.relative_to(ROOT)}:{number}: a discarded write result")
    return problems


def check_meta_types() -> list[str]:
    """REQ-META-031: the metadata types must not own a handle, a path or a `Metadata`.

    A `PathBuf` here would be a second source of truth beside the URI; a descriptor or
    `std::fs::Metadata` would keep a file open behind a value the interface copies freely.
    """
    problems: list[str] = []
    for name in ("meta.rs", "entry_meta.rs"):
        path = CRATES / "hics-fm-core" / "src" / name
        if not path.is_file():
            continue
        # Only the type definitions matter; test code below `#[cfg(test)]` builds fixtures
        # and legitimately opens files.
        body = path.read_text(encoding="utf-8").split("#[cfg(test)]")[0]
        for number, line in enumerate(body.splitlines(), 1):
            if line.strip().startswith("//"):
                continue
            for forbidden in ("std::fs::Metadata", "PathBuf", "std::path::Path", "AsRawFd", "File::"):
                # `crate::EntryType` and the doc comments are fine; only real uses count.
                if forbidden in line and "`" not in line:
                    problems.append(f"{path.relative_to(ROOT)}:{number}: {forbidden}")
    return problems


# Lexical inventory. Mask literals and comments before inspecting bridge boundaries.
_RUST_LITERAL = re.compile(
    r'//[^\n]*|/\*.*?\*/|\b(?:b|c)?r(\#*)".*?"\1|"(?:\\.|[^"\\])*"|\x27(?:\\.|[^\x27\\])\x27',
    re.S,
)
_BRIDGE = re.compile(
    r'#\[\s*(?:cxx_qt|cxx)::bridge(?:\([^]]*\))?\s*\]'
    r'\s*(?:#\[[^]]*\]\s*)*(?:pub(?:\([^)]*\))?\s+)?mod\s+\w+\s*\{'
)


def unsafe_sites(text: str) -> int:
    def keep_abi(match):
        return match[0] if match[0] in ('"C++"', '"RustQt"') else " "

    code = _RUST_LITERAL.sub(keep_abi, text)
    count = len(re.findall(r"\bunsafe\b", code))
    # Only the declaration of a generated bridge is exempt, never a handwritten
    # unsafe block inside the module. Include unit and integration test sources.
    for item in _BRIDGE.finditer(code):
        depth = 1
        for token in re.compile(r'[{}]|\bunsafe\s+extern\s+"(?:C\+\+|RustQt)"\s*(?=\{)').finditer(code, item.end()):
            if token[0] == "{":
                depth += 1
            elif token[0] == "}":
                depth -= 1
                if depth == 0:
                    break
            elif depth == 1:
                count -= 1
    return count


def source_contract(path: pathlib.Path, text: str) -> list[str]:
    """Fast lexical guards for the Rust/QML boundary, supplemented by runtime probes."""
    problems: list[str] = []
    if path.suffix == ".rs":
        if "src" in path.parts:
            for decl in re.finditer(r"(?m)^(?P<attrs>(?:#\[[^\n]*\]\n)*)pub enum \w+Error(?:Code)?\b", text):
                if "#[non_exhaustive]" not in decl["attrs"]:
                    problems.append("ENG-041 closed public error enum")
        if {"hics-fm-core", "hics-fm-vfs"}.intersection(path.parts) and "src" in path.parts:
            # Transparent forwarding and parameter-only wrappers are valid.
            for template in re.findall(r'#\s*\[\s*error\s*\(\s*"([^"]*)"', text):
                if not re.fullmatch(r'(?:\{0\}|[a-z][a-z0-9_]*\.[a-z0-9_]+(?: (?:[a-z_]+=)?\{[^{}]+\})*)', template):
                    problems.append("I18N-002 translatable error in core")
        if path.name == "mod.rs":
            problems.append("ENG-056 legacy mod.rs")
        if "src" in path.parts and len(path.parts) - path.parts.index("src") - 1 > 3:
            problems.append("ENG-057 module path deeper than three")
        code = _RUST_LITERAL.sub(" ", text)
        rules = {
            "TEST-028 test-only public function": r"#\s*\[\s*cfg\s*\(\s*test\s*\)\s*\]\s*pub\s+(?:async\s+)?fn\b",
            "ENG-014 formatter bypass": r"rustfmt\s*::\s*skip",
            "ENG-021 unchecked extraction": r"\.\s*(?:expect|unwrap)\s*\(",
            "ENG-030 leaked ownership": r"\b(?:mem::forget|Box::leak|ManuallyDrop)\b",
            "ENG-033 blocking sleep": r"\bthread\s*::\s*sleep\s*\(",
        }
        if "src" in path.parts:
            rules["ENG-022 unfinished or panicking path"] = r"\b(?:todo|unimplemented|panic)\s*!"
        if re.search(r'Command::new\(\s*"(?:/[^"]*/)?(?:ba|da|z)?sh"\s*\)', text):
            problems.append("ENG-031 shell interpreter")
    else:
        code = strip_comments(text)
        if qml_contracts.qml_io(code):
            problems.append("ENG-071 direct IO (UI-100/ARC-043)")
        rules = {
            "ENG-070 platform import": r"\bimport\s+Qt\.labs\.platform\b",
            "ENG-072 runtime evaluation": r"\b(?:Qt\.createQmlObject|eval)\s*\(",
            "ENG-078 hot logging": r"\bconsole\.(?:debug|log)\s*\(",
        }
        if path.name != "Theme.qml":
            rules["ENG-091 component color literal"] = r"""Qt\.rgba\s*\(|["']#[a-fA-F0-9]{6,8}["']"""
        if re.search(r"\brequired\s+property\b|\bmodel\b", code) and not re.search(
            r"(?m)^\s*pragma\s+ComponentBehavior:\s*Bound\s*$", code
        ):
            problems.append("ENG-077 missing Bound")
        if path.name == "FileDelegate.qml":
            if not re.search(r"\brequired\s+property\s+int\s+index\b", code):
                problems.append("UI-052 missing required index")
            rules["UI-054 per-entry behavior"] = r"\bBehavior\s+(?:on\s+\w+\s*)?\{"
            rules["UI-050 synchronous delegate creation"] = r"\b(?:createObject|createComponent|incubateObject)\s*\("
        if path.name in ("FileDelegate.qml", "GalleryView.qml"):
            for loader in re.split(r"\bLoader\s*\{", code)[1:]:
                # An asynchronous Image nested in a synchronous Loader is not enough.
                if not re.search(r"(?m)^\s*asynchronous:\s*true\b", loader.split("{", 1)[0]):
                    problems.append("ENG-087 synchronous delegate Loader")
    problems.extend(rule for rule, pattern in rules.items() if re.search(pattern, code))
    return [f"{path}: {problem}" for problem in problems]


def process_policy(path: pathlib.Path, source: str) -> list[str]:
    banned = {
        "REQ-INT-042": r"""(?:Command::new|QProcess::(?:execute|startDetached)|\.start|execl?p?)\s*\(\s*(?:QStringLiteral\(\s*)?["'](?:/[^"']*/)?mount["']""",
        "REQ-INT-126": r"(?i)\b(?:xdnd\w*|_NET_WM_\w*|xcb_\w+|XOpenDisplay|QX11\w*|X11/Xlib)\b",
        "REQ-INT-169": r"(?m)^\s*(?:import\s+(?:qs(?:\.|\s|$)|Quickshell\b)|#include\s*[<\"]quickshell/)",
        "REQ-KBD-086": r"\b(?:GlobalShortcuts|KGlobalAccel|XGrabKey|GrabAccelerator|QHotkey|global_shortcuts)\b",
        "REQ-KBD-087": r"\bApplicationShortcut\b",
        "REQ-I18N-035": r"\bsetlocale\s*\(",
        "REQ-VFS-031": r"\b(?:IORING_SETUP_SQPOLL|setup_sqpoll|io_uring_setup_sqpoll)\b",
    }
    if path.suffix == ".qml":
        banned["REQ-INT-124"] = r"\b(?:mapFromGlobal|mapToGlobal|globalPosition)\s*\(|\bScreen\.(?:virtualX|virtualY|desktopAvailableWidth|desktopAvailableHeight)\b"
    if path.name in {"FolderTree.qml", "FileView.qml", "ColumnsView.qml", "GalleryView.qml", "FileDelegate.qml"}:
        banned["REQ-SEL-017"] = r"\b(?:PrimarySelection|pastePrimary)\b"
    return [f"{path}: {rule} forbidden call or flag: {hit[0]}"
            for rule, pattern in banned.items() if (hit := re.search(pattern, source))]


def check_process_policy() -> list[str]:
    sources = [*rust_files(), *sorted((ROOT / "qml").rglob("*.qml"))]
    for suffix in ("*.cpp", "*.h", "*.inc", "*.c"):
        sources.extend(CRATES.rglob(suffix))
        sources.extend((ROOT / "native").rglob(suffix))
    return [problem for path in sources
            for problem in process_policy(path.relative_to(ROOT), path.read_text(encoding="utf-8"))]


def model_access_problems(data: str, header: str, sorting: str) -> list[str]:
    """Fail closed on new calls in the per-role read path until they are reviewed."""
    allowed = {"if", "switch", "index.isValid", "index.column", "index.row", "count",
               "m_rows.at", "QVariant::fromValue", "QString", "QString::number"}
    calls = set(re.findall(r"([a-zA-Z_][\w.:]*)\s*\(", data))
    problems = []
    if calls & {"row.name", "row.uri"}:
        # Audit the entire inline projection, including the nested leaf decoder.
        cached = header.partition("struct CachedRow {")[2].partition("QVector<CachedRow> m_rows;")
        helpers = set(re.findall(r"([a-zA-Z_][\w.:]*(?:<\w+>)?)\s*\(", cached[0]))
        reviewed = {"text", "QString::fromLatin1", "bytes.data", "name", "uri",
                    "if", "std::get_if<Leaf>", "QChar", "std::get<0>"}
        if cached[1] and helpers == reviewed:
            allowed.update({"row.name", "row.uri"})
        else:
            problems.append(f"PERF-014 review cached row decoders: {sorted(helpers ^ reviewed)}")
    if not data or "m_rows.at" not in calls or calls - allowed:
        problems.append(f"PERF-014 uncached data() call or missing row access: {sorted(calls - allowed)}")
    if not re.search(r"int\s+count\(\)\s*const\s*\{\s*return static_cast<int>\(m_rows.size\(\)\);\s*\}", header):
        problems.append("PERF-014 recheck data() count helper for FFI and IO")
    if "QSortFilterProxyModel" in sorting:
        problems.append("PERF-013 folder sorting must remain in Rust")
    return problems


def check_folder_contract() -> list[str]:
    path = CRATES / "hics-fm-qt/cpp/folder_model_shim.cpp"
    source = strip_comments(path.read_text())
    problems = []
    roles = source.partition("FolderModelShim::roleNames() const {")[2].partition("}\n")[0]
    if not re.search(r"static\s+const\s+QHash<int,\s*QByteArray>\s+roles", roles):
        problems.append("UI-003 folder roles must share a static table")
    data = source.partition("QVariant FolderModelShim::data(")[2].partition("\n}")[0]
    if not data or re.search(r"\b(?:QFile|QDir|QFileInfo|rust|stat|open|read|system|QProcess)\b", data):
        problems.append("UI-103 data() must read cached row fields only")
    header = strip_comments(path.with_suffix(".h").read_text())
    cpp = path.parent
    sorting = "\n".join(strip_comments(p.read_text()) for p in cpp.rglob("*")
                        if p.suffix in {".h", ".hpp", ".cpp", ".cc"} and p.is_file())
    problems.extend(model_access_problems(data.partition("{")[2], header, sorting))
    return problems


def diagnostic_routes(core, ui):
    keys = set(re.findall(r'"((?:rename|query)\.[a-z_0-9]+)"', core))
    return [f"I18N-002: missing Qt diagnostic {key}" for key in sorted(keys) if f'"{key}"' not in ui]


def check_source_contracts() -> list[str]:
    paths = [*rust_files(), *sorted((ROOT / "qml").rglob("*.qml"))]
    large = [f"{path.relative_to(ROOT)}: ENG-010 fixture exceeds 64 KiB"
             for base in (ROOT / "tests/fixtures", *CRATES.glob("*/tests/fixtures"))
             for path in base.rglob("*") if path.is_file() and path.stat().st_size > 65536]
    core = CRATES / "hics-fm-core/src"
    routes = diagnostic_routes(
        (core / "batch_rename.rs").read_text() + (core / "query.rs").read_text(),
        (ROOT / "qml/Hics/Files/BatchRenameDialog.qml").read_text()
        + (CRATES / "hics-fm-qt/cpp/messages.cpp").read_text(),
    )
    return large + routes + [problem for path in paths
            for problem in source_contract(path.relative_to(ROOT), path.read_text(encoding="utf-8"))]


def check_unsafe_confinement() -> list[str]:
    """REQ-ENG-006. Enforce the syscall boundary on all workspace Rust files."""
    problems = []
    for path in rust_files():
        relative = path.relative_to(CRATES)
        if relative.parts[:3] in (("hics-fm-backend-local", "src", "sys"),
                                  ("hics-fm-meta", "src", "ffi")):
            continue
        sites = unsafe_sites(path.read_text(encoding="utf-8"))
        if sites:
            problems.append(f"{relative}: {sites} unsafe sites outside permitted layers")
    return problems


def embeds_qml(text: str, suffix: str) -> bool:
    """Inspect resource paths and Rust string contents, ignoring source comments.

    This is a lexical gate, not Rust macro expansion: include_str! paths assembled
    from literals (including concat!) are checked without evaluating Rust code.
    """
    if suffix == ".qrc":
        import xml.etree.ElementTree as ET
        try:
            root = ET.fromstring(text)
        except ET.ParseError:
            return True
        return any((node.text or "").strip().endswith(".qml") or node.get("alias","").endswith(".qml")
                   for node in root.iter("file"))
    if suffix == ".qml":
        return True
    if suffix != ".rs":
        return False

    token_pattern = re.compile(
        r'//[^\n]*|/\*|r(?P<hashes>\#*)".*?"(?P=hashes)'
        r"|'(?:\\.|[^'\\])'"
        r'|"(?:\\.|[^"\\])*"|[A-Za-z_][A-Za-z_0-9]*|[^\s]', re.S)
    tokens: list[tuple[str, bool]] = []
    offset = 0
    while match := token_pattern.search(text, offset):
        token = match.group()
        offset = match.end()
        if token.startswith("//"):
            continue
        if token == "/*":
            depth = 1
            while depth and (comment := re.search(r"/\*|\*/", text[offset:])):
                depth += 1 if comment.group() == "/*" else -1
                offset += comment.end()
            if depth:
                break
            continue
        is_string = token.startswith('"') or match.group("hashes") is not None
        if is_string:
            hashes = match.group("hashes")
            token = token[2 + len(hashes):-1 - len(hashes)] if hashes is not None else token[1:-1]
            # Rust escaped newlines/quotes do not change whether this is QML.
            token = token.replace('\\n', '\n').replace('\\"', '"')
            if re.search(r"(?:^|\n)\s*import\s+[A-Z][\w.]*", token) or re.search(
                    r"(?:^|\n)\s*[A-Z][\w.]*\s*\{\s*(?:\}|(?:property\s+\w+\s+)?\w+\s*:(?!#?\?\}))", token):
                return True
        tokens.append((token, is_string))
    for index, token in enumerate(tokens):
        if token != ("include_str", False) or tokens[index + 1:index + 2] != [("!", False)]:
            continue
        opening = tokens[index + 2:index + 3]
        if not opening or opening[0] not in [("(", False), ("[", False), ("{", False)]:
            continue
        depth = 1
        for value, is_string in tokens[index + 3:]:
            if is_string and value.endswith(".qml"):
                return True
            if not is_string:
                depth += (value in "([{") - (value in ")]}")
                if depth == 0:
                    break
    return False


def release_problems(lock: str, build: str) -> list[str]:
    """Release sources may be registry packages or reviewed workspace paths."""
    problems = []
    packages = tomllib.loads(lock).get("package", [])
    if not packages:
        problems.append("REQ-SEC-122: empty Cargo.lock")
    for package in packages:
        if package.get("source", "").startswith("git+"):
            problems.append(f"REQ-SEC-123/ENG-145: Git source needs explicit review: {package['name']}")
    # Match the actual Cargo invocation even inside cmake -E env.
    # Do not let a later COMMAND lend its --locked to an earlier build.
    commands = re.findall(r'(?:"\$\{CARGO_EXECUTABLE\}"|\bcargo)\s+build\b'
                          r'(.*?)(?=WORKING_DIRECTORY|\bCOMMAND\b|\)|\Z)',
                          re.sub(r"(?m)#.*$", "", build), flags=re.DOTALL)
    if not commands or any("--locked" not in command.split() for command in commands):
        problems.append("REQ-SEC-122: unlocked release build")
    return problems


def diagnostic_dependencies(manifest, shared):
    """Check Cargo names after workspace inheritance and package aliases."""
    name = manifest["package"]["name"]
    if name in {"hics-fm-app", "hics-fm-cli"}:
        return []
    problems = []
    dependencies = set()
    for block in (manifest, *manifest.get("target", {}).values()):
        for kind in ("dependencies", "build-dependencies"):
            for alias, config in block.get(kind, {}).items():
                if isinstance(config, dict) and config.get("workspace"):
                    config = shared[alias]
                package = config.get("package", alias) if isinstance(config, dict) else alias
                if package == "anyhow":
                    problems.append(f"ENG-035/036: {name} has production dependency {alias} on anyhow")
                if block is manifest and kind == "dependencies":
                    dependencies.add(package)
    if name in {"hics-fm-core", "hics-fm-vfs", "hics-fm-ops"} and "thiserror" not in dependencies:
        problems.append(f"ENG-035: {name} missing thiserror")
    return problems


def editor_paths(path, source):
    return [f"ENG-178: nonportable editor setting in {path} line {i}"
            for i, line in enumerate(source.splitlines(), 1)
            if re.search(r'(?:/(?:home|Users|mnt|media|opt|var/tmp|tmp)/|[A-Za-z]:[\\/]+Users[\\/])', line)]


def check_workspace_rules() -> list[str]:
    """REQ-ENG-004/005/007/008/011, checked mechanically.

    The lock file is committed, every crate uses edition 2024 through the shared workspace
    package, no QML is embedded from `crates/`, and the file-size rule is reported because
    `model.rs` currently exceeds it.
    """
    problems: list[str] = []
    lock = ROOT / "Cargo.lock"
    if not lock.is_file():
        problems.append("REQ-ENG-004: missing Cargo.lock")
    else:
        problems.extend(release_problems(lock.read_text(), (ROOT / "CMakeLists.txt").read_text()))
        if "--ci" in sys.argv and subprocess.run(
            ["git", "ls-files", "--error-unmatch", "--", "Cargo.lock"], cwd=ROOT, capture_output=True
        ).returncode:
            problems.append("REQ-SEC-122: Cargo.lock not tracked by Git")
    workspace = (ROOT / "Cargo.toml").read_text()
    metadata = subprocess.run(["bash", "scripts/check-workspace.sh"], cwd=ROOT, capture_output=True, text=True)
    if metadata.returncode:
        problems.append(f"REQ-ENG-005: {metadata.stderr.strip()}")
    if 'edition = "2024"' not in workspace:
        problems.append("REQ-ENG-005: the workspace edition is not 2024")
    for location in (ROOT, ROOT.parent):
        for config in (location / ".editorconfig", *location.glob(".vscode/*.json"),
                       *location.glob(".idea/**/*.xml"), *location.glob(".zed/*.json")):
            if config.is_file():
                problems.extend(editor_paths(config, config.read_text()))
    shared = tomllib.loads(workspace)["workspace"]["dependencies"]
    for manifest in sorted(CRATES.glob("*/Cargo.toml")):
        text = manifest.read_text()
        problems.extend(diagnostic_dependencies(tomllib.loads(text), shared))
        if "edition.workspace = true" not in text:
            problems.append(f"REQ-ENG-005: {manifest.parent.name} does not inherit the edition")
    # REQ-ENG-007: no QML inside crates as a string, include_str! or qrc.
    for path in CRATES.rglob("*"):
        if path.suffix in (".rs", ".qrc", ".qml") and path.is_file():
            text = path.read_text(errors="replace")
            if embeds_qml(text, path.suffix):
                problems.append(f"REQ-ENG-007: {path.relative_to(ROOT)} embeds QML")
    # REQ-ENG-011: `fuzz/` must be excluded from the workspace when it exists.
    if (ROOT / "fuzz").is_dir() and "fuzz" not in workspace.split("[workspace]")[-1][:400]:
        problems.append("REQ-ENG-011: fuzz/ exists but is not excluded from the workspace")
    return problems


def check_file_sizes() -> list[str]:
    """REQ-ENG-008: a file over 1500 lines is a review defect; over 1000 should be split."""
    problems: list[str] = []
    for path in rust_files():
        lines = sum(1 for _ in path.open(encoding="utf-8", errors="replace"))
        if lines > 1500:
            problems.append(f"{path.relative_to(ROOT)}: {lines} lines")
    return problems


def check_probe_registry() -> list[str]:
    """Every probe flag the app reads must be documented, and each needs its own name.

    A probe that shares a name with another silently runs the wrong flow — which happened
    with HICS_FM_SMOKE_FOCUS, whose address-bar test was being skipped because a later probe
    reused the name.
    """
    problems: list[str] = []
    app = (CRATES / "hics-fm-qt" / "cpp" / "application.cpp").read_text()
    # A probe legitimately reads its flag more than once (one guard per stage), so the
    # question is not "how many reads" but "do two *different* probes claim one name".
    # Each guard names its stage counter; a collision shows up as one flag paired with two
    # different counters.
    # The stage counter may be on the guard's own line or the next one, so a window is
    # scanned rather than a single line.
    guards = []
    lines = app.splitlines()
    for index, line in enumerate(lines):
        match = re.search(r'qEnvironmentVariable(?:IsSet|IntValue)\("HICS_FM_SMOKE_([A-Z_]+)"', line)
        if not match:
            continue
        window = "\n".join(lines[index : index + 3])
        # Only a stage counter identifies a probe; a guard may also mention a model
        # property or a shared flag, which says nothing about which probe it belongs to.
        member = re.search(r'(m_[a-zA-Z]*(?:Stage|Ready|Checked))', window)
        if member:
            guards.append((match.group(1), member.group(1)))
    by_flag: dict[str, set[str]] = {}
    for flag, member in guards:
        by_flag.setdefault(flag, set()).add(member)
    # Several flags deliberately drive more than one sub-flow (`NAV` covers navigation and
    # backspace), so a collision is reported rather than failed: the reader decides whether
    # it is a sub-flow or a mistake, and the HICS_FM_SMOKE_FOCUS case was the latter.
    for flag, members in sorted(by_flag.items()):
        if len(members) > 1:
            problems.append(f"{flag}: {sorted(members)}")
    return problems


def check_probe_name_comparisons() -> list[str]:
    """REQ-I18N-025: a probe must strip the bidi isolates before comparing a row name.

    Displayed names are wrapped in FSI (U+2068) and PDI (U+2069) so their digits cannot
    jump in a right-to-left layout. A probe that compares the raw role against a plain
    literal therefore never matches — it failed SORT and REFRESH for several rounds while
    looking like a product defect.
    """
    app = (CRATES / "hics-fm-qt" / "cpp" / "application.cpp").read_text()
    problems: list[str] = []
    for number, line in enumerate(app.splitlines(), 1):
        # A name role read and compared on one line must have the isolates removed in the
        # same expression; `plain(...)` and a helper that removes them both count.
        if 'nameRole' not in line and 'roleNames().key("name")' not in line:
            continue
        if '"' not in line:
            continue
        if '0x2068' in line or 'remove(' in line or 'plain(' in line:
            continue
        if '!=' in line or '==' in line:
            # A few probes deliberately compare raw byte names, which carry no isolates.
            if 'raw-' in line or 'line\\nbreak' in line:
                continue
            problems.append(
                f"crates/hics-fm-qt/cpp/application.cpp:{number}: name compared raw"
            )
    return problems


def check_fixtures_generated() -> list[str]:
    """REQ-TEST-007: no test fixture larger than 64 KiB stored in the repository."""
    problems: list[str] = []
    for path in ROOT.rglob("*"):
        if not path.is_file() or ".git" in path.parts or "target" in path.parts:
            continue
        if "fixtures" not in path.parts and "testdata" not in path.parts:
            continue
        if path.stat().st_size > 64 * 1024:
            problems.append(f"{path.relative_to(ROOT)}: {path.stat().st_size} bytes")
    return problems


def check_single_command() -> list[str]:
    """REQ-TEST-003: every level runs with one command; the workspace level is `cargo test`."""
    problems: list[str] = []
    if not (ROOT / "Cargo.toml").is_file():
        problems.append("no workspace Cargo.toml: the Rust level has no single entry point")
    scripts = [p.name for p in (ROOT / "scripts").glob("*.py")]
    missing = [name for name in ("gui-smoke.py", "check-requirements.py", "test_level.py") if name not in scripts]
    problems.extend(f"missing script: {name}" for name in missing)
    return problems


# Disk-backed CI skips. An unrelated skip cannot replace a known missing fixture.
CI_SKIPS = frozenset({
    "a_copy_into_a_nearly_full_filesystem_still_finishes",
    "an_absent_btime_is_absent_not_zero",
    "a_tree_from_a_trashless_mount_is_copied_but_source_retained",
    "thumbnails::tests::space::a_real_full_disk_yields_no_space",
})


def unexpected_skips(log: str, count: int) -> str:
    names = set()
    parts = re.split(r"^---- (.+?) stdout ----$", log, flags=re.MULTILINE)
    for name, output in zip(parts[1::2], parts[2::2], strict=True):
        if re.search(r"^SKIPPED (?!a_skip_is_counted:)", output, re.MULTILINE):
            names.add(name)
    if count > len(CI_SKIPS) or count != len(names) or not names <= CI_SKIPS:
        return f"skipped={count}, baseline={len(CI_SKIPS)}, unexpected={sorted(names - CI_SKIPS)}"
    return ""


def failure_excerpt(log: str) -> str:
    """Preserve early failures even when later test output fills the log tail."""
    if len(log) <= 2000:
        return log
    blocks = []
    section = False
    current = None
    headers = re.compile(r"(?m)^(?:failures:|successes:|test result:.*|---- [^\n]+ stdout ----)$")
    panic = re.compile(r"(?m)^(?:thread [^\n]*? panicked at |Error: )")
    def append_block(header, end):
        start = header.end()
        # A verbose fixture can fill the prefix before the panic. Keep
        # the initial context and the failure within a single block budget.
        detail = log[start:min(start + 4096, end)]
        if end - start > 4096:
            failure = panic.search(log, start, end)
            if failure and failure.start() > start + 768:
                detail = detail[:768] + "\n…\n" + log[failure.start():min(failure.start() + 3324, end)]
        blocks.append(header[0] + detail.rstrip())

    for marker in headers.finditer(log):
        if current is not None:
            append_block(current, marker.start())
            current = None
            if len(blocks) == 12:
                break
        if marker[0].startswith("---- "):
            if section and marker.start() < len(log) - 2000:
                current = marker
        else:
            section = marker[0] == "failures:"
    if current is not None:
        append_block(current, len(log))
    return "\n".join(blocks + [log[-2000:]])


def report_slow_suites(stdout: str, stderr: str) -> None:
    """Pair serial Cargo targets with libtest times. Never alter the wall-time gate."""
    targets = []
    for line in stderr.splitlines():
        match = re.fullmatch(r"\s*Running .+ \((?:.*/)?([\w-]+)\)", line)
        if match:
            targets.append(match[1])
        elif match := re.fullmatch(r"\s*Doc-tests ([\w-]+)", line):
            targets.append("doc-" + match[1])
    # libtest emits long-running warnings before the captured output sections.
    # Do not echo arbitrary payloads or associate a warning with a guessed target.
    depth = 0
    progress = False
    for line in stdout.splitlines():
        if re.search(r"\brunning \d+ tests?\s*$", line):
            depth += 1
            progress = depth == 1
        elif line.startswith("test result: "):
            depth -= 1
            progress = False
        elif line in ("successes:", "failures:"):
            progress = False
        elif progress and (warning := re.fullmatch(
                r"test ([\w:]+) has been running for over (\d+) seconds", line)):
            print(f"INFO libtest over {warning[2]} s {warning[1]}")
    # Watchdog children print their own durations inside the parent summary.
    times = []
    for line, _ in outer_test_summaries(stdout):
        match = re.search(r"; finished in (\d+\.\d+)s$", line)
        if match:
            times.append(match[1])
    if not targets or len(times) != len(targets):
        print(f"INFO libtest ambiguous target count: {len(targets)} names, {len(times)} durations")
        # A custom harness may omit the summary. Never shift later times
        # onto the wrong target or print captured test payloads.
        for seconds in sorted(map(float, times), reverse=True)[:5]:
            print(f"INFO libtest {seconds:.2f} s (unattributed)")
        return
    ranked = sorted(zip(map(float, times), targets), reverse=True)
    for seconds, name in ranked[:5]:
        print(f"INFO libtest {seconds:.2f} s {name}")


def measure_suite() -> tuple[int, float] | None:
    """Measure prebuild separately; retain all cargo-test wall time in the budget."""
    if "--ci" in sys.argv:
        quality_health.first_attempt(os.environ)
    command = ["cargo", "test", "--workspace", "--locked", "--offline"]
    started = time.monotonic()
    build = subprocess.run(
        [*command, "--no-run", "--quiet"], cwd=ROOT, capture_output=True,
        text=True, timeout=1800, check=False,
    )
    print(f"INFO REQ-TEST-002 prebuild wall time {time.monotonic() - started:.1f} s")
    if build.returncode:
        print(f"FAIL REQ-TEST-002 prebuild rc={build.returncode}: {build.stderr[-2000:]}")
        return None
    started = time.monotonic()
    result = subprocess.run(
        [*command, "--", "--show-output"], cwd=ROOT, capture_output=True,
        text=True, timeout=1200, check=False,
    )
    elapsed = time.monotonic() - started
    print(f"INFO REQ-TEST-002 cargo test wall time {elapsed:.1f} s (includes any rebuild)")
    if result.returncode:
        print(f"FAIL REQ-TEST-002 cargo test rc={result.returncode}: {result.stderr[-2000:]}")
        print(failure_excerpt(result.stdout))
        return None
    try:
        quality_health.gate(result.stdout, quality_health.roster())
        passed, skipped, failed = summarize(result.stdout)
    except ValueError as error:
        print(f"FAIL REQ-TEST-002 {error}")
        print("--- raw cargo stdout for parser diagnosis ---")
        print(result.stdout)
        print("--- raw cargo stderr for parser diagnosis ---")
        print(result.stderr)
        return None
    report_slow_suites(result.stdout, result.stderr)
    print(f"INFO workspace passed={passed} skipped={skipped} failed={failed}")
    if "--ci" in sys.argv and (reason := unexpected_skips(result.stdout, skipped)):
        print(f"FAIL REQ-TEST-032 {reason}")
        return None
    if failed or passed == 0:
        print(f"FAIL REQ-TEST-002 passed={passed}, failed={failed}")
        return None
    return passed, elapsed


def discarded_deliveries(source: str) -> list[int]:
    """Catch the historical silent Qt result discard, including inside select!."""
    pattern = r"(?m)^[ \t]*let\s+_\w*\s*=\s*[a-zA-Z_]\w*\s*\.\s*queue\s*\("
    return [source.count("\n", 0, m.start()) + 1 for m in re.finditer(pattern, source)]


def check_ui_dispatch() -> list[str]:
    """Every queued Rust callback must check affinity before touching QML."""
    failures = []
    checked = 0
    for path in (CRATES / "hics-fm-qt/src").rglob("*.rs"):
        source = path.read_text()
        for line in discarded_deliveries(source):
            failures.append(f"{path}:{line}: REQ-ENG-032 discarded Qt delivery result")
        for call in re.finditer(r"\.queue\s*\(", source):
            if not re.match(r"\s*(?:move\s*)?\|[^|]*\|\s*\{\s*crate::require_gui_thread\(\);",
                            source[call.end():call.end() + 256]):
                line = source.count("\n", 0, call.start()) + 1
                failures.append(f"{path}:{line}: missing UI thread check before queued work")
            checked += 1
    if not checked:
        failures.append("No CXX-Qt queued callbacks inspected")
    return failures


def main() -> int:
    checks = [
        ("REQ-TEST-001 sleeps/network/display/root", lambda: check_no_sleeps() + check_no_network() + check_no_display() + check_no_root()),
        ("REQ-ASY-023 queued UI callback affinity", check_ui_dispatch),
        ("REQ-TEST-003 single command", check_single_command),
        ("REQ-TEST-007 generated fixtures", check_fixtures_generated),
        ("REQ-TEST-009 skips are counted", check_skip_reporting),
        ("REQ-TEST-053 VFS extensions", check_vfs_contracts),
        ("REQ-TEST-044/065 worker waits", check_integration_waits),
        ("REQ-TEST-006 assertion context", check_assertion_messages),
        ("QA-03 contrast (VIS-025/026)", check_contrast),
        ("no silently discarded writes", check_discarded_writes),
        ("REQ-META-031 no owned handles in metadata", check_meta_types),
        ("REQ-ENG-006 unsafe confined to sys/", check_unsafe_confinement),
        ("Folder model role cache", check_folder_contract),
        ("Rust and QML source contracts", check_source_contracts),
        ("QML exports and model publication", qml_contracts.audit),
        ("Keyboard scope, primary paste and process policy", check_process_policy),
        ("REQ-ENG-004/005/007/011 workspace rules", check_workspace_rules),
        ("REQ-ENG-008 file sizes", check_file_sizes),
        ("probes have distinct flags", check_probe_registry),
        ("REQ-I18N-025 probe names stripped", check_probe_name_comparisons),
    ]
    failed = False
    for name, check in checks:
        problems = check()
        if problems and name.startswith("probes have"):
            # Reported, not enforced: the debt is real and the count is the honest measure.
            print(f"INFO {name}: {problems[-1]}")
            for problem in problems[:-1]:
                print(f"  {problem}")
            continue
        if problems:
            failed = True
            print(f"FAIL {name}")
            for problem in problems:
                print(f"  {problem}")
        elif name.startswith("REQ-TEST-009"):
            print(f"INFO {name}: raw messages checked; helper counters have no automatic exit report")
        else:
            print(f"PASS {name}")
    if failed:
        return 1
    measured = measure_suite()
    if measured is None:
        print("FAIL REQ-TEST-002 the suite does not pass")
        return 1
    passed, elapsed = measured
    print(f"INFO workspace {passed} passed in {elapsed:.1f} s")
    if subprocess.run([sys.executable, "-B", "scripts/test_level.py", "0"], cwd=ROOT).returncode:
        print("FAIL REQ-TEST-002 isolated T0 gate")
        return 1
    if elapsed > 60:
        print("FAIL REQ-TEST-002 workspace exceeded its separate 60 s budget")
        return 1
    print("PASS test suite audit")
    return 0


if __name__ == "__main__":
    if sys.argv[1:] == ["--early"]:
        problems = check_file_sizes() + check_assertion_messages()
        for problem in problems:
            print(problem, file=sys.stderr)
        sys.exit(int(bool(problems)))
    sys.exit(main())