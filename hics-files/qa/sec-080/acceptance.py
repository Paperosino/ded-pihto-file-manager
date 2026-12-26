#!/usr/bin/env python3
"""Independent acceptance for secret storage and bookmark URI safety (REQ-SEC-080).

The oracle reads the real Rust product sources, QML, configuration modules and
the regression tests that exercise them.  It does not build, import or mutate
the product.  Comments and Rust ``#[cfg(test)] mod tests`` bodies are removed
before production checks, so a comment or a test module cannot supply a missing
production branch.  Negative controls deliberately break the sources in memory
and require the same oracle functions to reject them.  ``--skip-self-test``
disables only those in-memory mutations.

Requirement (docs/spec/20-security.md, REQ-SEC-080): passwords and tokens MUST
be stored in the Secret Service (``libsecret``/portal), not in configuration.
The product implements that with ``hics_fm_storage::native::auth::vault`` using
``libsecret`` password lookup/store/clear, a ``(String, String)`` browser
profile without the secret, a route-only ``connections.toml`` Profile, and a
mount prompt that never persists a password.  Manual and imported bookmarks
reject userinfo/query/fragment through ``bookmarks::canonical_uri`` and the
core URI parser.

Residual: this is a source-and-regression-test oracle.  It does not perform a
live D-Bus Secret Service roundtrip, a live SFTP/WebDAV remember login, or a
live GVfs mount dialog.

Usage:  python3 -B qa/sec-080/acceptance.py [--root DIR] [--skip-self-test]
Exit:   0 every check passed, 1 at least one FAIL/GAP, 2 bad arguments.
"""
from __future__ import annotations

import argparse
import re
import sys
from pathlib import Path

IDS = ("REQ-SEC-080",)

BOOKMARKS = "crates/hics-fm-qt/src/bookmarks.rs"
BOOKMARK_IMPORT = "crates/hics-fm-qt/src/bookmark_import.rs"
BOOKMARK_EDITOR = "qml/Hics/Files/BookmarkEditor.qml"
PLACES_QT = "crates/hics-fm-qt/src/places.rs"
MODEL_SUPPORT = "crates/hics-fm-qt/src/model_support.rs"
URI = "crates/hics-fm-core/src/uri.rs"
AUTH = "crates/hics-fm-storage/src/native/auth.rs"
NATIVE = "crates/hics-fm-storage/src/native.rs"
STORAGE_CARGO = "crates/hics-fm-storage/Cargo.toml"
PLACES_STORAGE = "crates/hics-fm-storage/src/places.rs"
MOUNT_PROMPT = "crates/hics-fm-storage/src/mount_prompt.rs"
STORAGE_QT = "crates/hics-fm-qt/src/storage.rs"
PREFERENCES = "crates/hics-fm-qt/src/preferences.rs"
VIEW_STORE = "crates/hics-fm-qt/src/view_store.rs"
ROUTES = "crates/hics-fm-storage/src/routes.rs"
JUMP = "crates/hics-fm-storage/src/native/jump.rs"
TLS_PROFILE = "crates/hics-fm-storage/src/native/tls/profile.rs"
SAVED_SEARCHES = "crates/hics-fm-search/src/saved.rs"
SMOKE = "scripts/places-bookmarks-smoke.py"

CONFIG_MODULES = (
    PREFERENCES,
    "crates/hics-fm-qt/src/preferences/decode.rs",
    "crates/hics-fm-qt/src/preferences/persistence.rs",
    VIEW_STORE,
    "crates/hics-fm-qt/src/view_store/document.rs",
    "crates/hics-fm-qt/src/view_store/locations.rs",
    BOOKMARKS,
    ROUTES,
    JUMP,
    TLS_PROFILE,
    SAVED_SEARCHES,
)

SECRET_KEY_RE = re.compile(
    r"(?i)(?:^|[\s{,\[])(?:[\"']?)"
    r"(?:password|passwd|secret|credential|credentials|access_token|"
    r"refresh_token|auth_token|token)"
    r"(?:[\"']?)\s*[:=]"
)
SECRET_FIELD_RE = re.compile(
    r"(?i)\b(?:password|passwd|secret|credential|credentials|access_token|"
    r"refresh_token|auth_token|token)\b"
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
            f"SUMMARY sec-080: {self.passes} PASS, "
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
    """Remove line and nested block comments, preserving string literals."""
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


def find_matching_brace(text: str, open_index: int) -> int:
    depth = 0
    i, n = open_index, len(text)
    state = ""
    while i < n:
        c = text[i]
        if state == "line":
            if c == "\n":
                state = ""
            i += 1
            continue
        if state == "block":
            if text.startswith("*/", i):
                state = ""
                i += 2
                continue
            i += 1
            continue
        if state == '"':
            if c == "\\":
                i += 2
                continue
            if c == '"':
                state = ""
            i += 1
            continue
        if text.startswith("//", i):
            state = "line"
            i += 2
            continue
        if text.startswith("/*", i):
            state = "block"
            i += 2
            continue
        if c == '"':
            state = '"'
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
        if c == "{":
            depth += 1
        elif c == "}":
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
        close = find_matching_brace(text, match.end() - 1)
        if close < 0:
            break
        text = text[:match.start()] + text[close + 1:]
    return text


def production_rust(text: str) -> str:
    return strip_test_modules(strip_comments(text))


def fn_bodies(text: str, name: str) -> list[str]:
    bodies: list[str] = []
    for match in re.finditer(r"\bfn\s+" + re.escape(name) + r"\s*\(", text):
        brace = text.find("{", match.end())
        semi = text.find(";", match.end())
        if brace < 0 or (0 <= semi < brace):
            continue
        close = find_matching_brace(text, brace)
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
    close = find_matching_brace(text, brace)
    if close < 0:
        return ""
    return text[start:close + 1]


def struct_body(text: str, name: str) -> str:
    match = re.search(
        r"\bstruct\s+" + re.escape(name) + r"\s*\{(?P<body>[^}]*)\}",
        text,
        re.S,
    )
    return squash(match.group("body")) if match else ""


def enum_body(text: str, name: str) -> str:
    match = re.search(
        r"\benum\s+" + re.escape(name) + r"\s*\{(?P<body>[^}]*)\}",
        text,
        re.S,
    )
    return squash(match.group("body")) if match else ""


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


# ---------------------------------------------------------------------------
# Production and regression-test checks
# ---------------------------------------------------------------------------

def bookmark_uri_problems(bookmarks: str, bookmark_import: str,
                          places_qt: str, model_support: str, uri: str,
                          editor_raw: str) -> list[str]:
    problems: list[str] = []

    canonical = squash(fn_body(bookmarks, "canonical_uri"))
    if not canonical:
        problems.append("bookmarks::canonical_uri not found")
    else:
        problems.extend("canonical_uri missing " + item for item in missing(
            canonical,
            (
                'if text.len() > 16 * 1024 || text.chars().any(char::is_control)',
                'if text.starts_with(\'/\') || text.starts_with("file:")',
                'return crate::model::canonical_location_uri(text)',
                '.map(|uri| uri.to_string())',
                '.map_err(|_| invalid("invalid local URI"))',
                'let Some((scheme, tail)) = text.split_once("://") else',
                'return Err(invalid("expected an absolute path or URI"));',
                'if scheme.is_empty() || tail.is_empty()',
                'b.is_ascii_alphabetic() || (i > 0 && (b.is_ascii_digit() || b"+.-".contains(&b)))',
                'return Err(invalid("invalid URI scheme"));',
                'if tail.contains(\'@\') || tail.contains(\'?\') || tail.contains(\'#\')',
                'return Err(invalid("bookmark URI must not contain credentials, query or fragment"));',
                'Ok(text.to_owned())',
            ),
        ))
        reject_at = canonical.find(
            "if tail.contains('@') || tail.contains('?') || tail.contains('#')"
        )
        ok_at = canonical.find("Ok(text.to_owned())")
        if reject_at >= 0 and ok_at >= 0 and not reject_at < ok_at:
            problems.append(
                "remote userinfo/query/fragment guard is not before the accepted "
                f"return (guard={reject_at}, accept={ok_at})"
            )

    entries = squash(fn_body(bookmarks, "entries"))
    if not entries:
        problems.append("bookmarks::entries not found")
    else:
        problems.extend("bookmarks::entries missing " + item for item in missing(
            entries,
            (
                'let uri = canonical_uri(&field(table, "uri")?)?;',
            ),
        ))

    change = squash(fn_body(bookmarks, "change"))
    if not change:
        problems.append("bookmarks::change not found")
    else:
        problems.extend("bookmarks::change missing " + item for item in missing(
            change,
            (
                'rows: vec![(canonical_uri(&uri)?, label(&text)?.to_owned())],',
            ),
        ))

    push = squash(fn_body(bookmark_import, "push"))
    if not push:
        problems.append("bookmark_import::push not found")
    else:
        problems.extend("bookmark_import::push missing " + item for item in missing(
            push,
            (
                'let local = uri.starts_with("file://") || uri.starts_with(\'/\');',
                'if !local && (uri.contains([\'@\', \'?\', \'#\']) || !uri.contains("://"))',
                'let Ok(uri) = canonical_uri(uri) else',
                'self.skipped += 1;',
                'self.rows.push((uri, text));',
            ),
        ))

    add_bookmark = squash(fn_body(places_qt, "add_bookmark"))
    if not add_bookmark:
        problems.append("PlacesModel::add_bookmark not found")
    else:
        problems.extend("PlacesModel::add_bookmark missing " + item for item in missing(
            add_bookmark,
            (
                'self.as_mut().start(Some(Change::Add { uri: uri.to_string(), '
                'label: label.to_string() }));',
            ),
        ))

    location = squash(fn_body(model_support, "canonical_location_uri"))
    if not location:
        problems.append("canonical_location_uri not found")
    else:
        problems.extend("canonical_location_uri missing " + item for item in missing(
            location,
            (
                'let parsed = if text.starts_with("file://") { Uri::parse(text)? } '
                'else { Uri::from_absolute_bytes(text.as_bytes())? };',
                'let mut bytes = local_uri_bytes(&parsed)?;',
                'if bytes.split(|b| *b == b\'/\').any(|part| part == b"." || part == b"..") '
                '{ return Err(hics_fm_core::UriError::Invalid); }',
                'Uri::from_absolute_bytes(bytes)',
            ),
        ))

    parse = squash(fn_body(uri, "parse"))
    if not parse:
        problems.append("Uri::parse not found")
    else:
        problems.extend("Uri::parse missing " + item for item in missing(
            parse,
            (
                'if input.starts_with("archive://")',
                'return Self::parse_archive(input);',
                'reject_credentials(input)?;',
                'Self::parse_file(input)',
            ),
        ))
        reject_at = parse.find('reject_credentials(input)?;')
        file_at = parse.find('Self::parse_file(input)')
        if reject_at >= 0 and file_at >= 0 and not reject_at < file_at:
            problems.append(
                "Uri::parse does not reject credentials before local file parsing "
                f"(reject={reject_at}, file={file_at})"
            )

    reject = squash(fn_body(uri, "reject_credentials"))
    if not reject:
        problems.append("Uri::reject_credentials not found")
    else:
        problems.extend("Uri::reject_credentials missing " + item for item in missing(
            reject,
            (
                'if let Some((scheme, rest)) = input.split_once("://")',
                'let authority = rest.split([\'/\', \'?\', \'#\']).next().unwrap_or_default();',
                'if !scheme.contains(\'/\') && authority.contains(\'@\')',
                'return Err(UriError::CredentialsForbidden);',
            ),
        ))

    parse_file = squash(fn_body(uri, "parse_file"))
    if not parse_file:
        problems.append("Uri::parse_file not found")
    else:
        problems.extend("Uri::parse_file missing " + item for item in missing(
            parse_file,
            (
                'if !tail.starts_with(\'/\') || tail.contains([\'?\', \'#\']) '
                '{ return Err(UriError::Invalid); }',
            ),
        ))

    if "places.addBookmark(path.text, name.text)" not in editor_raw:
        problems.append(
            "BookmarkEditor does not submit the manual location through places.addBookmark"
        )
    return problems


def bookmark_evidence_problems(uri_raw: str, smoke_raw: str) -> list[str]:
    problems: list[str] = []
    test_body(uri_raw, "authority_and_path_have_distinct_escape_rules", (
        'for input in ["sftp://u:p@h/", "file://secret@localhost/a", "smb://u%3Ap@h/a"]',
        'Err(UriError::CredentialsForbidden),',
        '"userinfo must be refused without retaining input"',
        'for (raw, escaped) in [("#", "%23"), ("?", "%3F"), ("%", "%25"), '
        '("@", "%40"), ("%23", "%2523")]',
        'let uri = Uri::from_absolute_bytes(path.as_bytes())?;',
    ), problems)
    test_body(uri_raw, "uri_roundtrips_every_legal_byte_without_aliasing_separators", (
        '"file:///a#b",',
        'assert!(Uri::parse(bad).is_err(), "invalid URI accepted: {bad:?}");',
    ), problems)
    for token in (
        "sftp://user:secret@example.invalid",
        "('file:///raw-%FF', 'Метка GTK'), ('file:///New%20Folder', 'Music & Video')",
    ):
        if token not in smoke_raw:
            problems.append(f"bookmark smoke fixture missing {token!r}")
    return problems


def libsecret_problems(auth: str, cargo_raw: str) -> list[str]:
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
            ('Load', 'Save(Zeroizing<String>)', 'Forget'),
        ))

    vault = squash(fn_body(auth, "vault"))
    if not vault:
        problems.append("auth::vault not found")
    else:
        problems.extend("auth::vault missing " + item for item in missing(
            vault,
            (
                'if user.is_empty() || user.len() > 512 || user.contains(\':\') || '
                'user.chars().any(char::is_control)',
                'return Err(crate::StorageError::SignIn);',
                'let endpoint = url.as_str().to_string();',
                'tokio::task::spawn_blocking(move || {',
                '"org.hics.Files.Remote"',
                'SchemaFlags::NONE',
                '("endpoint", SchemaAttributeType::String)',
                '("login", SchemaAttributeType::String)',
                'let attrs = HashMap::from([("endpoint", endpoint.as_str()), '
                '("login", user.as_str())]);',
                'Operation::Load => libsecret::password_lookup_sync(Some(&schema), '
                'attrs, Some(&cancel))',
                '.map(|s| Zeroizing::new(s.to_string()))',
                'Operation::Save(secret) =>',
                'libsecret::password_store_sync(',
                '"HICS Files"',
                'secret.as_str(),',
                'Operation::Forget =>',
                'libsecret::password_clear_sync(Some(&schema), attrs, Some(&cancel))',
                'let stored = match op {',
                'Ok(stored)',
            ),
        ))
        load_at = vault.find('Operation::Load =>')
        save_at = vault.find('Operation::Save(secret) =>')
        forget_at = vault.find('Operation::Forget =>')
        if not (0 <= load_at < save_at < forget_at):
            problems.append(
                "vault must have Load, Save and Forget libsecret arms in order "
                f"(load={load_at}, save={save_at}, forget={forget_at})"
            )
        else:
            for label, arm in (
                ("load", vault[load_at:save_at]),
                ("save", vault[save_at:forget_at]),
                ("forget", vault[forget_at:]),
            ):
                if '.map_err(|_| crate::StorageError::Vault)?' not in arm:
                    problems.append(
                        f"vault {label} arm does not propagate libsecret errors as 'vault'"
                    )
        for token in (
            "std::fs", "fs::", "File::", "toml", "serde",
            "connections.toml", "config.toml", "env::var",
        ):
            if token in vault:
                problems.append(
                    f"vault references {token!r}; secrets must not fall back to "
                    "configuration, environment or files"
                )

    forget = squash(fn_body(auth, "forget"))
    if not forget:
        problems.append("auth::forget not found")
    else:
        problems.extend("auth::forget missing " + item for item in missing(
            forget,
            ('vault(&endpoint(address)?, user, Operation::Forget)',),
        ))
    return problems


def native_login_problems(native: str, storage_qt: str) -> list[str]:
    problems: list[str] = []

    login = squash(fn_body(native, "login_with_certificate"))
    if not login:
        problems.append("Browser::login_with_certificate not found")
    else:
        problems.extend("login_with_certificate missing " + item for item in missing(
            login,
            (
                'if agent && (url.scheme() != "sftp" || remember || !password.is_empty()) '
                '{ return Err(crate::StorageError::Invalid); }',
                'let store = remember && !password.is_empty();',
                'if remember && password.is_empty() { password = auth::vault(&url, &user, '
                'auth::Operation::Load) .await? .ok_or(crate::StorageError::NotSaved)?; }',
                'let save = store.then(|| (url.clone(), user.clone(), password.clone()));',
                'let mut view = browser.list(url.clone()).await?;',
                'if let Some((url, user, password)) = save {',
                'if auth::vault(&url, &user, auth::Operation::Save(password)).await.is_err() {',
                'view.as_object_mut() .ok_or(crate::StorageError::Invalid)? .insert("warning".into(), json!("vault"));',
            ),
        ))
        list_at = login.find('let mut view = browser.list(url.clone()).await?;')
        save_at = login.find('if let Some((url, user, password)) = save')
        if 0 <= save_at and not (0 <= list_at < save_at):
            problems.append(
                "remembered password is saved before the connection succeeds "
                f"(list={list_at}, save={save_at})"
            )
        profile_at = login.find('let profile = (')
        if profile_at < 0:
            problems.append("Browser profile tuple not found")
        else:
            end = login.find(');', profile_at)
            profile_text = login[profile_at:end + 2] if end > profile_at else ""
            if not profile_text:
                problems.append("Browser profile tuple is not terminated")
            else:
                for token in ('text.to_owned()', 'user.clone()'):
                    if token not in profile_text:
                        problems.append(
                            f"Browser profile tuple missing non-secret field {token!r}"
                        )
                for token in ('password.clone()', 'password.to_owned()',
                              'password.as_str()', 'secret.clone()'):
                    if token in profile_text:
                        problems.append(
                            f"Browser profile tuple includes secret expression {token!r}"
                        )
        saves = re.findall(
            r'auth::vault\(&url, &user, auth::Operation::Save\(password\)\)',
            login,
        )
        if len(saves) != 1:
            problems.append(
                f"login must persist a remembered password through exactly one vault call, "
                f"found {len(saves)}"
            )
        for token in ("connections.toml", "config.toml", "fs::write", "File::create",
                      "toml::to_string"):
            if token in login:
                problems.append(
                    f"login_with_certificate writes secrets outside the vault ({token!r})"
                )

    browser = struct_body(native, "Browser")
    if not browser:
        problems.append("Browser struct not found")
    else:
        if 'profile: (String, String)' not in browser:
            problems.append("Browser profile is not a pair of non-secret strings")
        if SECRET_FIELD_RE.search(browser):
            problems.append("Browser struct declares a credential field")

    endpoint = squash(fn_body(native, "endpoint"))
    if not endpoint:
        problems.append("native::endpoint not found")
    else:
        problems.extend("native::endpoint missing " + item for item in missing(
            endpoint,
            (
                'super::address(text)?;',
                'url.username().is_empty()',
                'url.password().is_some()',
                'url.query().is_some()',
                'url.fragment().is_some()',
            ),
        ))

    storage = squash(storage_qt)
    for token in (
        'Task::Login(url,user,pass,agent,remember,fingerprint,implicit)=>{',
        'Browser::login_with_certificate(&url,&user,pass,agent,remember,choice.clone()).await',
        'Task::Forget(url,user)=>{ hics_fm_storage::native::forget(&url,&user).await?;',
        'zeroize::Zeroizing::new(secret.to_string())',
        'zeroize::Zeroizing::new(password.to_string())',
    ):
        if token not in storage:
            problems.append(f"Qt storage missing {token!r}")
    return problems


def config_secret_problems(places_storage: str, places_storage_raw: str,
                           mount_prompt: str,
                           modules: dict[str, str]) -> list[str]:
    problems: list[str] = []

    profile = struct_body(places_storage, "Profile")
    if not profile:
        problems.append("connections.toml Profile struct not found")
    else:
        problems.extend("connections.toml Profile missing " + item for item in missing(
            profile,
            ('id: String', 'address: String', 'user: String', 'auth: String',
             'implicit: bool'),
        ))
        if SECRET_FIELD_RE.search(profile):
            problems.append(
                "connections.toml Profile declares a credential field: "
                + SECRET_FIELD_RE.search(profile).group(0)
            )
    book = struct_body(places_storage, "Book")
    if not book:
        problems.append("connections.toml Book struct not found")
    else:
        problems.extend("connections.toml Book missing " + item for item in missing(
            book,
            ('version: u8', 'connection: Vec<Profile>'),
        ))
        if SECRET_FIELD_RE.search(book):
            problems.append("connections.toml Book declares a credential field")
    for name in ("Book", "Profile"):
        attribute = re.compile(
            r"#\[serde\(deny_unknown_fields\)\]\s*struct\s+" + name + r"\s*\{"
        )
        if not attribute.search(places_storage):
            problems.append(
                f"connections.toml {name} does not deny unknown credential fields"
            )

    save_place = squash(block_from_marker(places_storage, '"savePlace" =>'))
    if not save_place:
        problems.append("savePlace action not found")
    else:
        problems.extend("savePlace missing " + item for item in missing(
            save_place,
            (
                'address: field("address")?',
                'user: field("user")?',
                'auth: field("auth")?',
                'implicit: req.get("implicit").and_then(Value::as_bool) == Some(true)',
                'self.save(&book)?;',
            ),
        ))
        if SECRET_FIELD_RE.search(save_place) or SECRET_KEY_RE.search(save_place):
            problems.append(
                "savePlace reads or stores a credential field instead of routing data only"
            )

    save = squash(fn_body(places_storage, "save"))
    if not save:
        problems.append("places Store::save not found")
    else:
        problems.extend("Store::save missing " + item for item in missing(
            save,
            (
                'let data = toml::to_string(book).map_err(|_| crate::StorageError::Profile)?;',
                'atomic(&self.dir.join("connections.toml"), data.as_bytes())',
            ),
        ))

    test_body(places_storage_raw,
              "saved_place_survives_restart_without_credentials_or_payload", (
                  '"password":"NOT-STORED"',
                  '"token":"NOT-STORED"',
                  '"body":"NOT-STORED"',
                  '"preview":"NOT-STORED"',
                  'store.action("savePlace", &request.to_string())?;',
                  'for f in [store.dir.join("connections.toml"), path.clone()]',
                  '!String::from_utf8_lossy(&data).contains("NOT-STORED")',
                  '"place storage serialized the forbidden credential sentinel"',
                  '?.mode() & 0o777, 0o600',
                  'assert_eq!(offline["offline"]["items"][0]["label"], "Notes");',
                  'assert_eq!(store.action("upload", &id), Err(crate::StorageError::Invalid));',
              ), problems)

    prompt = squash(mount_prompt)
    for token in (
        'op.set_password_save(gio::PasswordSave::Never);',
        'op.set_password(Some(answer.password.as_str()));',
        'pub password: Zeroizing<String>',
    ):
        if token not in prompt:
            problems.append(f"mount prompt missing {token!r}")
    if "PasswordSave::Permanently" in prompt:
        problems.append("mount prompt asks the provider to persist the password")

    for path, text in modules.items():
        match = SECRET_KEY_RE.search(text)
        if match:
            key = match.group(0).strip()
            problems.append(
                f"{path} configuration code declares or writes a credential key: {key!r}"
            )
    return problems


# ---------------------------------------------------------------------------
# Negative controls: deliberately break the sources in memory and require the
# same oracle functions to reject them.
# ---------------------------------------------------------------------------

def self_tests(root: Path, report: Report) -> None:
    bookmarks_raw = read_text(root / BOOKMARKS)
    import_raw = read_text(root / BOOKMARK_IMPORT)
    places_qt_raw = read_text(root / PLACES_QT)
    model_support_raw = read_text(root / MODEL_SUPPORT)
    uri_raw = read_text(root / URI)
    editor_raw = read_text(root / BOOKMARK_EDITOR)
    smoke_raw = read_text(root / SMOKE)
    auth_raw = read_text(root / AUTH)
    native_raw = read_text(root / NATIVE)
    cargo_raw = read_text(root / STORAGE_CARGO)
    storage_qt_raw = read_text(root / STORAGE_QT)
    places_storage_raw = read_text(root / PLACES_STORAGE)
    mount_prompt_raw = read_text(root / MOUNT_PROMPT)

    bookmarks = production_rust(bookmarks_raw)
    import_text = production_rust(import_raw)
    places_qt = production_rust(places_qt_raw)
    model_support = production_rust(model_support_raw)
    uri = production_rust(uri_raw)
    places_storage = production_rust(places_storage_raw)
    mount_prompt = production_rust(mount_prompt_raw)
    config_modules = {
        path: production_rust(read_text(root / path))
        for path in CONFIG_MODULES
    }
    auth = production_rust(auth_raw)
    storage_qt = production_rust(storage_qt_raw)

    for label, mutation in (
        ("negative-control-bookmark-userinfo",
         "if tail.contains('?') || tail.contains('#') {"),
        ("negative-control-bookmark-query",
         "if tail.contains('@') || tail.contains('#') {"),
        ("negative-control-bookmark-fragment",
         "if tail.contains('@') || tail.contains('?') {"),
    ):
        bad = bookmarks_raw.replace(
            "if tail.contains('@') || tail.contains('?') || tail.contains('#') {",
            mutation,
            1,
        )
        found = bookmark_uri_problems(
            production_rust(bad), import_text, places_qt, model_support, uri, editor_raw
        )
        report.check(
            "REQ-SEC-080", label,
            bad != bookmarks_raw and bool(found),
            f"rewriting the bookmark guard to {mutation!r} is rejected by the URI oracle",
            f"mutation={bad != bookmarks_raw}; problems={found[:4]}",
        )

    bad = bookmarks_raw.replace(
        "rows: vec![(canonical_uri(&uri)?, label(&text)?.to_owned())],",
        "rows: vec![(uri.clone(), label(&text)?.to_owned())],",
        1,
    )
    found = bookmark_uri_problems(
        production_rust(bad), import_text, places_qt, model_support, uri, editor_raw
    )
    report.check(
        "REQ-SEC-080", "negative-control-bookmark-add-bypasses-canonical-uri",
        bad != bookmarks_raw and bool(found),
        "letting manual Add store the raw location without canonical_uri is rejected",
        f"mutation={bad != bookmarks_raw}; problems={found[:4]}",
    )

    bad = uri_raw.replace(
        "if !tail.starts_with('/') || tail.contains(['?', '#']) {",
        "if !tail.starts_with('/') || tail.contains(['#']) {",
        1,
    )
    found = bookmark_uri_problems(
        bookmarks, import_text, places_qt, model_support, production_rust(bad), editor_raw
    )
    report.check(
        "REQ-SEC-080", "negative-control-local-uri-allows-query",
        bad != uri_raw and bool(found),
        "dropping query rejection from the local file URI parser is rejected",
        f"mutation={bad != uri_raw}; problems={found[:4]}",
    )

    bad = auth_raw.replace("libsecret::password_store_sync(", "std::fs::write(", 1)
    found = libsecret_problems(production_rust(bad), cargo_raw)
    report.check(
        "REQ-SEC-080", "negative-control-vault-writes-plaintext-file",
        bad != auth_raw and bool(found),
        "replacing the libsecret store call with a filesystem write is rejected",
        f"mutation={bad != auth_raw}; problems={found[:4]}",
    )

    bad = auth_raw.replace(
        "Operation::Load => libsecret::password_lookup_sync(Some(&schema), attrs, Some(&cancel))",
        "Operation::Load => Ok(None)",
        1,
    )
    found = libsecret_problems(production_rust(bad), cargo_raw)
    report.check(
        "REQ-SEC-080", "negative-control-vault-load-without-libsecret",
        bad != auth_raw and bool(found),
        "replacing the libsecret lookup with an empty secret is rejected",
        f"mutation={bad != auth_raw}; problems={found[:4]}",
    )

    bad = native_raw.replace(
        "let save = store.then(|| (url.clone(), user.clone(), password.clone()));",
        "let save = None;",
        1,
    )
    found = native_login_problems(production_rust(bad), storage_qt)
    report.check(
        "REQ-SEC-080", "negative-control-remember-save-dropped",
        bad != native_raw and bool(found),
        "dropping the explicit remembered-password vault save path is rejected",
        f"mutation={bad != native_raw}; problems={found[:4]}",
    )

    bad = places_storage_raw.replace(
        "    auth: String,\n    implicit: bool,",
        "    auth: String,\n    password: String,\n    implicit: bool,",
        1,
    )
    found = config_secret_problems(
        production_rust(bad), bad, mount_prompt, config_modules
    )
    report.check(
        "REQ-SEC-080", "negative-control-connections-profile-password-field",
        bad != places_storage_raw and bool(found),
        "adding a password field to the connections.toml Profile is rejected",
        f"mutation={bad != places_storage_raw}; problems={found[:4]}",
    )

    bad = places_storage_raw.replace(
        "let mut p = Profile {",
        'let password = field("password").ok();\n                let mut p = Profile {',
        1,
    )
    found = config_secret_problems(
        production_rust(bad), bad, mount_prompt, config_modules
    )
    report.check(
        "REQ-SEC-080", "negative-control-saveplace-reads-password",
        bad != places_storage_raw and bool(found),
        "making savePlace read a password/token from the request is rejected",
        f"mutation={bad != places_storage_raw}; problems={found[:4]}",
    )

    bad = places_storage_raw.replace(
        '!String::from_utf8_lossy(&data).contains("NOT-STORED")',
        "true",
        1,
    )
    found = config_secret_problems(
        places_storage, bad, mount_prompt, config_modules
    )
    report.check(
        "REQ-SEC-080", "negative-control-place-test-weakened",
        bad != places_storage_raw and bool(found),
        "weakening the stored-connections credential sentinel assertion is rejected",
        f"mutation={bad != places_storage_raw}; problems={found[:4]}",
    )

    bad = mount_prompt_raw.replace(
        "op.set_password_save(gio::PasswordSave::Never);",
        "op.set_password_save(gio::PasswordSave::Permanently);",
        1,
    )
    found = config_secret_problems(
        places_storage, places_storage_raw, production_rust(bad), config_modules
    )
    report.check(
        "REQ-SEC-080", "negative-control-mount-prompt-persists-password",
        bad != mount_prompt_raw and bool(found),
        "changing PasswordSave::Never to Permanently in the mount prompt is rejected",
        f"mutation={bad != mount_prompt_raw}; problems={found[:4]}",
    )

    # Inject a field in the production section, independent of unrelated function names.
    bad = "struct SavedPreferences { password: String }\n" + read_text(root / PREFERENCES)
    mutated_modules = dict(config_modules)
    mutated_modules[PREFERENCES] = production_rust(bad)
    found = config_secret_problems(
        places_storage, places_storage_raw, mount_prompt, mutated_modules
    )
    report.check(
        "REQ-SEC-080", "negative-control-config-secret-key",
        bad != read_text(root / PREFERENCES) and bool(found),
        "introducing a password key into a configuration module is rejected",
        f"mutation={bad != read_text(root / PREFERENCES)}; problems={found[:4]}",
    )


def run(root: Path, report: Report, run_self_test: bool) -> None:
    bookmarks_raw = read_text(root / BOOKMARKS)
    import_raw = read_text(root / BOOKMARK_IMPORT)
    places_qt_raw = read_text(root / PLACES_QT)
    model_support_raw = read_text(root / MODEL_SUPPORT)
    uri_raw = read_text(root / URI)
    editor_raw = read_text(root / BOOKMARK_EDITOR)
    smoke_raw = read_text(root / SMOKE)
    auth_raw = read_text(root / AUTH)
    native_raw = read_text(root / NATIVE)
    cargo_raw = read_text(root / STORAGE_CARGO)
    storage_qt_raw = read_text(root / STORAGE_QT)
    places_storage_raw = read_text(root / PLACES_STORAGE)
    mount_prompt_raw = read_text(root / MOUNT_PROMPT)

    bookmarks = production_rust(bookmarks_raw)
    import_text = production_rust(import_raw)
    places_qt = production_rust(places_qt_raw)
    model_support = production_rust(model_support_raw)
    uri = production_rust(uri_raw)
    auth = production_rust(auth_raw)
    native = production_rust(native_raw)
    storage_qt = production_rust(storage_qt_raw)
    places_storage = production_rust(places_storage_raw)
    mount_prompt = production_rust(mount_prompt_raw)
    config_modules = {
        path: production_rust(read_text(root / path))
        for path in CONFIG_MODULES
    }

    problems = bookmark_uri_problems(
        bookmarks, import_text, places_qt, model_support, uri, editor_raw
    )
    report.check(
        "REQ-SEC-080", "manual-bookmarks-reject-userinfo-query-fragment",
        not problems,
        "bookmarks::canonical_uri sends local/file URIs through "
        "canonical_location_uri -> Uri::parse (which rejects userinfo in the "
        "authority and '?'/'#' in file URIs) and rejects non-local URIs containing "
        "'@', '?' or '#' before accepting; the bookmark editor submits through "
        "places.addBookmark -> Change::Add -> canonical_uri, and load/import "
        "canonicalize as well. Residual: static source oracle; no live bookmark "
        "dialog run here",
        "; ".join(problems[:10]),
    )

    problems = bookmark_evidence_problems(uri_raw, smoke_raw)
    report.check(
        "REQ-SEC-080", "bookmark-uri-regression-evidence",
        not problems,
        "core Uri tests cover CredentialsForbidden for sftp/file/smb userinfo and "
        "reject a file URI with '#', while the places/bookmarks smoke fixture drops "
        "a credential-bearing KDE bookmark and expects only safe rows. Residual: "
        "no direct Rust unit test of bookmarks::canonical_uri for remote query/fragment",
        "; ".join(problems[:10]),
    )

    problems = libsecret_problems(auth, cargo_raw)
    report.check(
        "REQ-SEC-080", "auth-vault-uses-libsecret-secret-service",
        not problems,
        "auth::vault validates the login, builds the org.hics.Files.Remote libsecret "
        "schema with endpoint/login attributes, and uses password_lookup_sync, "
        "password_store_sync and password_clear_sync; results/inputs are wrapped in "
        "Zeroizing, errors propagate as 'vault', and the vault body has no "
        "filesystem/TOML/environment fallback. Residual: no live D-Bus Secret "
        "Service roundtrip in this script",
        "; ".join(problems[:10]),
    )

    problems = native_login_problems(native, storage_qt)
    report.check(
        "REQ-SEC-080", "native-login-stores-secrets-only-via-vault",
        not problems,
        "login_with_certificate rejects agent+remember, loads remember-only "
        "passwords from auth::vault, saves newly entered remembered passwords only "
        "via auth::vault after the listing succeeds (otherwise sets warning 'vault'), "
        "keeps Browser.profile a (String, String) pair, and rejects endpoint "
        "userinfo/query/fragment; Qt storage routes login and forget to these calls "
        "with Zeroizing. Residual: no live SFTP/WebDAV remember roundtrip",
        "; ".join(problems[:10]),
    )

    problems = config_secret_problems(
        places_storage, places_storage_raw, mount_prompt, config_modules
    )
    report.check(
        "REQ-SEC-080", "config-storage-has-no-passwords-or-tokens",
        not problems,
        "connections.toml Book/Profile deny unknown fields and Profile holds only "
        "id/address/user/auth/implicit; savePlace copies routing fields only; the "
        "storage test asserts password/token/body/preview sentinels never reach "
        "connections.toml or snapshots and files are 0600; the mount prompt uses "
        "PasswordSave::Never; scanned config modules (preferences, views, bookmarks, "
        "network routes, SFTP jumps, TLS profiles, saved searches) declare no "
        "credential keys. Residual: static plus unit-test evidence; no live GVfs "
        "mount prompt or full config migration run",
        "; ".join(problems[:10]),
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
            f"qa/sec-080/acceptance.py: {root} is not a hics-files checkout",
            file=sys.stderr,
        )
        return 2
    report = Report()
    run(root, report, not args.skip_self_test)
    return report.emit()


if __name__ == "__main__":
    sys.exit(main(sys.argv))
