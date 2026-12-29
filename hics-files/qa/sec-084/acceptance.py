#!/usr/bin/env python3
"""Independent acceptance for the sanitized diagnostic report (REQ-SEC-084).

The oracle has two layers.

* A source audit of the real ``hics-fm-app`` and ``hics-fm-cli`` sources, the
  app build script and the feature manifests.  Comments and test functions are
  removed first.  It proves that kernel, filesystems, mounts, GPU and RSS
  fields come from the named ``/proc`` and ``/sys`` inputs, that Qt comes from
  the qmake query compiled by ``build.rs``, that backends follow the ``gvfs``
  feature, and that only card DRM vendor/device attributes enter the report.
* A runtime probe of the already-built binaries.  The binaries run with no
  display variables and with sentinel values in ``HOME``, XDG, log, cloud and
  SSH/DBUS environment variables; ``HOME`` is a real directory containing this
  file with a unique content sentinel.  The complete stdout must match host
  oracles for the allowed metadata, must contain no ``/`` and no sentinel, and
  ``--diagnose`` with an extra argument must reject it without echoing it.

No product code is imported, built or modified.  Each negative control breaks
a copy of the source in memory and requires the same oracle to reject it.

Usage:  python3 -B qa/sec-084/acceptance.py [--root DIR] [--skip-self-test]
        [--app-binary PATH] [--cli-binary PATH] [--app-gvfs on|off] [--cli-gvfs on|off]
Binaries come from the explicit flags, HICS_FM_APP_BINARY /
HICS_FM_CLI_BINARY, or the debug profile under CARGO_TARGET_DIR (target by
default). Pass release binaries explicitly. GVfs defaults to app on, CLI off.
Exit:   0 every check passed, 1 at least one FAIL/GAP, 2 bad arguments.
"""
from __future__ import annotations

import argparse
import os
import re
import shutil
import subprocess
import sys
from pathlib import Path

IDS = ("REQ-SEC-084",)

APP_MAIN = "crates/hics-fm-app/src/main.rs"
CLI_MAIN = "crates/hics-fm-cli/src/lib.rs"
APP_BUILD = "crates/hics-fm-app/build.rs"
APP_CARGO = "crates/hics-fm-app/Cargo.toml"
CLI_CARGO = "crates/hics-fm-cli/Cargo.toml"
ROOT_CARGO = "Cargo.toml"

APP_MARKER = 'if argument.as_deref() == Some(std::ffi::OsStr::new("--diagnose"))'
CLI_MARKER = 'if command == "--diagnose"'

EXPECTED_FIELD_ORDER = (
    "version",
    "kernel",
    "home",
    "filesystems",
    "mounts",
    "qt",
    "gpu",
    "backends",
    "preview isolation",
    "performance counters",
    "secrets",
    "paths",
    "file contents",
)
FIXED_FIELDS = {
    "home": "~",
    "secrets": "excluded",
    "paths": "home-relative only",
    "file contents": "excluded",
}

APP_FORMAT = (
    r"HICS Files diagnostic\n"
    r"version: {}\n"
    r"kernel: {}\n"
    r"home: ~\n"
    r"filesystems: {}\n"
    r"mounts: {}\n"
    r"qt: {}\n"
    r"gpu: {}\n"
    r"backends: {}\n"
    r"preview isolation: {}\n"
    r"performance counters: rss pages {}\n"
    r"secrets: excluded\n"
    r"paths: home-relative only\n"
    r"file contents: excluded"
)
CLI_FORMAT = APP_FORMAT.replace(r"preview isolation: {}\n", "").replace("qt: {}", "qt: not linked in CLI")

ALLOWED_ABS_PATHS = frozenset(
    {
        "/proc/sys/kernel/osrelease",
        "/proc/filesystems",
        "/proc/self/mountinfo",
        "/proc/self/statm",
        "/sys/class/drm",
    }
)

# scripts/acceptance.py builds both packages with their default features.
# A custom build must declare its expected flags separately from --diagnose.
DEFAULT_GVFS = {"app": True, "cli": False}


def backend_list(mode: str, enabled: bool) -> str:
    base = {"app": "local, archive, storage", "cli": "local, archive"}[mode]
    return base + (", gvfs" if enabled else "")


# Known values put into the child environment.  None may occur in the report.
SECRET_SENTINEL = "HICS_QA_084_SECRET_SENTINEL_4e7c2b9a"
OUTSIDE_SENTINEL = "HICS_QA_084_OUTSIDE_SENTINEL_c3a8e501"
# Present only in this file, which is the child's HOME.  The report may learn it
# only by reading user file content; it is deliberately not exported.
CONTENT_SENTINEL = "HICS_QA_084_CONTENT_SENTINEL_9b2f6d31"

SECRET_IDENT_RE = re.compile(
    r"(?i)\b(?:password|passwd|passphrase|secret|credential|credentials|"
    r"access_token|refresh_token|auth_token)\b"
)
SECRET_VALUE_RE = re.compile(
    r"(?i)\b(?:password|passwd|passphrase|secret|token|credential|api[_-]?key)"
    r"\s*[:=]"
)
RUST_STRING_RE = re.compile(r'"((?:\\.|[^"\\])*)"')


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
            f"SUMMARY sec-084: {self.passes} PASS, "
            f"{self.failures} FAIL/GAP; {len(IDS)} ids covered",
            flush=True,
        )
        return 1 if self.failures else 0


def read_text(path: Path) -> str:
    try:
        return path.read_text(encoding="utf-8")
    except (OSError, UnicodeDecodeError):
        return ""


def read_optional(path: Path) -> str | None:
    try:
        return path.read_text(encoding="utf-8")
    except (OSError, UnicodeDecodeError):
        return None


def squash(text: str) -> str:
    return re.sub(r"\s+", " ", text).strip()


def strip_comments(text: str) -> str:
    """Remove Rust line and nested block comments, preserving string literals."""
    out: list[str] = []
    i, n = 0, len(text)
    while i < n:
        if text.startswith("//", i):
            j = text.find("\n", i)
            if j < 0:
                break
            out.append("\n")
            i = j + 1
            continue
        if text.startswith("/*", i):
            depth, i = 1, i + 2
            while i < n and depth:
                if text.startswith("/*", i):
                    depth += 1
                    i += 2
                elif text.startswith("*/", i):
                    depth -= 1
                    i += 2
                else:
                    i += 1
            out.append(" ")
            continue
        c = text[i]
        if c == '"':
            out.append(c)
            i += 1
            while i < n:
                ch = text[i]
                out.append(ch)
                i += 1
                if ch == "\\" and i < n:
                    out.append(text[i])
                    i += 1
                elif ch == '"':
                    break
            continue
        if c == "'":
            if i + 1 < n and text[i + 1] == "\\" and i + 3 < n and text[i + 3] == "'":
                out.append(text[i:i + 4])
                i += 4
                continue
            if i + 2 < n and text[i + 2] == "'":
                out.append(text[i:i + 3])
                i += 3
                continue
        out.append(c)
        i += 1
    return "".join(out)


def find_matching(text: str, open_index: int, opening: str = "{",
                  closing: str = "}") -> int:
    depth = 0
    i, n = open_index, len(text)
    quote = ""
    while i < n:
        c = text[i]
        if quote:
            if c == "\\":
                i += 2
                continue
            if c == quote:
                quote = ""
            i += 1
            continue
        if c == '"':
            quote = '"'
            i += 1
            continue
        if c == "'":
            if i + 1 < n and text[i + 1] == "\\" and i + 3 < n and text[i + 3] == "'":
                i += 4
                continue
            if i + 2 < n and text[i + 2] == "'":
                i += 3
                continue
            i += 1
            continue
        if c == opening:
            depth += 1
        elif c == closing:
            depth -= 1
            if depth == 0:
                return i
        i += 1
    return -1


def strip_test_modules(text: str) -> str:
    pattern = re.compile(
        r"#\[cfg\(test\)\]\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+\w+\s*\{"
    )
    while True:
        match = pattern.search(text)
        if not match:
            break
        close = find_matching(text, match.end() - 1, "{", "}")
        if close < 0:
            break
        text = text[:match.start()] + text[close + 1:]
    return text


def strip_test_functions(text: str) -> str:
    pattern = re.compile(
        r"#\[(?:tokio::)?test(?:\s*\([^)]*\))?\]\s*"
        r"(?:async\s+)?fn\s+\w+\s*\([^)]*\)[^{;]*\{"
    )
    while True:
        match = pattern.search(text)
        if not match:
            break
        close = find_matching(text, match.end() - 1, "{", "}")
        if close < 0:
            break
        text = text[:match.start()] + text[close + 1:]
    return text


def production_rust(text: str) -> str:
    return strip_test_functions(strip_test_modules(strip_comments(text)))


def block_from_marker(text: str, marker: str) -> str:
    start = text.find(marker)
    if start < 0:
        return ""
    brace = text.find("{", start + len(marker))
    if brace < 0:
        return ""
    close = find_matching(text, brace, "{", "}")
    if close < 0:
        return ""
    return text[start:close + 1]


def diagnosis_block(raw: str, mode: str) -> str:
    marker = APP_MARKER if mode == "app" else CLI_MARKER
    return block_from_marker(production_rust(raw), marker)


def rust_string_literals(text: str) -> list[str]:
    return RUST_STRING_RE.findall(text)


def macro_arguments(text: str, name: str) -> list[str]:
    arguments: list[str] = []
    for match in re.finditer(r"\b" + re.escape(name) + r"!", text):
        opening = text.find("(", match.end())
        if opening < 0:
            continue
        close = find_matching(text, opening, "(", ")")
        if close > opening:
            arguments.append(text[opening + 1:close])
    return arguments


def strip_string_literals(text: str) -> str:
    out: list[str] = []
    i, n = 0, len(text)
    while i < n:
        if text[i] == '"':
            out.append('""')
            i += 1
            while i < n:
                if text[i] == "\\":
                    i += 2
                    continue
                if text[i] == '"':
                    i += 1
                    break
                i += 1
            continue
        if text[i] == "'":
            if i + 1 < n and text[i + 1] == "\\" and i + 3 < n and text[i + 3] == "'":
                out.append("''")
                i += 4
                continue
            if i + 2 < n and text[i + 2] == "'":
                out.append("''")
                i += 3
                continue
        out.append(text[i])
        i += 1
    return "".join(out)


def _missing_tokens(squashed: str, tokens: tuple[str, ...]) -> list[str]:
    return [token for token in tokens if squash(token) not in squashed]


# ---------------------------------------------------------------------------
# Source oracles
# ---------------------------------------------------------------------------

def diagnosis_fields_problems(mode: str, block: str) -> list[str]:
    if not block:
        return [f"{mode} --diagnose branch not found"]
    squashed = squash(block)
    problems: list[str] = []

    common = (
        'let kernel = std::fs::read_to_string("/proc/sys/kernel/osrelease")',
        '.map(|v| v.trim().to_owned())',
        '.unwrap_or_else(|_| "unavailable".to_owned());',
        'let mut filesystems: Vec<String> = std::fs::read_to_string("/proc/filesystems")',
        'line.split_whitespace().last().map(str::to_owned)',
        'filesystems.sort(); filesystems.dedup();',
        'filesystems.join(", ")',
        'let mount_count = std::fs::read_to_string("/proc/self/mountinfo")',
        '.map(|v| v.lines().count())',
        '.unwrap_or(0);',
        'let rss_pages = std::fs::read_to_string("/proc/self/statm")',
        '.and_then(|v| v.split_whitespace().nth(1).map(str::to_owned))',
        'let mut gpus: Vec<String> = std::fs::read_dir("/sys/class/drm")',
        'if !name.starts_with("card") || name.contains(\'-\') { return None; }',
        'let vendor = std::fs::read_to_string(entry.path().join("device/vendor")).ok()?;',
        'let device = std::fs::read_to_string(entry.path().join("device/device")).ok()?;',
        'Some(format!("{} {}:{}", name, vendor.trim(), device.trim()))',
        'gpus.sort();',
        'gpus.join(", ")',
        'if gpus.is_empty() { "none".to_owned() } else { gpus.join(", ") }',
        'if filesystems.is_empty() { "unavailable".to_owned() } else { filesystems.join(", ") }',
        'env!("CARGO_PKG_VERSION")',
        'io::stdout().lock()',
    )
    problems.extend(f"diagnose missing {item!r}" for item in _missing_tokens(squashed, common))

    if mode == "app":
        required = (
            'if args.next().is_some()',
            '"usage: hics-fm-app --diagnose"',
            'env!("HICS_QT_VERSION")',
        )
        expected_format = APP_FORMAT
    else:
        required = (
            'if op.next().is_some()',
            '"usage: hics-fm-cli --diagnose"',
        )
        expected_format = CLI_FORMAT
        if "HICS_QT_VERSION" in squashed:
            problems.append("CLI --diagnose references HICS_QT_VERSION")
    problems.extend(f"diagnose missing {item!r}" for item in _missing_tokens(squashed, required))

    literals = rust_string_literals(block)
    if expected_format not in literals:
        problems.append("diagnostic format literal is not the fixed allowlist layout")
    if "io::stdout().lock()" not in squashed:
        problems.append("diagnostic report is not written to stdout")
    return problems


def privacy_source_problems(mode: str, block: str) -> list[str]:
    if not block:
        return [f"{mode} --diagnose branch not found"]
    problems: list[str] = []
    squashed = squash(block)

    forbidden = (
        "std::env",
        "home_dir",
        "current_dir",
        "std::process",
        "Command::new",
        "include_str!",
        "include_bytes!",
        "option_env!",
        "File::",
        "OpenOptions",
        "read_link",
        "canonicalize",
        "std::io::Read",
        "std::fs::write",
    )
    for token in forbidden:
        if token in squashed:
            problems.append(f"diagnostic block uses forbidden runtime input {token!r}")
    if re.search(r"\benv::(?:var|vars|var_os|args|args_os)\b", squashed):
        problems.append("diagnostic block reads a runtime environment variable")

    allowed_env_macros = {"CARGO_PKG_VERSION"}
    if mode == "app":
        allowed_env_macros.add("HICS_QT_VERSION")
    for name in re.findall(r'\benv!\s*\(\s*"([^"]+)"\s*\)', squashed):
        if name not in allowed_env_macros:
            problems.append(f"diagnostic block embeds compile-time env {name!r} outside the allowlist")
    if mode == "cli" and "HICS_QT_VERSION" in squashed:
        problems.append("CLI diagnostic references an app-only Qt build value")

    abs_literals = sorted(
        {literal for literal in rust_string_literals(block) if literal.startswith("/")}
    )
    extra_paths = sorted(set(abs_literals) - ALLOWED_ABS_PATHS)
    if extra_paths:
        problems.append(
            "diagnostic reads a non-allowlisted absolute path literal: "
            + ", ".join(repr(path) for path in extra_paths[:3])
        )
    missing_paths = sorted(ALLOWED_ABS_PATHS - set(abs_literals))
    if missing_paths:
        problems.append(
            "diagnostic does not read every allowlisted system input: "
            + ", ".join(repr(path) for path in missing_paths[:3])
        )

    methods = set(re.findall(r"std::fs::([A-Za-z_][A-Za-z0-9_]*)", block))
    unexpected = sorted(methods - {"read_to_string", "read_dir"})
    if unexpected:
        problems.append(
            "diagnostic uses filesystem operation outside the read allowlist: "
            + ", ".join(sorted(unexpected))
        )
    if block.count("std::fs::read_to_string(") != 6:
        problems.append("diagnostic must read exactly the six allowlisted metadata files")
    if block.count("std::fs::read_dir(") != 1:
        problems.append("diagnostic must enumerate only /sys/class/drm")
    return problems


def qt_build_problems(raw: str) -> list[str]:
    if not raw:
        return ["hics-fm-app build.rs not found"]
    problems: list[str] = []
    clean = strip_comments(raw)
    squashed = squash(clean)
    required = (
        'std::process::Command::new("qmake6")',
        '.args(["-query", "QT_VERSION"])',
        '.filter(|out| out.status.success())',
        'String::from_utf8_lossy(&out.stdout).trim().to_owned()',
        '.filter(|value| !value.is_empty())',
        '.unwrap_or_else(|| "unknown".to_owned())',
        'println!("cargo:rustc-env=HICS_QT_VERSION={qt}")',
    )
    problems.extend(f"build.rs missing {item!r}" for item in _missing_tokens(squashed, required))
    if re.search(r'"[0-9]+\.[0-9]+(?:\.[0-9]+)?"', clean):
        problems.append("build.rs hardcodes a Qt version instead of querying qmake6")
    return problems


def backends_problems(app_block: str, cli_block: str, app_cargo: str,
                      cli_cargo: str) -> list[str]:
    problems: list[str] = []
    app_expected = (
        'let backends = if cfg!(feature = "gvfs") { '
        '"local, archive, storage, gvfs" } else { "local, archive, storage" };'
    )
    cli_expected = (
        'let backends = if cfg!(feature = "gvfs") { '
        '"local, archive, gvfs" } else { "local, archive" };'
    )
    if squash(app_expected) not in squash(app_block):
        problems.append(
            "app backends must derive local/storage/gvfs from cfg!(feature = \"gvfs\")"
        )
    if squash(cli_expected) not in squash(cli_block):
        problems.append(
            "CLI backends must derive local/gvfs from cfg!(feature = \"gvfs\")"
        )

    app_required = (
        'gvfs = ["hics-fm-qt/gvfs"]',
        'default = ["archive-rar", "native-sftp", "gvfs", "media-preview"]',
    )
    cli_required = (
        'gvfs = ["dep:hics-fm-backend-gvfs"]',
        "[dependencies.hics-fm-backend-gvfs]",
        "optional = true",
    )
    for token in app_required:
        if token not in app_cargo:
            problems.append(f"app manifest missing {token!r}")
    for token in cli_required:
        if token not in cli_cargo:
            problems.append(f"CLI manifest missing {token!r}")
    if re.search(r"^\s*default\s*=\s*\[[^\]]*gvfs", cli_cargo, re.M):
        problems.append("CLI manifest enables gvfs by default instead of opt-in")
    return problems


def sysfs_device_problems(mode: str, block: str) -> list[str]:
    if not block:
        return [f"{mode} --diagnose branch not found"]
    problems: list[str] = []
    squashed = squash(block)
    required = (
        'let mut gpus: Vec<String> = std::fs::read_dir("/sys/class/drm")',
        'if !name.starts_with("card") || name.contains(\'-\') { return None; }',
        'entry.path().join("device/vendor")',
        'entry.path().join("device/device")',
        'Some(format!("{} {}:{}", name, vendor.trim(), device.trim()))',
    )
    problems.extend(
        f"sysfs diagnostic missing {item!r}" for item in _missing_tokens(squashed, required)
    )
    joins = re.findall(r'entry\.path\(\)\.join\("([^"]+)"\)', block)
    if sorted(joins) != ["device/device", "device/vendor"]:
        problems.append(
            "DRM diagnostics reads attributes other than device/vendor and device/device"
        )
    if block.count('std::fs::read_dir("/sys/class/drm")') != 1:
        problems.append("DRM enumeration is not a single allowlisted read_dir")
    return problems


# ---------------------------------------------------------------------------
# Runtime report oracle
# ---------------------------------------------------------------------------

def parse_report(text: str, mode: str = "app") -> tuple[dict[str, str], list[str]]:
    problems: list[str] = []
    if not text:
        return {}, ["diagnostic report is empty"]
    lines = text.splitlines()
    if not lines or lines[0] != "HICS Files diagnostic":
        problems.append("diagnostic report does not start with the fixed header")
    fields: dict[str, str] = {}
    keys: list[str] = []
    for line in lines[1:]:
        if not line:
            problems.append("diagnostic report contains an empty line")
            continue
        separator = line.find(": ")
        if separator <= 0:
            problems.append("diagnostic report contains an unrecognized line")
            continue
        key = line[:separator]
        value = line[separator + 2:]
        if key in fields:
            problems.append(f"diagnostic report repeats field {key!r}")
        fields[key] = value
        keys.append(key)
    order = tuple(k for k in EXPECTED_FIELD_ORDER if mode == "app" or k != "preview isolation")
    if mode == "app" and fields.get("preview isolation") not in {
        "none", "seccomp", "landlock", "bwrap", "bwrap+seccomp", "bwrap+landlock",
        "seccomp+landlock", "bwrap+seccomp+landlock",
    }:
        problems.append("unexpected preview isolation level")
    if keys and tuple(keys) != order:
        problems.append("diagnostic report fields are outside the fixed order/allowlist")
    for key in order:
        if key not in fields:
            problems.append(f"diagnostic report is missing field {key!r}")
    return fields, problems


def exposure_problems(text: str, forbidden: tuple[str, ...], mode: str = "app") -> list[str]:
    fields, problems = parse_report(text, mode)
    problems = list(problems)
    if "/" in text:
        problems.append("diagnostic report contains a path separator")
    for token in forbidden:
        if token and token in text:
            problems.append("diagnostic report contains a forbidden runtime sentinel")
            break
    if SECRET_VALUE_RE.search(text):
        problems.append("diagnostic report contains a credential-like assignment")
    for key, expected in FIXED_FIELDS.items():
        if key in fields and fields[key] != expected:
            problems.append(f"diagnostic report changes the fixed field {key!r}")
    return problems


def report_value_problems(mode: str, fields: dict[str, str],
                          expected: dict[str, str | None],
                          mounts_before: int | None,
                          mounts_after: int | None, gvfs: bool) -> list[str]:
    problems: list[str] = []

    version = fields.get("version")
    if expected["version"] is None:
        problems.append("workspace package version could not be read from Cargo.toml")
    elif version != expected["version"]:
        problems.append("diagnostic version does not match the workspace package version")

    kernel = fields.get("kernel")
    if expected["kernel"] is not None:
        if kernel != expected["kernel"]:
            problems.append("diagnostic kernel does not match the host osrelease")
    elif kernel not in (None, "unavailable"):
        problems.append("diagnostic kernel is not an observed or unavailable value")

    filesystems = fields.get("filesystems")
    if expected["filesystems"] is not None:
        if filesystems != expected["filesystems"]:
            problems.append(
                "diagnostic filesystems does not match the host /proc/filesystems list"
            )
    elif filesystems not in (None, "unavailable"):
        problems.append("diagnostic filesystems is not an observed or unavailable value")

    gpus = fields.get("gpu")
    if expected["gpus"] is not None:
        if gpus != expected["gpus"]:
            problems.append("diagnostic GPU list does not match the host DRM devices")
    elif gpus in (None, ""):
        problems.append("diagnostic GPU field is empty")

    mounts = fields.get("mounts", "")
    if not mounts.isdigit():
        problems.append("diagnostic mounts is not a line count")
    else:
        observed = {value for value in (mounts_before, mounts_after) if value is not None}
        if observed and int(mounts) not in observed:
            problems.append("diagnostic mounts does not match the host mountinfo line count")

    qt = fields.get("qt", "")
    if mode == "cli":
        if qt != "not linked in CLI":
            problems.append("CLI diagnostic does not report that Qt is not linked")
    else:
        if not qt or qt in ("not linked in CLI", "unavailable"):
            problems.append("app diagnostic has no Qt value")
        expected_qt = expected["qt"]
        if expected_qt is not None:
            if qt != expected_qt:
                problems.append("app diagnostic Qt does not match qmake6 -query QT_VERSION")
        elif qt != "unknown" and not re.fullmatch(r"\d+(?:\.\d+)+", qt):
            problems.append("app diagnostic Qt is neither a query value nor the fallback")

    backends = fields.get("backends")
    if backends != backend_list(mode, gvfs):
        problems.append(f"{mode} diagnostic backends disagree with expected gvfs={gvfs}")

    counters = fields.get("performance counters", "")
    rss = re.fullmatch(r"rss pages (\d+)", counters)
    if not rss or int(rss.group(1)) <= 0:
        problems.append("diagnostic performance counter has no positive RSS page value")
    return problems


def mount_line_count() -> int | None:
    raw = read_optional(Path("/proc/self/mountinfo"))
    return len(raw.splitlines()) if raw is not None else None


def host_expected(root: Path) -> dict[str, str | None]:
    kernel_raw = read_optional(Path("/proc/sys/kernel/osrelease"))
    kernel = kernel_raw.strip() if kernel_raw is not None else None

    filesystems_raw = read_optional(Path("/proc/filesystems"))
    filesystems: str | None = None
    if filesystems_raw is not None:
        names = sorted(
            {
                parts[-1]
                for parts in (line.split() for line in filesystems_raw.splitlines())
                if parts
            }
        )
        filesystems = ", ".join(names) if names else "unavailable"

    drm = Path("/sys/class/drm")
    gpus: str | None = None
    try:
        entries = list(drm.iterdir())
    except OSError:
        gpus = None
    else:
        found: list[str] = []
        for entry in entries:
            name = entry.name
            if not name.startswith("card") or "-" in name:
                continue
            try:
                vendor = (entry / "device" / "vendor").read_text(encoding="utf-8")
                device = (entry / "device" / "device").read_text(encoding="utf-8")
            except (OSError, UnicodeDecodeError):
                continue
            found.append(f"{name} {vendor.strip()}:{device.strip()}")
        found.sort()
        gpus = ", ".join(found) if found else "none"

    qt: str | None = None
    qmake = shutil.which("qmake6")
    if qmake:
        try:
            completed = subprocess.run(
                [qmake, "-query", "QT_VERSION"],
                stdin=subprocess.DEVNULL,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                timeout=5,
            )
        except (OSError, subprocess.SubprocessError):
            completed = None
        if completed is not None and completed.returncode == 0:
            try:
                value = completed.stdout.decode("utf-8").strip()
            except UnicodeDecodeError:
                value = ""
            if value:
                qt = value

    return {
        "version": cargo_workspace_version(root),
        "kernel": kernel,
        "filesystems": filesystems,
        "gpus": gpus,
        "qt": qt,
    }


def cargo_workspace_version(root: Path) -> str | None:
    text = read_text(root / ROOT_CARGO)
    section = re.search(r"\[workspace\.package\]([^\[]*)", text, re.S)
    if not section:
        return None
    match = re.search(r'^\s*version\s*=\s*"([^"]+)"', section.group(1), re.M)
    return match.group(1) if match else None


def build_environment(root: Path, home: Path) -> dict[str, str]:
    env = os.environ.copy()
    env["HOME"] = str(home)
    env["XDG_CONFIG_HOME"] = str(home / ("xdg-config-" + SECRET_SENTINEL))
    env["XDG_STATE_HOME"] = f"/var/tmp/{OUTSIDE_SENTINEL}/state"
    env["XDG_CACHE_HOME"] = f"/var/tmp/{OUTSIDE_SENTINEL}/cache"
    env["TMPDIR"] = f"/var/tmp/{OUTSIDE_SENTINEL}/tmp"
    env["HICS_FM_LOG"] = SECRET_SENTINEL
    env["HICS_QA_084_SECRET"] = SECRET_SENTINEL
    env["AWS_SECRET_ACCESS_KEY"] = SECRET_SENTINEL
    env["PASSWORD"] = SECRET_SENTINEL
    env["TOKEN"] = SECRET_SENTINEL
    runtime = f"/run/user/{os.getuid()}"
    env["SSH_AUTH_SOCK"] = f"{runtime}/{SECRET_SENTINEL}"
    env["DBUS_SESSION_BUS_ADDRESS"] = f"unix:path={runtime}/{SECRET_SENTINEL}"
    env.pop("HICS_QA_084_CONTENT_SENTINEL", None)
    for name in ("WAYLAND_DISPLAY", "DISPLAY", "QT_QPA_PLATFORM"):
        env.pop(name, None)
    return env


def run_checked(command: list[str], root: Path, env: dict[str, str],
                timeout: int = 20) -> tuple[subprocess.CompletedProcess[bytes] | None, str]:
    try:
        completed = subprocess.run(
            command,
            cwd=str(root),
            env=env,
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            timeout=timeout,
        )
        return completed, ""
    except subprocess.TimeoutExpired:
        return None, "diagnostic command timed out"
    except (OSError, subprocess.SubprocessError) as exc:
        return None, f"diagnostic command could not start ({type(exc).__name__})"


def binary_problems(binary: Path, label: str) -> list[str]:
    if not binary.is_file():
        return [f"{label} diagnostics binary is missing; build it before acceptance"]
    if not os.access(binary, os.X_OK):
        return [f"{label} diagnostics binary is not executable"]
    return []


def _dedupe(items: list[str]) -> list[str]:
    seen: set[str] = set()
    result: list[str] = []
    for item in items:
        if item not in seen:
            seen.add(item)
            result.append(item)
    return result


def runtime_diagnostic_problems(binary: Path, mode: str, root: Path,
                                expected: dict[str, str | None],
                                home: Path,
                                forbidden: tuple[str, ...], gvfs: bool) -> list[str]:
    preflight = binary_problems(binary, mode)
    if preflight:
        return preflight
    env = build_environment(root, home)
    before = mount_line_count()
    completed, error = run_checked([str(binary), "--diagnose"], root, env)
    after = mount_line_count()
    if error:
        return [error]
    assert completed is not None
    problems: list[str] = []
    if completed.returncode != 0:
        problems.append(f"{mode} --diagnose exited with status {completed.returncode}")
    if completed.stderr:
        problems.append(f"{mode} --diagnose wrote to stderr on success")
    try:
        text = completed.stdout.decode("utf-8")
    except UnicodeDecodeError:
        problems.append("diagnostic stdout is not valid UTF-8")
        return _dedupe(problems)
    if problems:
        if any(token in text for token in forbidden):
            problems.append("failed diagnostic output contains a forbidden runtime sentinel")
        return _dedupe(problems)
    problems.extend(exposure_problems(text, forbidden, mode))
    fields, _ = parse_report(text, mode)
    problems.extend(report_value_problems(mode, fields, expected, before, after, gvfs))
    return _dedupe(problems)


def invalid_argument_problems(binary: Path, mode: str, root: Path,
                              home: Path) -> list[str]:
    preflight = binary_problems(binary, mode)
    if preflight:
        return preflight
    env = build_environment(root, home)
    completed, error = run_checked(
        [str(binary), "--diagnose", SECRET_SENTINEL], root, env, timeout=15
    )
    if error:
        return [error]
    assert completed is not None
    problems: list[str] = []
    if completed.returncode == 0:
        problems.append("--diagnose accepted an extra argument")
    if completed.stdout:
        problems.append("--diagnose usage error wrote diagnostic data to stdout")
    try:
        stderr = completed.stderr.decode("utf-8")
    except UnicodeDecodeError:
        stderr = ""
        problems.append("--diagnose usage error is not valid UTF-8")
    usage = f"usage: hics-fm-{mode} --diagnose"
    if usage not in stderr:
        problems.append("--diagnose usage error omits the fixed usage line")
    combined = completed.stdout + completed.stderr
    forbidden = (
        SECRET_SENTINEL,
        CONTENT_SENTINEL,
        OUTSIDE_SENTINEL,
        str(home),
        str(root),
    )
    for token in forbidden:
        if token and token.encode("utf-8") in combined:
            problems.append("--diagnose usage error echoed input or a path sentinel")
            break
    return _dedupe(problems)


# ---------------------------------------------------------------------------
# Negative controls
# ---------------------------------------------------------------------------

def synthetic_report(overrides: dict[str, str] | None = None,
                     extra: tuple[str, ...] = ()) -> str:
    values = {
        "version": "0.1.0",
        "kernel": "6.8.0",
        "home": "~",
        "filesystems": "ext4, proc",
        "mounts": "1",
        "qt": "6.12.0",
        "gpu": "none",
        "backends": "local, archive, storage, gvfs",
        "preview isolation": "seccomp+landlock",
        "performance counters": "rss pages 1",
        "secrets": "excluded",
        "paths": "home-relative only",
        "file contents": "excluded",
    }
    if overrides:
        values.update(overrides)
    lines = ["HICS Files diagnostic"]
    lines.extend(f"{key}: {values[key]}" for key in EXPECTED_FIELD_ORDER)
    lines.extend(extra)
    return "\n".join(lines) + "\n"


def self_tests(root: Path, report: Report) -> None:
    app_raw = read_text(root / APP_MAIN)
    cli_raw = read_text(root / CLI_MAIN)
    build_raw = read_text(root / APP_BUILD)
    app_cargo = read_text(root / APP_CARGO)
    cli_cargo = read_text(root / CLI_CARGO)
    app_block = diagnosis_block(app_raw, "app")
    cli_block = diagnosis_block(cli_raw, "cli")

    def negative_control(name: str, changed: bool, findings: list[str],
                         description: str) -> None:
        report.check(
            IDS[0],
            name,
            changed and bool(findings),
            f"in-memory mutation rejected: {description}",
            f"mutation applied={changed}; findings={findings[:3]}",
        )

    for name, old, new in (
        ("rss-field", ".split_whitespace().nth(1)", ".split_whitespace().nth(0)"),
        ("mount-count", "v.lines().count()", "v"),
        ("excluded-secrets", "secrets: excluded", "secrets: included"),
        ("home-redaction", "home: ~", "home: /tmp"),
        ("kernel-path", "/proc/sys/kernel/osrelease", "/home/user/kernel"),
    ):
        changed = app_block.replace(old, new)
        negative_control("negative-control-" + name, changed != app_block,
                         diagnosis_fields_problems("app", changed), f"changing {old}")
    changed = app_block.replace("device/vendor", "device/serial")
    negative_control("negative-control-sysfs-attribute", changed != app_block,
                     sysfs_device_problems("app", changed), "reading a DRM serial number")
    changed = build_raw.replace(".filter(|out| out.status.success())", "")
    negative_control("negative-control-qmake-status", changed != build_raw,
                     qt_build_problems(changed), "accepting unsuccessful qmake output")

    expected = dict(version="0.1.0", kernel="6.8.0", filesystems="ext4, proc",
                    gpus="none", qt="6.12.0")
    for mode, qt, backends in (("app", "6.12.0", "local, archive, storage, gvfs"),
                               ("cli", "not linked in CLI", "local, archive")):
        text = synthetic_report(dict(qt=qt, backends=backends))
        if mode == "cli":
            text = text.replace("preview isolation: seccomp+landlock\n", "")
        fields, errors = parse_report(text, mode)
        clean = errors + report_value_problems(mode, fields, expected, 1, 1, DEFAULT_GVFS[mode])
        for key, wrong in (("qt", "6.9.0"), ("backends", "local, archive, storage"
                                            if mode == "cli" else "local, archive")):
            findings = report_value_problems(mode, fields | {key: wrong}, expected, 1, 1, DEFAULT_GVFS[mode])
            negative_control(f"negative-control-{mode}-{key}-mismatch", not clean,
                             findings, f"invalid {mode} {key} with a valid control")

        flipped = not DEFAULT_GVFS[mode]
        other = fields | {"backends": backend_list(mode, flipped)}
        positive = report_value_problems(mode, other, expected, 1, 1, flipped)
        negative_control(f"negative-control-{mode}-gvfs", not clean and not positive,
                         report_value_problems(mode, fields, expected, 1, 1, flipped),
                         "same binary report with the opposite GVfs build expectation")

    kernel_read = 'let kernel = std::fs::read_to_string("/proc/sys/kernel/osrelease")'
    mutated = app_raw.replace(
        kernel_read,
        'let secret = std::env::var("HICS_QA_084_SECRET").unwrap_or_default();\n        '
        + kernel_read,
        1,
    )
    negative_control(
        "negative-control-diagnose-reads-runtime-env",
        mutated != app_raw,
        privacy_source_problems("app", diagnosis_block(mutated, "app")),
        "adding a runtime environment read to the app diagnostic",
    )

    mutated = app_raw.replace(
        '"/proc/sys/kernel/osrelease"', '"/etc/passwd"', 1
    )
    negative_control(
        "negative-control-diagnose-reads-outside-path",
        mutated != app_raw,
        privacy_source_problems("app", diagnosis_block(mutated, "app")),
        "replacing the allowlisted kernel path with /etc/passwd",
    )

    mutated = app_raw.replace(
        kernel_read,
        'let leaked = include_str!("/etc/passwd");\n        ' + kernel_read,
        1,
    )
    negative_control(
        "negative-control-diagnose-embeds-file-content",
        mutated != app_raw,
        privacy_source_problems("app", diagnosis_block(mutated, "app")),
        "embedding file contents with include_str! in the app diagnostic",
    )

    mutated = app_raw.replace(
        ".map(|v| v.trim().to_owned())", '.map(|_| "6.8.0".to_owned())', 1
    )
    negative_control(
        "negative-control-diagnose-hardcodes-kernel",
        mutated != app_raw,
        diagnosis_fields_problems("app", diagnosis_block(mutated, "app")),
        "replacing the observed kernel with a hardcoded version",
    )

    mutated = app_raw.replace('env!("CARGO_PKG_VERSION")', '"0.1.0"', 1)
    negative_control(
        "negative-control-diagnose-hardcodes-version",
        mutated != app_raw,
        diagnosis_fields_problems("app", diagnosis_block(mutated, "app")),
        "hardcoding the package version instead of CARGO_PKG_VERSION",
    )

    mutated = app_raw.replace(
        'env!("HICS_QT_VERSION")',
        'std::env::var("HICS_QT_VERSION").unwrap_or_default()',
        1,
    )
    negative_control(
        "negative-control-diagnose-reads-qt-from-runtime-env",
        mutated != app_raw,
        privacy_source_problems("app", diagnosis_block(mutated, "app")),
        "reading HICS_QT_VERSION from the runtime environment instead of the build value",
    )

    start = build_raw.find("let qt =")
    end = build_raw.find('println!("cargo:rustc-env=HICS_QT_VERSION={qt}")', start)
    if start >= 0 and end > start:
        mutated = build_raw[:start] + 'let qt = "6.12.0".to_owned();\n    ' + build_raw[end:]
    else:
        mutated = build_raw
    negative_control(
        "negative-control-build-hardcodes-qt",
        mutated != build_raw,
        qt_build_problems(mutated),
        "hardcoding Qt in build.rs instead of running qmake6",
    )

    cli_expression = (
        'if cfg!(feature = "gvfs") { "local, archive, gvfs" } '
        'else { "local, archive" }'
    )
    mutated = cli_raw.replace(cli_expression, '"local, archive, gvfs"', 1)
    negative_control(
        "negative-control-cli-backends-hardcoded",
        mutated != cli_raw,
        backends_problems(
            app_block, diagnosis_block(mutated, "cli"), app_cargo, cli_cargo
        ),
        "hardcoding the gvfs-enabled CLI backend list",
    )

    mutated = cli_raw.replace('cfg!(feature = "gvfs")', "true", 1)
    negative_control(
        "negative-control-cli-gvfs-feature-bypassed",
        mutated != cli_raw,
        backends_problems(
            app_block, diagnosis_block(mutated, "cli"), app_cargo, cli_cargo
        ),
        "replacing cfg!(feature = \"gvfs\") with true in the CLI",
    )

    mutated = cli_raw.replace("qt: not linked in CLI", "qt: 6.12.0", 1)
    negative_control(
        "negative-control-cli-claims-qt",
        mutated != cli_raw,
        diagnosis_fields_problems("cli", diagnosis_block(mutated, "cli")),
        "making the CLI claim a Qt version it does not link",
    )

    mutated = app_raw.replace(
        'if !name.starts_with("card") || name.contains(\'-\') {',
        'if !name.starts_with("card") {',
        1,
    )
    negative_control(
        "negative-control-drm-allows-connector-nodes",
        mutated != app_raw,
        sysfs_device_problems("app", diagnosis_block(mutated, "app")),
        "removing the '-' connector exclusion from the DRM allowlist",
    )

    forbidden = (SECRET_SENTINEL, CONTENT_SENTINEL, OUTSIDE_SENTINEL)
    clean_problems = exposure_problems(synthetic_report(), forbidden)
    exposure_cases = (
        ("secret sentinel", synthetic_report({"kernel": SECRET_SENTINEL})),
        ("content sentinel", synthetic_report({"kernel": CONTENT_SENTINEL})),
        ("path separator", synthetic_report({"kernel": "/etc/passwd"})),
        ("credential assignment", synthetic_report({"kernel": "password=hunter2"})),
        ("extra field", synthetic_report(extra=("config: hidden",))),
    )
    accepted = [
        label
        for label, text in exposure_cases
        if not exposure_problems(text, forbidden)
    ]
    report.check(
        IDS[0],
        "negative-control-report-exposure-oracle",
        not clean_problems and not accepted,
        "the runtime report oracle accepts a clean synthetic report and rejects "
        "injected secret/content sentinels, path separators, credential assignments "
        "and unknown fields",
        f"clean report problems={clean_problems[:2]}; leaks accepted={accepted}",
    )


# ---------------------------------------------------------------------------
# Entry point
# ---------------------------------------------------------------------------

def find_binary(root: Path, explicit: Path | None, env_name: str,
                name: str) -> Path:
    if explicit is not None:
        return explicit.resolve()
    from_env = os.environ.get(env_name)
    if from_env:
        return Path(from_env).resolve()
    # Never pick up an old binary from another target or profile.
    base = Path(os.environ.get("CARGO_TARGET_DIR") or "target")
    return (root / base / "debug" / name).resolve()


def run(root: Path, report: Report, app_binary: Path, cli_binary: Path,
        run_self_test: bool, gvfs: dict[str, bool]) -> None:
    app_raw = read_text(root / APP_MAIN)
    cli_raw = read_text(root / CLI_MAIN)
    app_block = diagnosis_block(app_raw, "app")
    cli_block = diagnosis_block(cli_raw, "cli")

    problems = (
        diagnosis_fields_problems("app", app_block)
        + diagnosis_fields_problems("cli", cli_block)
    )
    report.check(
        IDS[0],
        "app-and-cli-diagnose-real-fields",
        not problems,
        "Both --diagnose branches reject extra arguments with a fixed usage line; "
        "read /proc/sys/kernel/osrelease, /proc/filesystems, /proc/self/mountinfo, "
        "/proc/self/statm and /sys/class/drm card vendor/device files; derive "
        "kernel, filesystems, mount count, GPU and RSS from those inputs; use "
        "CARGO_PKG_VERSION; and write the fixed layout to stdout.",
        "; ".join(problems[:12]),
    )

    problems = qt_build_problems(read_text(root / APP_BUILD))
    report.check(
        IDS[0],
        "qt-version-from-qmake-build-query",
        not problems,
        "hics-fm-app build.rs runs qmake6 -query QT_VERSION, falls back to "
        "'unknown' when unavailable, and compiles the observed value as "
        "HICS_QT_VERSION; the app reports that value while the CLI reports "
        "'not linked in CLI'.",
        "; ".join(problems[:12]),
    )

    problems = backends_problems(
        app_block,
        cli_block,
        read_text(root / APP_CARGO),
        read_text(root / CLI_CARGO),
    )
    report.check(
        IDS[0],
        "cli-backends-follow-gvfs-feature",
        not problems,
        "Both diagnostics derive their backend list from cfg!(feature = \"gvfs\"). "
        "The app enables gvfs by default with the storage backend; the CLI wires "
        "gvfs as an optional dependency and enables it only through its explicit "
        "gvfs feature.",
        "; ".join(problems[:12]),
    )

    problems = (
        sysfs_device_problems("app", app_block)
        + sysfs_device_problems("cli", cli_block)
    )
    report.check(
        IDS[0],
        "sysfs-drm-device-allowlist",
        not problems,
        "Both diagnostics enumerate only /sys/class/drm, ignore entries without "
        "the 'card' prefix and entries containing '-' connectors, and read only "
        "each card's device/vendor and device/device attributes before emitting "
        "name plus vendor:device.",
        "; ".join(problems[:12]),
    )

    problems = (
        privacy_source_problems("app", app_block)
        + privacy_source_problems("cli", cli_block)
    )
    report.check(
        IDS[0],
        "diagnose-source-has-no-secret-path-content-inputs",
        not problems,
        "The diagnostic blocks have no runtime environment or HOME/current-dir "
        "lookup, no process or file-content reads, no extra absolute paths, no "
        "filesystem operation beyond the six metadata reads and one DRM "
        "enumeration, and no credential-like identifier in output macro arguments.",
        "; ".join(problems[:12]),
    )

    expected = host_expected(root)
    home = Path(__file__).resolve().parent
    forbidden = (
        SECRET_SENTINEL,
        CONTENT_SENTINEL,
        OUTSIDE_SENTINEL,
        str(home),
        str(root),
    )

    for mode, binary in (("app", app_binary), ("cli", cli_binary)):
        problems = binary_problems(binary, mode)
        if not problems:
            problems = runtime_diagnostic_problems(
                binary, mode, root, expected, home, forbidden, gvfs[mode]
            )
        report.check(
            IDS[0],
            f"{mode}-diagnose-runtime-sentinels-and-host-fields",
            not problems,
            f"The built {mode} binary ran --diagnose with no display variables, "
            "HOME pointing at a real directory containing this source file's "
            "content sentinel, and secret sentinel values in HOME/XDG, log, "
            "cloud and SSH/DBUS environment variables. It exited 0 with empty "
            "stderr, a fixed field layout, no '/' or forbidden sentinel, and "
            "values matching the host kernel/filesystems/mounts/GPU/Qt/version "
            "oracles where applicable plus positive RSS pages. Residual: the Qt "
            "oracle compares with qmake6 when present; syscalls are not traced.",
            "; ".join(problems[:12]),
        )

    problems = (
        invalid_argument_problems(app_binary, "app", root, home)
        + invalid_argument_problems(cli_binary, "cli", root, home)
    )
    report.check(
        IDS[0],
        "diagnose-extra-argument-rejected-without-echo",
        not problems,
        "Both binaries reject '--diagnose <sentinel>' with a non-zero status, "
        "empty stdout and the fixed usage line, without echoing the sentinel, "
        "the content marker, the home path or the checkout path.",
        "; ".join(problems[:12]),
    )

    if run_self_test:
        self_tests(root, report)


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parents[2])
    parser.add_argument("--skip-self-test", action="store_true")
    parser.add_argument("--app-binary", type=Path)
    parser.add_argument("--cli-binary", type=Path)
    for mode, default in DEFAULT_GVFS.items():
        parser.add_argument(f"--{mode}-gvfs", choices=("on", "off"),
                            default="on" if default else "off",
                            help="GVfs setting from the build command (defaults to workspace policy)")
    args = parser.parse_args(argv[1:])
    root = args.root.resolve()
    if not (root / "crates").is_dir():
        print(
            f"qa/sec-084/acceptance.py: {root} is not a hics-files checkout",
            file=sys.stderr,
        )
        return 2
    app_binary = find_binary(
        root, args.app_binary, "HICS_FM_APP_BINARY", "hics-fm-app"
    )
    cli_binary = find_binary(
        root, args.cli_binary, "HICS_FM_CLI_BINARY", "hics-fm-cli"
    )
    report = Report()
    run(root, report, app_binary, cli_binary, not args.skip_self_test,
        {"app": args.app_gvfs == "on", "cli": args.cli_gvfs == "on"})
    return report.emit()


if __name__ == "__main__":
    sys.exit(main(sys.argv))
