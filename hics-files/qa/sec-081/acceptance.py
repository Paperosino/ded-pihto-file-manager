#!/usr/bin/env python3
"""Independent acceptance for password transport and redaction (REQ-SEC-081).

The oracle reads the real Rust and Python product sources, the CLI error path,
QML, metrics code and the regressions that exercise them.  It builds nothing,
imports no product code, executes no product process and writes no files.
Comments, Rust ``#[cfg(test)]`` modules and bare test functions are removed
before production checks; Python comments and docstrings are removed before
worker checks.  Negative controls deliberately break the sources in memory and
require the same oracle functions to reject them.  ``--skip-self-test``
disables only those in-memory mutations.

Requirement (docs/spec/20-security.md, REQ-SEC-081): passwords MUST NOT be
passed through argv, environment variables or logs.  The audited product paths
are:

* remembered passwords are loaded/saved only through libsecret Secret Service
  (``auth::vault``), with Zeroizing inputs and results and no env/file fallback;
* an entered password reaches the optional SMB helper only through the child's
  stdin pipe (file descriptor 0) as one JSON line; argv is the fixed Python
  ``-I -B -c`` worker text, no password is placed in the environment, no temp
  file carries the request, and raw child stderr is not forwarded;
* the helper reads the login tuple from stdin, never from ``sys.argv`` or a
  credential environment variable, keeps credentials out of its journal scope
  and never prints them;
* secret-bearing sessions use ``SessionSecret(Zeroizing<String>)`` with a
  manual Debug implementation that writes only ``[REDACTED]``;
* production Rust does not read secret-like environment variables, the CLI
  exposes no password/token option and rejects credential-bearing argv without
  echoing it, metrics retain only scheme/op/opaque identity, and product QML
  does not log password fields.

Residual: this is a source-and-regression-test oracle.  It does not compile or
run the product, inspect a live ``/proc/<pid>/cmdline`` or ``environ``, capture
a live log sink, or perform a live Secret Service/SMB exchange.  The isolated
GUI smoke harness uses a test-only environment fixture; the direct worker
checks below use stdin and the regression tests assert the fixture is absent
from output and journal bytes.
"""
from __future__ import annotations

import argparse
import re
import sys
from pathlib import Path

IDS = ("REQ-SEC-081",)

NATIVE = "crates/hics-fm-storage/src/native.rs"
AUTH = "crates/hics-fm-storage/src/native/auth.rs"
SMB = "crates/hics-fm-storage/src/native/smb.rs"
WORKER = "crates/hics-fm-storage/src/native/smb_worker.py"
FTP = "crates/hics-fm-storage/src/native/ftp.rs"
S3 = "crates/hics-fm-storage/src/native/s3.rs"
STORAGE_CARGO = "crates/hics-fm-storage/Cargo.toml"
METRICS = "crates/hics-fm-storage/src/metrics.rs"
CLI_USAGE = "crates/hics-fm-cli/src/usage.rs"
CLI_MAIN = "crates/hics-fm-cli/src/lib.rs"
CLI_TEST = "crates/hics-fm-cli/tests/journal.rs"
PROTOCOL_FIXTURE = "scripts/protocol_fixture.py"
SFTP_ACCEPTANCE = "crates/hics-fm-storage/examples/sftp_acceptance.rs"
TAR_TEST = "scripts/test-tar.py"

SECRET_ENV_RE = re.compile(
    r"(?i)(?:password|passwd|passphrase|secret|token|credential|api[_-]?key|access[_-]?key)"
)
SECRET_IDENT_RE = re.compile(
    r"(?i)\b(?:password|passwd|passphrase|secret|credential|credentials|"
    r"access_token|refresh_token|auth_token)\b"
)
SECRET_FIELD_RE = re.compile(
    r"(?i)\b(?:password|passwd|passphrase|secret|credential|credentials)"
    r"\s*:"
)
SECRET_OPTION_RE = re.compile(
    r"^--?[A-Za-z0-9_-]*(?:password|passwd|passphrase|secret|token)"
    r"[A-Za-z0-9_-]*(?:=.*)?$",
    re.I,
)
LOG_MACRO_RE = re.compile(
    r"\b(?:format|write|writeln|println|eprintln|print|dbg|panic|todo|"
    r"unimplemented|trace|debug|info|warn|error)!\s*\("
)
WORKER_OUTPUT_RE = re.compile(
    r"\b(?:print|json\.dump|json\.dumps)\s*\(|sys\.stdout|sys\.stderr|\.write\s*\("
)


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
            f"SUMMARY sec-081: {self.passes} PASS, "
            f"{self.failures} FAIL/GAP; {len(IDS)} ids covered",
            flush=True,
        )
        return 1 if self.failures else 0


def read_text(path: Path) -> str:
    try:
        return path.read_text(encoding="utf-8")
    except (OSError, UnicodeDecodeError):
        return ""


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
        if quote == "" and c == '"':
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


def strip_python_comments(text: str) -> str:
    out_lines: list[str] = []
    for line in text.splitlines():
        out: list[str] = []
        quote = ""
        i = 0
        while i < len(line):
            c = line[i]
            if quote:
                out.append(c)
                if c == "\\" and i + 1 < len(line):
                    out.append(line[i + 1])
                    i += 2
                    continue
                if c == quote:
                    quote = ""
                i += 1
                continue
            if c in "\"'":
                quote = c
                out.append(c)
                i += 1
                continue
            if c == "#":
                break
            out.append(c)
            i += 1
        out_lines.append("".join(out))
    return "\n".join(out_lines)


def production_python(text: str) -> str:
    without_docstrings = re.sub(r'"""(?:.|\n)*?"""', '""', text)
    without_docstrings = re.sub(r"'''(?:.|\n)*?'''", "''", without_docstrings)
    return strip_python_comments(without_docstrings)


def fn_bodies(text: str, name: str) -> list[str]:
    bodies: list[str] = []
    for match in re.finditer(r"\bfn\s+" + re.escape(name) + r"\s*\(", text):
        brace = text.find("{", match.end())
        semi = text.find(";", match.end())
        if brace < 0 or (0 <= semi < brace):
            continue
        close = find_matching(text, brace, "{", "}")
        if close > brace:
            bodies.append(text[brace:close + 1])
    return bodies


def fn_body(text: str, name: str) -> str:
    return "\n".join(fn_bodies(text, name))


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


def _type_body(text: str, kind: str, name: str) -> str:
    match = re.search(
        r"\b" + re.escape(kind) + r"\s+" + re.escape(name) + r"\b[^{]*\{",
        text,
        re.S,
    )
    if not match:
        return ""
    brace = match.end() - 1
    close = find_matching(text, brace, "{", "}")
    if close < 0:
        return ""
    return squash(text[brace + 1:close])


def struct_body(text: str, name: str) -> str:
    return _type_body(text, "struct", name)


def enum_body(text: str, name: str) -> str:
    return _type_body(text, "enum", name)


def missing(text: str, tokens: tuple[str, ...]) -> list[str]:
    return [token for token in tokens if token not in text]


def test_body(raw: str, name: str, tokens: tuple[str, ...],
              problems: list[str]) -> None:
    body = squash(fn_body(strip_comments(raw), name))
    if not body:
        problems.append(f"regression test {name} not found")
        return
    problems.extend(
        f"{name} missing {token!r}" for token in missing(body, tokens)
    )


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


def macro_arguments(text: str) -> list[str]:
    arguments: list[str] = []
    for match in LOG_MACRO_RE.finditer(text):
        opening = match.end() - 1
        close = find_matching(text, opening, "(", ")")
        if close > opening:
            arguments.append(text[opening + 1:close])
    return arguments


def rust_log_problems(label: str, text: str) -> list[str]:
    problems: list[str] = []
    for args in macro_arguments(text):
        named = re.search(
            r"\{[^{}]*\b(?:password|passwd|passphrase|secret|credential|"
            r"credentials)\b[^{}]*\}",
            args,
            re.I,
        )
        plain = strip_string_literals(args)
        direct = SECRET_IDENT_RE.search(plain)
        hit = named or direct
        if hit:
            problems.append(
                f"{label}: format/log call embeds secret identifier "
                f"{hit.group(0)!r}: {squash(args)[:120]}"
            )
    return problems


def product_rust_files(root: Path) -> list[tuple[Path, str]]:
    result: list[tuple[Path, str]] = []
    crates = root / "crates"
    if not crates.is_dir():
        return result
    for path in sorted(crates.rglob("*.rs")):
        try:
            relative = path.relative_to(root)
        except ValueError:
            continue
        parts = relative.parts
        if "src" not in parts or "target" in parts or "tests" in parts:
            continue
        if "examples" in parts:
            continue
        result.append((relative, read_text(path)))
    return result


# ---------------------------------------------------------------------------
# Production checks
# ---------------------------------------------------------------------------

def libsecret_channel_problems(auth: str, native: str,
                               cargo_raw: str) -> list[str]:
    problems: list[str] = []
    if 'libsecret = "~0.7.0"' not in cargo_raw:
        problems.append("hics-fm-storage does not constrain libsecret to 0.7.x")
    if "use libsecret::{Schema, SchemaAttributeType, SchemaFlags};" not in squash(auth):
        problems.append("auth.rs does not import libsecret Schema types")

    operations = enum_body(auth, "Operation")
    if not operations:
        problems.append("auth::Operation enum not found")
    else:
        problems.extend("Operation missing " + item for item in missing(
            operations,
            ("Load", "Save(Zeroizing<String>)", "Forget"),
        ))

    vault = squash(fn_body(auth, "vault"))
    if not vault:
        problems.append("auth::vault not found")
    else:
        problems.extend("auth::vault missing " + item for item in missing(
            vault,
            (
                'Operation::Load => libsecret::password_lookup_sync(Some(&schema), '
                'attrs, Some(&cancel))',
                '.map(|s| Zeroizing::new(s.to_string()))',
                'Operation::Save(secret) =>',
                'libsecret::password_store_sync(',
                'secret.as_str(),',
                'Operation::Forget =>',
                'libsecret::password_clear_sync(Some(&schema), attrs, Some(&cancel))',
                'let stored = match op {',
                'Ok(stored)',
            ),
        ))
        for token in ("std::env", "env::var", "std::fs", "fs::", "File::",
                      "connections.toml", "config.toml", "toml"):
            if token in vault:
                problems.append(
                    f"auth::vault references {token!r}; passwords must not fall "
                    "back to environment or files"
                )

    login = squash(fn_body(native, "login_with_certificate"))
    if not login:
        problems.append("Browser::login_with_certificate not found")
    else:
        problems.extend("login_with_certificate missing " + item for item in missing(
            login,
            (
                'if remember && password.is_empty() { password = auth::vault(&url, '
                '&user, auth::Operation::Load) .await? .ok_or(crate::StorageError::NotSaved)?; }',
                'if let Some((url, user, password)) = save {',
                'if auth::vault(&url, &user, auth::Operation::Save(password)).await.is_err() {',
                'view.as_object_mut() .ok_or(crate::StorageError::Invalid)? .insert("warning".into(), json!("vault"));',
            ),
        ))
    return problems


def session_secret_problems(native: str, auth_raw: str,
                            ftp: str) -> list[str]:
    problems: list[str] = []
    if "struct SessionSecret(Zeroizing<String>);" not in squash(native):
        problems.append("SessionSecret is not a private Zeroizing<String> tuple")
    if re.search(
        r"#\[derive\([^)]*\bDebug\b[^)]*\)\]\s*(?:pub(?:\([^)]*\))?\s+)?"
        r"struct\s+SessionSecret\b",
        native,
        re.S,
    ):
        problems.append("SessionSecret derives Debug instead of redacting it")

    debug_impl = block_from_marker(native, "impl std::fmt::Debug for SessionSecret")
    if not debug_impl:
        problems.append("manual Debug implementation for SessionSecret not found")
    else:
        fmt_body = squash(fn_body(debug_impl, "fmt"))
        if 'f.write_str("[REDACTED]")' not in fmt_body:
            problems.append(
                "SessionSecret Debug fmt does not write the fixed [REDACTED] marker"
            )
        for leak in ("self.0", ".as_str()", "debug_tuple", "debug_struct",
                     "write!(", "format!"):
            if leak in fmt_body:
                problems.append(
                    f"SessionSecret Debug fmt references {leak!r}, so it may print the secret"
                )

    transport = enum_body(native, "Transport")
    if transport.count("password: SessionSecret") < 2:
        problems.append(
            "Transport Smb/Dav variants do not both store password as SessionSecret"
        )
    if "password: SessionSecret" not in struct_body(native, "SftpLogin"):
        problems.append("SftpLogin does not store password as SessionSecret")
    if "pub password: SessionSecret" not in squash(ftp):
        problems.append("FTP Login does not store password as SessionSecret")
    if re.search(r"\bpassword\s*:\s*(?:pub\s+)?String\b", native + "\n" + ftp):
        problems.append("a native session field stores password as plain String")

    test_body(auth_raw, "session_debug_is_redacted", (
        "fn wipes_on_drop<T: zeroize::ZeroizeOnDrop>(_: &T) {}",
        'let secret = SessionSecret(Zeroizing::new("test-only".into()));',
        "wipes_on_drop(&secret.0);",
        'assert_eq!(format!("{secret:?}"), "[REDACTED]");',
    ), problems)
    return problems


def smb_transport_problems(smb: str, worker_raw: str) -> list[str]:
    problems: list[str] = []
    body = squash(fn_body(smb, "request"))
    if not body:
        return ["smb::request not found"]

    required = (
        'let request = Zeroizing::new(',
        'serde_json::to_vec(&(',
        'user, password, share',
        'let mut child = tokio::process::Command::new(python)',
        '.args(["-I", "-B", "-c", include_str!("smb_worker.py")])',
        '.stdin(Stdio::piped())',
        '.stdout(Stdio::piped())',
        '.stderr(Stdio::piped())',
        '.kill_on_drop(true)',
        'let mut input = child.stdin.take().ok_or(crate::StorageError::Connection)?;',
        'input.write_all(&request).await.map_err(|_| crate::StorageError::Connection)?;',
        'input.write_all(b"\\n").await.map_err(|_| crate::StorageError::Connection)?;',
        'drop(request);',
        'let result = child.wait_with_output().await.map_err(|_| crate::StorageError::Connection)?;',
        "let mut lines = result.stderr.trim_ascii_end().rsplit(|b| *b == b'\\n');",
        'Err(status.map_or(code, |n| crate::protocol::status("NTSTATUS", n, code)))',
    )
    problems.extend("smb::request missing " + item for item in missing(body, required))

    for forbidden in ("std::fs", "File::create", "fs::write", "NamedTempFile",
                      "tempfile", "OpenOptions"):
        if forbidden in body:
            problems.append(
                f"smb::request stages the credential request through {forbidden!r} "
                "instead of the stdin pipe"
            )

    start = body.find("let mut child =")
    end = body.find(".spawn()", start) if start >= 0 else -1
    if start < 0 or end < 0:
        problems.append("SMB child command builder not found")
    else:
        command = body[start:end + len(".spawn()")]
        state = '.env("XDG_STATE_HOME", &crate::profile::paths()?.state)'
        if command.count(state) != 1 or re.search(
            r"\.\s*env(?:s|_clear|_remove)?\s*\(", command.replace(state, "", 1)
        ):
            problems.append("SMB child requires exactly one host-selected state path and no other environment changes")
        if ".arg(" in command:
            problems.append("SMB child command adds an extra single argument")
        if re.search(
            r"(?i)\b(?:request|password|passwd|passphrase|secret|credential|credentials)\b",
            command,
        ):
            problems.append(
                "SMB argv/environment builder mentions credential material; only the "
                "fixed Python -I -B -c worker arguments are permitted"
            )

    order = [
        'let request = Zeroizing::new(',
        'let mut child = tokio::process::Command::new(python)',
        'let mut input = child.stdin.take()',
        'input.write_all(&request)',
        'drop(request);',
    ]
    positions = [body.find(token) for token in order]
    if any(pos < 0 for pos in positions) or positions != sorted(positions):
        problems.append(
            "SMB credential request must be built after copy validation, spawned, "
            "written to stdin and then zeroized in that order: "
            f"positions={positions}"
        )

    if body.count("result.stderr") != 1:
        problems.append(
            f"SMB child stderr is referenced {body.count('result.stderr')} times; "
            "only the fixed status-code mapping may read it"
        )

    worker = production_python(worker_raw)
    if "sys.argv" in worker or re.search(r"\bargv\b", worker):
        problems.append("SMB worker reads argv; credentials must come only from stdin")
    parsed = (
        "host, port, user, password, share, path, action = json.loads("
        " sys.stdin.buffer.readline() )"
    )
    if parsed not in squash(worker):
        problems.append(
            "SMB worker does not parse the login tuple from one stdin JSON line"
        )
    if "creds.set_password(password)" not in worker:
        problems.append("SMB worker does not pass the stdin password to Samba credentials")
    if "scope = (host, port, user, share)" not in worker:
        problems.append("SMB journal scope is missing or includes the password")

    env_names = set(re.findall(
        r"os\.environ(?:\.get\s*\(|\[)\s*[\"']([^\"']+)[\"']", worker
    ))
    allowed_env = {"XDG_STATE_HOME", "LM_COMPAT_LEVEL"}
    for name in sorted(env_names):
        if name not in allowed_env or SECRET_ENV_RE.search(name):
            problems.append(
                f"SMB worker reads unexpected environment variable {name!r}; "
                "credentials must not enter through env"
            )
    if "os.getenv" in worker:
        problems.append("SMB worker uses os.getenv; credentials must come from stdin")
    if "traceback" in worker:
        problems.append("SMB worker imports/prints tracebacks, which could expose locals")

    for number, line in enumerate(worker.splitlines(), 1):
        if WORKER_OUTPUT_RE.search(line) and SECRET_IDENT_RE.search(line):
            problems.append(
                f"SMB worker output/write line {number} mentions credential data: "
                f"{line.strip()[:120]}"
            )
    return problems


def cli_usage_problems(main: str, usage: str) -> list[str]:
    if ("mod usage;" not in main or "use usage::Usage;" not in main
            or "struct Usage(pub(crate) &'static str);" not in usage):
        return ["CLI Usage must import the static diagnostic type from usage.rs"]
    return []


def environment_problems(root: Path) -> list[str]:
    problems: list[str] = []
    env_re = re.compile(
        r"(?:std::)?env::(?:var|var_os)\s*\(\s*\"([^\"]+)\""
    )
    for relative, raw in product_rust_files(root):
        text = production_rust(raw)
        for match in env_re.finditer(text):
            name = match.group(1)
            # Desktop focus handoff, not a credential for a storage backend.
            if name == "XDG_ACTIVATION_TOKEN" and relative.as_posix() in (
                "crates/hics-fm-cli/src/desktop.rs", "crates/hics-fm-qt/src/file_manager.rs"
            ):
                continue
            if SECRET_ENV_RE.search(name):
                problems.append(
                    f"{relative}: reads secret-like environment variable {name!r}"
                )

    cli_src = root / "crates/hics-fm-cli/src"
    literal_re = re.compile(r'"((?:\\.|[^"\\])*)"')
    if cli_src.is_dir():
        for path in sorted(cli_src.rglob("*.rs")):
            text = production_rust(read_text(path))
            for literal in literal_re.findall(text):
                if SECRET_OPTION_RE.match(literal):
                    rel = path.relative_to(root)
                    problems.append(
                        f"{rel}: exposes credential option {literal!r} on argv"
                    )

    main = production_rust(read_text(root / CLI_MAIN))
    problems.extend(cli_usage_problems(main, production_rust(read_text(root / CLI_USAGE))))
    if "env::args_os().skip(1)" not in main:
        problems.append("CLI argument entry point changed; re-audit credential echo")

    s3 = production_rust(read_text(root / S3))
    if "env::var" in s3 or "std::env" in s3:
        problems.append(
            "native S3 explicitly reads the environment; credentials must be passed in-memory"
        )
    return problems


def logging_problems(root: Path) -> list[str]:
    problems: list[str] = []
    derive_re = re.compile(
        r"#\[derive\((?P<attrs>[^)]*)\)\]\s*"
        r"(?:pub(?:\([^)]*\))?\s+)?(?P<kind>struct|enum)\s+"
        r"(?P<name>\w+)[^{;]*\{(?P<body>[^}]*)\}",
        re.S,
    )
    for relative, raw in product_rust_files(root):
        text = production_rust(raw)
        problems.extend(rust_log_problems(str(relative), text))
        for match in derive_re.finditer(text):
            if not re.search(r"\bDebug\b", match.group("attrs")):
                continue
            body = match.group("body")
            if match.group("kind") == "struct":
                if SECRET_FIELD_RE.search(body):
                    problems.append(
                        f"{relative}: struct {match.group('name')} derives Debug while "
                        "declaring a secret field"
                    )
            elif ("Zeroizing<" in body or "SessionSecret" in body
                  or SECRET_IDENT_RE.search(body)):
                problems.append(
                    f"{relative}: enum {match.group('name')} derives Debug while "
                    "holding credential values"
                )

    metrics = production_rust(read_text(root / METRICS))
    scope_new = squash(fn_body(metrics, "new"))
    if not scope_new:
        problems.append("metrics::Scope::new not found")
    else:
        expected = (
            "Self(Some((scheme(location), op, browser.map("
            "crate::native::Browser::metric_id))))"
        )
        if expected not in scope_new:
            problems.append(
                "metrics Scope does not reduce location to scheme/op/opaque connection id"
            )
        if SECRET_IDENT_RE.search(scope_new):
            problems.append("metrics Scope::new mentions credential identifiers")

    qml_root = root / "qml/Hics/Files"
    if qml_root.is_dir():
        for path in sorted(qml_root.rglob("*.qml")):
            for number, line in enumerate(read_text(path).splitlines(), 1):
                if ("console." in line
                        and (SECRET_IDENT_RE.search(line)
                             or "remoteSecret" in line)):
                    relative = path.relative_to(root)
                    problems.append(
                        f"{relative}:{number}: QML console logging references credential data"
                    )
    return problems


def credential_evidence_problems(auth_raw: str, cli_raw: str,
                                 protocol_raw: str, sftp_raw: str,
                                 tar_raw: str) -> list[str]:
    problems: list[str] = []
    test_body(auth_raw, "session_debug_is_redacted", (
        "fn wipes_on_drop<T: zeroize::ZeroizeOnDrop>(_: &T) {}",
        'let secret = SessionSecret(Zeroizing::new("test-only".into()));',
        "wipes_on_drop(&secret.0);",
        'assert_eq!(format!("{secret:?}"), "[REDACTED]");',
    ), problems)
    test_body(cli_raw, "cli_does_not_echo_rejected_credentials", (
        'vec!["stat", "/", "--password=fixture-only-marker"]',
        'vec!["list", "file://user:fixture-only-marker@host/path"]',
        'vec!["watch", "sftp://user:fixture-only-marker@host/"]',
        'assert!(!output.status.success()',
        'for bytes in [output.stdout, output.stderr]',
        '!String::from_utf8_lossy(&bytes).contains(marker)',
        '"{} exposed rejected input"',
    ), problems)

    protocol_tokens = (
        'worker = (',
        'crates/hics-fm-storage/src/native/smb_worker.py',
        'input=header.encode() + b"\\n" + content,',
        "fixture_check(secret.encode(), 'not in', completed.stdout + completed.stderr)",
        "fixture_check(len(records) == 1 and secret.encode() not in records[0].read_bytes())",
    )
    problems.extend(
        "protocol smoke fixture missing " + token
        for token in protocol_tokens if token not in protocol_raw
    )
    start = protocol_raw.find("completed = subprocess.run(")
    input_at = protocol_raw.find("input=header.encode()", start)
    if start < 0 or input_at < 0:
        problems.append("direct SMB worker subprocess call not found in fixture")
    elif "secret" in protocol_raw[start:input_at]:
        problems.append(
            "direct SMB worker fixture puts the fixture secret in argv or env; "
            "it must only use the stdin input parameter"
        )

    sftp_tokens = (
        '!String::from_utf8_lossy(stream).contains("local-fixture")',
        '"credential in SFTP output"',
    )
    problems.extend(
        "SFTP acceptance output evidence missing " + token
        for token in sftp_tokens if token not in sftp_raw
    )

    tar_tokens = (
        "'--password', 'dummy'",
        "b'dummy' not in refused.stderr",
    )
    problems.extend(
        "archive CLI rejected-password evidence missing " + token
        for token in tar_tokens if token not in tar_raw
    )
    return problems


# ---------------------------------------------------------------------------
# Negative controls: deliberate in-memory mutations must be rejected.
# ---------------------------------------------------------------------------

def self_tests(root: Path, report: Report) -> None:
    auth_raw = read_text(root / AUTH)
    native_raw = read_text(root / NATIVE)
    smb_raw = read_text(root / SMB)
    worker_raw = read_text(root / WORKER)
    ftp_raw = read_text(root / FTP)
    cargo_raw = read_text(root / STORAGE_CARGO)
    cli_raw = read_text(root / CLI_TEST)
    protocol_raw = read_text(root / PROTOCOL_FIXTURE)
    sftp_raw = read_text(root / SFTP_ACCEPTANCE)
    tar_raw = read_text(root / TAR_TEST)

    bad = auth_raw.replace(
        "libsecret::password_lookup_sync(Some(&schema), attrs, Some(&cancel))",
        'std::env::var("HICS_PASSWORD").map(Zeroizing::new)',
        1,
    )
    found = libsecret_channel_problems(
        production_rust(bad), production_rust(native_raw), cargo_raw
    )
    report.check(
        "REQ-SEC-081", "negative-control-password-from-environment",
        bad != auth_raw and bool(found),
        "replacing the libsecret lookup with an environment read is rejected",
        f"mutation={bad != auth_raw}; problems={found[:4]}",
    )

    bad = native_raw.replace('f.write_str("[REDACTED]")',
                             "f.write_str(&self.0)", 1)
    found = session_secret_problems(
        production_rust(bad), auth_raw, production_rust(ftp_raw)
    )
    report.check(
        "REQ-SEC-081", "negative-control-session-debug-leaks-secret",
        bad != native_raw and bool(found),
        "making SessionSecret Debug print self.0 is rejected",
        f"mutation={bad != native_raw}; problems={found[:4]}",
    )

    usage = production_rust(read_text(root / CLI_USAGE))
    bad = usage.replace("&'static str", "String")
    found = cli_usage_problems(production_rust(read_text(root / CLI_MAIN)), bad)
    report.check("REQ-SEC-081", "negative-control-cli-usage-string",
                 bad != usage and bool(found), "owned Usage diagnostics rejected", str(found))

    bad = smb_raw.replace(
        '.args(["-I", "-B", "-c", include_str!("smb_worker.py")])',
        '.args(["-I", "-B", "-c", include_str!("smb_worker.py"), password])',
        1,
    )
    found = smb_transport_problems(
        production_rust(bad), worker_raw
    )
    report.check(
        "REQ-SEC-081", "negative-control-smb-password-in-argv",
        bad != smb_raw and bool(found),
        "adding the password to the SMB helper argv is rejected",
        f"mutation={bad != smb_raw}; problems={found[:4]}",
    )

    bad = smb_raw.replace(
        "        .stdin(Stdio::piped())",
        '        .env("HICS_SMB_PASSWORD", password)\n        .stdin(Stdio::piped())',
        1,
    )
    found = smb_transport_problems(
        production_rust(bad), worker_raw
    )
    report.check(
        "REQ-SEC-081", "negative-control-smb-password-in-env",
        bad != smb_raw and bool(found),
        "injecting the SMB password into child environment is rejected",
        f"mutation={bad != smb_raw}; problems={found[:4]}",
    )

    bad = smb_raw.replace("&crate::profile::paths()?.state", "untrusted_path", 1)
    found = smb_transport_problems(production_rust(bad), worker_raw)
    report.check(
        "REQ-SEC-081", "negative-control-smb-state-substitution",
        bad != smb_raw and any("host-selected state" in issue for issue in found),
        "substitution of an arbitrary value for the host state root is rejected",
        f"mutation={bad != smb_raw}; problems={found[:4]}",
    )

    bad = smb_raw.replace(
        "        .stdin(Stdio::piped())",
        "        .stdin(Stdio::null())",
        1,
    )
    found = smb_transport_problems(
        production_rust(bad), worker_raw
    )
    report.check(
        "REQ-SEC-081", "negative-control-smb-drops-stdin-pipe",
        bad != smb_raw and bool(found),
        "removing the piped stdin credential channel is rejected",
        f"mutation={bad != smb_raw}; problems={found[:4]}",
    )

    old = 'let share = parts.next().ok_or(crate::StorageError::MissingFolder)??;'
    bad = smb_raw.replace(
        old,
        'eprintln!("{password}");\n    ' + old,
        1,
    )
    found = rust_log_problems("mutated smb.rs", production_rust(bad))
    report.check(
        "REQ-SEC-081", "negative-control-password-logged",
        bad != smb_raw and bool(found),
        "logging the password through a format macro is rejected",
        f"mutation={bad != smb_raw}; problems={found[:4]}",
    )

    bad = worker_raw.replace("sys.stdin.buffer.readline()", "sys.argv[1]", 1)
    found = smb_transport_problems(
        production_rust(smb_raw), bad
    )
    report.check(
        "REQ-SEC-081", "negative-control-worker-reads-argv",
        bad != worker_raw and bool(found),
        "making the SMB worker parse credentials from sys.argv is rejected",
        f"mutation={bad != worker_raw}; problems={found[:4]}",
    )

    bad = worker_raw.replace(
        "    creds.set_password(password)",
        '    password = os.environ["HICS_PASSWORD"]\n'
        "    creds.set_password(password)",
        1,
    )
    found = smb_transport_problems(
        production_rust(smb_raw), bad
    )
    report.check(
        "REQ-SEC-081", "negative-control-worker-reads-env",
        bad != worker_raw and bool(found),
        "making the SMB worker take the password from environment is rejected",
        f"mutation={bad != worker_raw}; problems={found[:4]}",
    )

    bad = worker_raw.replace(
        "    creds.set_password(password)",
        "    print(password)\n    creds.set_password(password)",
        1,
    )
    found = smb_transport_problems(
        production_rust(smb_raw), bad
    )
    report.check(
        "REQ-SEC-081", "negative-control-worker-prints-password",
        bad != worker_raw and bool(found),
        "printing the password in the SMB worker is rejected",
        f"mutation={bad != worker_raw}; problems={found[:4]}",
    )

    bad = cli_raw.replace(
        "!String::from_utf8_lossy(&bytes).contains(marker)",
        "true",
        1,
    )
    found = credential_evidence_problems(
        auth_raw, bad, protocol_raw, sftp_raw, tar_raw
    )
    report.check(
        "REQ-SEC-081", "negative-control-cli-echo-test-weakened",
        bad != cli_raw and bool(found),
        "weakening the CLI no-echo regression assertion is rejected",
        f"mutation={bad != cli_raw}; problems={found[:4]}",
    )


def run(root: Path, report: Report, run_self_test: bool) -> None:
    auth_raw = read_text(root / AUTH)
    native_raw = read_text(root / NATIVE)
    smb_raw = read_text(root / SMB)
    worker_raw = read_text(root / WORKER)
    ftp_raw = read_text(root / FTP)
    cargo_raw = read_text(root / STORAGE_CARGO)
    cli_raw = read_text(root / CLI_TEST)
    protocol_raw = read_text(root / PROTOCOL_FIXTURE)
    sftp_raw = read_text(root / SFTP_ACCEPTANCE)
    tar_raw = read_text(root / TAR_TEST)

    auth = production_rust(auth_raw)
    native = production_rust(native_raw)
    smb = production_rust(smb_raw)
    ftp = production_rust(ftp_raw)

    problems = libsecret_channel_problems(auth, native, cargo_raw)
    report.check(
        "REQ-SEC-081", "remembered-password-channel-is-libsecret",
        not problems,
        "auth::Operation has Load/Save(Zeroizing<String>)/Forget; auth::vault uses "
        "libsecret lookup/store/clear with Zeroizing results and no environment or "
        "file fallback; Browser::login_with_certificate loads remembered passwords "
        "from auth::vault and saves only through it after a successful listing. "
        "Residual: static source oracle only; no live Secret Service roundtrip here",
        "; ".join(problems[:12]),
    )

    problems = session_secret_problems(native, auth_raw, ftp)
    report.check(
        "REQ-SEC-081", "session-secret-debug-redacted-and-zeroized",
        not problems,
        "SessionSecret is a private Zeroizing<String> tuple with a manual Debug fmt "
        "that writes only [REDACTED]; Smb/Dav/FTP/SFTP sessions store SessionSecret, "
        "and the auth regression proves the redacted Debug string and ZeroizeOnDrop "
        "bound. Residual: this script does not compile or instantiate every future "
        "secret-bearing type",
        "; ".join(problems[:12]),
    )

    problems = smb_transport_problems(smb, worker_raw)
    report.check(
        "REQ-SEC-081", "smb-password-transport-is-stdin-only",
        not problems,
        "smb::request serializes the password in a Zeroizing JSON request, spawns "
        "the Python worker with fixed -I -B -c argv, injects no environment and "
        "writes the request only to the piped stdin file descriptor before "
        "zeroizing it; raw child stderr is never forwarded and only fixed status "
        "codes/NTSTATUS are mapped. The worker parses the login tuple from stdin, "
        "has no sys.argv, permits only XDG_STATE_HOME/LM_COMPAT_LEVEL environment "
        "access, excludes the password from its journal scope and never prints or "
        "writes credential data. Residual: no live process cmdline/environ/strace "
        "or live SMB exchange is performed here",
        "; ".join(problems[:12]),
    )

    problems = environment_problems(root)
    report.check(
        "REQ-SEC-081", "no-password-in-environment-or-cli-argv",
        not problems,
        "no production Rust source reads a secret-like environment variable; the "
        "CLI exposes no password/token option, its Usage error is a static string, "
        "and native S3 has no explicit environment read. The CLI regression passes "
        "a password marker in argv and asserts rejection without echo on stdout "
        "and stderr. Residual: inherited ambient environment, third-party library "
        "internals and live /proc inspection are outside this source oracle",
        "; ".join(problems[:12]),
    )

    problems = logging_problems(root)
    report.check(
        "REQ-SEC-081", "passwords-absent-from-logs-and-debug-output",
        not problems,
        "no scanned production format/log macro embeds a password/secret/credential "
        "identifier (named capture or value); credential-bearing structs/enums do "
        "not derive Debug; metrics Scope stores only scheme, operation and opaque "
        "connection id; product QML has no console logging of password fields. "
        "Residual: only scanned source-level sinks and Qt/C++ native logging outside "
        "this oracle are not covered",
        "; ".join(problems[:12]),
    )

    problems = credential_evidence_problems(
        auth_raw, cli_raw, protocol_raw, sftp_raw, tar_raw
    )
    report.check(
        "REQ-SEC-081", "credential-regression-evidence",
        not problems,
        "session_debug_is_redacted proves [REDACTED] Debug; "
        "cli_does_not_echo_rejected_credentials covers --password and URI userinfo "
        "on both stdout and stderr; the protocol fixture drives the SMB worker with "
        "the secret in stdin, asserts it absent from stdout/stderr and journal "
        "bytes, and keeps it out of argv/env; SFTP acceptance checks its output; "
        "the archive test checks rejected --password is not echoed. Residual: no "
        "single live test captures a real process argv/environment or log sink",
        "; ".join(problems[:12]),
    )

    if run_self_test:
        self_tests(root, report)


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parents[2])
    parser.add_argument("--skip-self-test", action="store_true")
    args = parser.parse_args(argv[1:])
    root = args.root.resolve()
    if not (root / "crates").is_dir():
        print(
            f"qa/sec-081/acceptance.py: {root} is not a hics-files checkout",
            file=sys.stderr,
        )
        return 2
    report = Report()
    run(root, report, not args.skip_self_test)
    return report.emit()


if __name__ == "__main__":
    sys.exit(main(sys.argv))
