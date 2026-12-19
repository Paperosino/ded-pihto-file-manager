#!/usr/bin/env python3
"""Independent acceptance for unknown-key preservation (REQ-ENG-163).

REQ-ENG-163 requires unknown config keys to survive a rewrite (forward
compatibility).  This oracle reads the real production sources and their
regression tests; it never builds, imports or mutates the product.

Checks:

* ``config.toml``: ``save_setting`` reads through ``decode`` into a
  ``toml_edit::DocumentMut`` and rewrites that same document, so unknown
  top-level keys/tables and comments are retained;
* the invalid-config repair branch backs up the exact old bytes and calls
  ``preserve_unknown`` to copy non-known top-level keys/tables and unknown
  keys inside each known table into the repaired document before applying the
  explicit change; it also recursively retains unknown entries inside the
  nested maps ``ops.copy``, ``search.index``, ``kbd.disabled`` and
  ``kbd.bindings`` (whole cloned items, without filtering known action maps),
  and clones the whole ``ops`` table intact so unknown keys inside
  ``ops.rename_presets`` array entries survive repair;
* ``views.json``: ``write_at`` re-reads and decodes the existing document and
  merges known state into it; unknown root/global/folder values are kept as
  opaque ``RawValue`` bytes;
* the named regression tests ``unknown_keys_survive_roundtrip`` and
  ``invalid_config_repair_preserves_unknown_keys`` exist and assert the
  preservation (the repair test also asserts the nested future keys
  ``view.future_nested``, ``ops.copy.future_copy``,
  ``search.index.future_index`` and ``kbd.bindings["future.action"]``; the
  repair fixture also carries ``[[ops.rename_presets]]`` with ``future_meta=1``
  and the test asserts that ``future_meta`` survives), and
  the view-store test asserts root/global/folder survival;
* the ``rename_presets`` writer itself updates an existing preset by cloning
  its previous inline table and inserting the explicit ``name``/``spec`` into
  that same table, so unknown fields of the previous preset entry survive; a
  regression test carries an inline ``ops.rename_presets = [{ ... }]`` entry
  with an unknown field, invokes the preset writer with an explicit update and
  asserts that the unknown field remains.

Negative controls break each production branch in memory and require the same
oracle to reject it, including the repair backup, the repair call, the
top-level/known-table preservation branches, the nested ``ops.copy``/
``search.index`` and ``kbd`` map preservation branches, the whole ``ops``
table clone that preserves ``rename_presets`` entries, the ``rename_presets``
writer's reuse of the previous inline table (both dropping the captured
previous entry and rebuilding an empty entry), the rename-preset test's
unknown-field assertion, the repair test's
nested ``future_nested`` assertion and its ``future_copy``/``future_index``/
``future.action``/``future_meta`` assertions, and the views ``RawValue`` type.  A NOTE records that ``connections.toml``
(``hics-fm-storage/src/places.rs``) deliberately uses
``#[serde(deny_unknown_fields)]`` and therefore refuses unknown keys; that
separate profile store is not counted as config/views preservation evidence.

Usage:  python3 -B qa/config-preserve/acceptance.py [--root DIR] [--skip-self-test]
Exit:   0 every check passed, 1 at least one FAIL/GAP, 2 bad arguments.
"""
from __future__ import annotations

import argparse
import re
import sys
from pathlib import Path

IDS = ("REQ-ENG-163",)

PREFERENCES = "crates/hics-fm-qt/src/preferences.rs"
VIEW_STORE = "crates/hics-fm-qt/src/view_store.rs"
CONNECTIONS_STORE = "crates/hics-fm-storage/src/places.rs"


class Report:
    def __init__(self) -> None:
        self.lines: list[tuple[str, str, str, str]] = []
        self.notes: list[tuple[str, str, str, str]] = []
        self.failures = 0
        self.passes = 0

    def pass_(self, rid: str, name: str, detail: str) -> None:
        self.passes += 1
        self.lines.append(("PASS", rid, name, detail))

    def fail(self, rid: str, name: str, detail: str) -> None:
        self.failures += 1
        self.lines.append(("FAIL", rid, name, detail))

    def note(self, rid: str, name: str, detail: str) -> None:
        self.notes.append(("NOTE", rid, name, detail))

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
        for status, rid, name, detail in self.notes:
            print(f"{status} {rid} {name}: {detail}", flush=True)
        print(
            f"SUMMARY config-preserve: {self.passes} PASS, "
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
        if c == "'":
            if i + 1 < n and text[i + 1] == "\\" and i + 3 < n and text[i + 3] == "'":
                i += 4
                continue
            if i + 2 < n and text[i + 2] == "'":
                i += 3
                continue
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
    return squash("\n".join(fn_bodies(text, name)))


def fn_spans(text: str) -> list[tuple[str, int, int, str]]:
    """Return (name, body_start, body_end, body) for every function body."""
    found: list[tuple[str, int, int, str]] = []
    for match in re.finditer(r"\bfn\s+([A-Za-z_][A-Za-z0-9_]*)\s*\(", text):
        brace = text.find("{", match.end())
        semi = text.find(";", match.end())
        if brace < 0 or (0 <= semi < brace):
            continue
        close = find_matching_brace(text, brace)
        if close > brace:
            found.append((match.group(1), brace, close + 1, text[brace:close + 1]))
    return found


def string_literals(text: str) -> list[tuple[int, int, str]]:
    """Return (start, end, content) for Rust string literals, including raw."""
    found: list[tuple[int, int, str]] = []
    i, n = 0, len(text)
    while i < n:
        if (
            text[i] == "r"
            and (i == 0 or not (text[i - 1].isalnum() or text[i - 1] == "_"))
        ):
            j = i + 1
            while j < n and text[j] == "#":
                j += 1
            if j < n and text[j] == '"':
                marker = '"' + "#" * (j - i - 1)
                close = text.find(marker, j + 1)
                if close < 0:
                    break
                end = close + len(marker)
                found.append((i, end, text[j + 1:close]))
                i = end
                continue
        c = text[i]
        if c == '"':
            j = i + 1
            while j < n:
                if text[j] == "\\":
                    j += 2
                    continue
                if text[j] == '"':
                    break
                j += 1
            if j >= n:
                break
            found.append((i, j + 1, text[i + 1:j]))
            i = j + 1
            continue
        if c == "'":
            if i + 1 < n and text[i + 1] == "\\" and i + 3 < n and text[i + 3] == "'":
                i += 4
                continue
            if i + 2 < n and text[i + 2] == "'":
                i += 3
                continue
        i += 1
    return found


def inline_preset_unknown_keys(content: str) -> list[str]:
    """Unknown top-level keys of the first inline preset table in a fixture."""
    match = re.search(r"rename_presets\s*=\s*\[", content)
    if not match:
        return []
    start = content.find("{", match.end())
    if start < 0:
        return []
    keys: list[str] = []
    i, n, depth = start, len(content), 0
    while i < n:
        c = content[i]
        if c in ('"', "'"):
            j = i + 1
            while j < n:
                if content[j] == "\\" and c == '"':
                    j += 2
                    continue
                if content[j] == c:
                    break
                j += 1
            if j >= n:
                break
            if depth == 1:
                k = j + 1
                while k < n and content[k] in " \t":
                    k += 1
                if k < n and content[k] == "=":
                    keys.append(content[i + 1:j])
            i = j + 1
            continue
        if c == "{":
            depth += 1
            i += 1
            continue
        if c == "}":
            depth -= 1
            i += 1
            continue
        if c == "]" and depth == 0:
            break
        if depth == 1 and (c.isalpha() or c == "_"):
            j = i + 1
            while j < n and (content[j].isalnum() or content[j] in "_-"):
                j += 1
            key = content[i:j]
            k = j
            while k < n and content[k] in " \t":
                k += 1
            if k < n and content[k] == "=":
                keys.append(key)
            i = j
            continue
        i += 1
    return [key for key in keys if key not in ("name", "spec")]


def rename_preset_test_info(raw: str) -> dict[str, object] | None:
    """Find a test that preserves an unknown field of an inline preset table."""
    for name, body_start, body_end, body in fn_spans(raw):
        if "rename_preset" not in body or "assert" not in body:
            continue
        if not re.search(r"\b\w*(?:preset|rename)\w*\s*\(", body):
            continue
        if not re.search(r"\bSome\s*\(\s*\(", body):
            continue
        for lit_start, lit_end, content in string_literals(body):
            if "rename_presets" not in content:
                continue
            for key in inline_preset_unknown_keys(content.replace('\\"', '"')):
                escaped = re.escape(key)
                reference = re.compile(
                    r'(?:\[\s*"' + escaped + r'"\s*\]'
                    r'|\.get\(\s*"' + escaped + r'"\s*\)'
                    r'|contains\(\s*"' + escaped + r'"\s*\))'
                )
                found = reference.search(body, lit_end)
                if found:
                    return {
                        "name": name,
                        "key": key,
                        "fixture_end": body_start + lit_end,
                        "body_end": body_end,
                    }
    return None


def rename_presets_problems(prefs: str) -> list[str]:
    """The rename-preset writer must reuse the previous inline table."""
    candidates: list[tuple[str, str]] = []
    for name, _start, _end, body in fn_spans(prefs):
        squashed = squash(body)
        if (
            'insert("name"' in squashed
            and 'insert("spec"' in squashed
            and "as_inline_table" in squashed
        ):
            candidates.append((name, squashed))
    if not candidates:
        return ["preferences::rename_presets writer not found"]
    problems: list[str] = []
    for _name, body in candidates:
        local: list[str] = []
        for token in (
            "presets.retain(|entry|",
            'and_then(|table| table.get("name"))',
            "== Some(name)",
            "previous = entry.as_inline_table().cloned();",
            'entry.insert("name", name.into());',
            'entry.insert("spec", settings.into());',
            "presets.push(entry);",
        ):
            if token not in body:
                local.append(f"rename_presets missing {token!r}")
        if not re.search(
            r"let mut entry = previous\.(?:unwrap_or_default\(\)|"
            r"unwrap_or_else\([^)]*\));",
            body,
        ):
            local.append(
                "rename_presets does not start the updated preset from the "
                "previous inline table"
            )
        if re.search(r"\bentry\s*=\s*(?:toml_edit::)?InlineTable::new\(\)", body):
            local.append("rename_presets rebuilds an empty preset inline table")
        if "entry.clear()" in body:
            local.append("rename_presets clears the previous preset inline table")
        problems.extend(local)
    return problems


def rename_presets_test_problems(raw: str) -> list[str]:
    if rename_preset_test_info(raw) is not None:
        return []
    return [
        "no regression test keeps an unknown field from a previous "
        "ops.rename_presets inline table through an explicit preset update"
    ]


def missing(text: str, tokens: tuple[str, ...]) -> list[str]:
    return [token for token in tokens if token not in text]


def config_rewrite_problems(prefs: str) -> list[str]:
    problems: list[str] = []
    decode = fn_body(prefs, "decode")
    if not decode:
        problems.append("preferences::decode not found")
    else:
        problems.extend(
            f"decode missing {token!r}"
            for token in missing(decode, ('text.parse::<DocumentMut>()',))
        )
    body = fn_body(prefs, "save_setting")
    if not body:
        problems.append("preferences::save_setting not found")
        return problems
    problems.extend(
        f"save_setting missing {token!r}"
        for token in missing(
            body,
            (
                "match read(path)?",
                "Ok(document) => document",
                "document[section][key] = setting",
                "document.to_string()",
                "write_atomic(path, encoded.as_bytes())",
            ),
        )
    )
    start = body.find("Ok(document) => document")
    end = body.find("Err(_)", start) if start >= 0 else -1
    normal_branch = body[start:end] if start >= 0 and end >= 0 else ""
    if "DocumentMut::new()" in normal_branch:
        problems.append("normal save branch rebuilds an empty document")
    if "policies(" in normal_branch:
        problems.append("normal save branch derives output from policies instead of the document")
    return problems


def repair_problems(prefs: str) -> list[str]:
    problems: list[str] = []
    body = fn_body(prefs, "save_setting")
    if not body:
        return ["preferences::save_setting not found"]
    problems.extend(
        f"repair branch missing {token!r}"
        for token in missing(
            body,
            (
                "backup(path, &bytes)",
                "let mut repaired = DocumentMut::new()",
                "text.parse::<DocumentMut>()",
                "preserve_unknown(&old, &mut repaired)",
            ),
        )
    )
    backup_at = body.find("backup(path, &bytes)")
    parse_at = body.find("text.parse::<DocumentMut>()")
    preserve_at = body.find("preserve_unknown(&old, &mut repaired)")
    if not (0 <= backup_at < parse_at < preserve_at):
        problems.append(
            "repair must back up the original bytes, parse them and call "
            "preserve_unknown before applying the explicit setting"
        )
    preserve = fn_body(prefs, "preserve_unknown")
    if not preserve:
        problems.append("preferences::preserve_unknown not found")
        return problems
    problems.extend(
        f"preserve_unknown missing {token!r}"
        for token in missing(
            preserve,
            (
                "for (key, item) in old.iter()",
                "if KNOWN_TOP.contains(&key)",
                "repaired.insert(key, item.clone())",
                "for (section, known) in KNOWN_KEYS",
                "old.get(section).and_then(toml_edit::Item::as_table_like)",
                "for (key, item) in table.iter()",
                "if known.contains(&key)",
                "repaired[section][key] = item.clone()",
            ),
        )
    )
    if "repaired.insert(key, item.clone())" not in preserve:
        problems.append("repair does not copy unknown top-level items into the new document")
    if "repaired[section][key] = item.clone()" not in preserve:
        problems.append("repair does not copy unknown keys inside known tables")
    for known in (
        '"version"',
        '"ops"',
        '"search"',
        '"view"',
        '"interaction"',
        '"a11y"',
        '"kbd"',
        '"thumbs"',
        '"org.hics.files.thumbs.cache_limit_mib"',
        '"org.hics.files.thumbs.fail_ttl_days"',
        '"org.hics.files.thumbs.write_all_classes"',
    ):
        if known not in preserve:
            problems.append(f"repair known top-level list missing {known}")
    for section, keys in (
        ("ops", ("copy", "rename_presets")),
        ("search", ("respect_gitignore", "index")),
        ("view", ("size_units", "single_click_open")),
        ("interaction", ("autoscroll_max_px_s", "rename_select_basename_only")),
        ("a11y", ("ui_scale", "reduce_motion", "high_contrast")),
        ("thumbs", ("cache_limit_mib",)),
        ("kbd", ("disabled", "bindings")),
    ):
        if f'("{section}", &[' not in preserve:
            problems.append(f"repair known-table list missing section {section}")
        for key in keys:
            if f'"{key}"' not in preserve:
                problems.append(f"repair known-table list missing {section}.{key}")
    nested_ops = (
        'for (section, key, known) in '
        '[("ops", "copy", &["reflink"][..]), '
        '("search", "index", &["enabled"][..])]'
    )
    if nested_ops not in preserve:
        problems.append(
            "preserve_unknown does not iterate ops.copy/search.index with "
            "their known nested keys"
        )
    for token in (
        "old .get(section) .and_then(|item| item.get(key)) "
        ".and_then(toml_edit::Item::as_table_like)",
        "if known.contains(&name)",
        "repaired[section][key][name] = item.clone()",
    ):
        if token not in preserve:
            problems.append(
                f"preserve_unknown nested ops.copy/search.index missing {token!r}"
            )
    if '"reflink"' not in preserve:
        problems.append("preserve_unknown ops.copy known nested list missing \"reflink\"")
    if '"enabled"' not in preserve:
        problems.append("preserve_unknown search.index known nested list missing \"enabled\"")
    ops_at = preserve.find("for (section, key, known) in")
    ops_copy_at = preserve.find("repaired[section][key][name] = item.clone()")
    if 0 <= ops_at < ops_copy_at:
        nested_segment = preserve[ops_at:ops_copy_at]
        if "if known.contains(&name)" not in nested_segment:
            problems.append(
                "preserve_unknown copies ops.copy/search.index entries before "
                "filtering known nested keys"
            )
    kbd_tokens = (
        'old.get("kbd").and_then(toml_edit::Item::as_table_like)',
        'kbd.get(map).and_then(toml_edit::Item::as_table_like)',
        'for map in ["disabled", "bindings"]',
        'repaired["kbd"][map][name] = item.clone()',
    )
    kbd_at = preserve.find('for map in ["disabled", "bindings"]')
    for token in kbd_tokens:
        if token not in preserve:
            problems.append(f"preserve_unknown kbd action maps missing {token!r}")
    if kbd_at >= 0:
        kbd_segment = preserve[kbd_at:]
        if "known.contains" in kbd_segment:
            problems.append(
                "preserve_unknown filters kbd action maps by a known list "
                "instead of retaining every action key"
            )
    for token in (
        'if let Some(ops) = old.get("ops")',
        'repaired["ops"] = ops.clone();',
    ):
        if token not in preserve:
            problems.append(
                f"preserve_unknown whole-ops table preservation missing {token!r}"
            )
    ops_table_at = preserve.find('if let Some(ops) = old.get("ops")')
    ops_clone_at = preserve.find('repaired["ops"] = ops.clone();')
    if 0 <= ops_table_at < ops_clone_at:
        ops_segment = preserve[ops_table_at:ops_clone_at]
        if "known.contains" in ops_segment:
            problems.append(
                "preserve_unknown filters the cloned ops table instead of "
                "retaining rename_presets and their unknown keys"
            )
    return problems


def views_problems(views: str) -> list[str]:
    problems: list[str] = []
    raw_type = (
        "type JsonObject = std::collections::BTreeMap<String, "
        "Box<serde_json::value::RawValue>>;"
    )
    if raw_type not in views:
        problems.append("view unknown values are not stored as opaque RawValue bytes")
    write_at = fn_body(views, "write_at")
    if not write_at:
        problems.append("view_store::write_at not found")
    else:
        problems.extend(
            f"write_at missing {token!r}"
            for token in missing(
                write_at,
                (
                    "let original = read_bounded(path, VIEWS_BUDGET)?",
                    "Some(body) => decode_document(&body)?",
                    "None => JsonObject::new()",
                    "merge_document(&mut document, entries, global, overrides)?",
                    "serde_json::to_vec(&document)",
                ),
            )
        )
        if "document.clear()" in write_at:
            problems.append("write_at clears the existing document")
    merge_document = fn_body(views, "merge_document")
    if not merge_document:
        problems.append("view_store::merge_document not found")
    else:
        problems.extend(
            f"merge_document missing {token!r}"
            for token in missing(
                merge_document,
                (
                    "let mut old = canonical_records(document)?",
                    "merge_state(old.remove(&canonical).unwrap_or_default(), state, bits)?",
                    "let old_global = document.get(\"global\")",
                    "merge_state(old_global, global, None)?",
                    "document.insert(\"global\"",
                    "document.insert(\"views\"",
                    "\"version\".into(),",
                ),
            )
        )
        if "document.clear()" in merge_document:
            problems.append("merge_document clears unknown root values")
    merge_state = fn_body(views, "merge_state")
    if not merge_state:
        problems.append("view_store::merge_state not found")
    elif "old.extend(state_value(state, bits)?)" not in merge_state:
        problems.append("merge_state does not preserve pre-existing unknown state fields")
    return problems


def test_problems(raw: str, name: str, tokens: tuple[str, ...]) -> list[str]:
    body = fn_body(strip_comments(raw), name)
    if not body:
        return [f"regression test {name} not found"]
    return [f"test {name} missing {token!r}" for token in missing(body, tokens)]


def regression_test_problems(prefs: str, views: str) -> list[str]:
    problems: list[str] = []
    problems.extend(
        test_problems(
            prefs,
            "unknown_keys_survive_roundtrip",
            (
                "# keep this comment",
                "# click policy",
                "[future]",
                "option = 'untouched'",
                "zoom = 48",
                "save(&path, true)",
                "document[\"future\"][\"option\"].as_str()",
                "Some(\"untouched\")",
                "document[\"view\"][\"zoom\"].as_integer()",
                "Some(48)",
                "save(&path, false)",
                "load(&path)",
            ),
        )
    )
    problems.extend(
        test_problems(
            prefs,
            "invalid_config_repair_preserves_unknown_keys",
            (
                "[future]",
                "option='untouched'",
                "size_units='invalid'",
                "future_nested=7",
                "[kbd.bindings]",
                "\\\"future.action\\\"=[\\\"Ctrl+Shift+F\\\"]",
                "[ops.copy]",
                "future_copy=1",
                "[search.index]",
                "future_index=2",
                "[[ops.rename_presets]]",
                "future_meta=1",
                "save(&path, true)",
                "document[\"future\"][\"option\"].as_str()",
                "Some(\"untouched\")",
                "document[\"view\"][\"future_nested\"].as_integer()",
                "Some(7)",
                "document[\"kbd\"][\"bindings\"][\"future.action\"][0].as_str()",
                "Some(\"Ctrl+Shift+F\")",
                "document[\"ops\"][\"copy\"][\"future_copy\"].as_integer()",
                "Some(1)",
                "document[\"search\"][\"index\"][\"future_index\"].as_integer()",
                "Some(2)",
                "assert!( text.contains(\"future_meta\"),",
                "document[\"view\"][\"single_click_open\"].as_bool()",
                "Some(true)",
            ),
        )
    )
    problems.extend(
        test_problems(
            views,
            "ordinary_edit_preserves_unknown_values_and_aliases_without_resurrecting_removed_records",
            (
                "futureRoot",
                "futureGlobal",
                "futureFolder",
                "legacyExtra",
                "save_at(&path",
                "saved[\"futureRoot\"]",
                "saved[\"global\"][\"futureGlobal\"]",
                "saved[\"views\"][\"file:///kept\"][\"futureFolder\"]",
                "saved[\"views\"][\"file:///kept\"][\"legacyExtra\"]",
            ),
        )
    )
    return problems


def self_tests(prefs_raw: str, views_raw: str, report: Report) -> None:
    bad = prefs_raw.replace(
        "Ok(document) => document,",
        "Ok(_document) => DocumentMut::new(),",
        1,
    )
    found = config_rewrite_problems(production_rust(bad))
    report.check(
        "SELF-TEST", "negative-control-config-rewrite",
        bad != prefs_raw and bool(found),
        "rebuilding config.toml from an empty document is rejected",
        f"mutation={bad != prefs_raw}; problems={found[:4]}",
    )

    bad = prefs_raw.replace(
        "repaired.insert(key, item.clone());",
        "let _ = (key, item);",
        1,
    )
    found = repair_problems(production_rust(bad))
    report.check(
        "SELF-TEST", "negative-control-config-repair",
        bad != prefs_raw and bool(found),
        "dropping unknown top-level keys from the repair path is rejected",
        f"mutation={bad != prefs_raw}; problems={found[:4]}",
    )

    bad = prefs_raw.replace(
        "repaired[section][key] = item.clone();",
        "let _ = (section, key, item);",
        1,
    )
    found = repair_problems(production_rust(bad))
    report.check(
        "SELF-TEST", "negative-control-config-repair-known-table",
        bad != prefs_raw and bool(found),
        "dropping unknown keys inside known tables from the repair path is rejected",
        f"mutation={bad != prefs_raw}; problems={found[:4]}",
    )

    bad = prefs_raw.replace(
        "repaired[section][key][name] = item.clone();",
        "let _ = (section, key, name, item);",
        1,
    )
    found = repair_problems(production_rust(bad))
    report.check(
        "SELF-TEST", "negative-control-config-repair-nested-maps",
        bad != prefs_raw and bool(found),
        "dropping unknown keys inside ops.copy/search.index is rejected",
        f"mutation={bad != prefs_raw}; problems={found[:4]}",
    )

    bad = prefs_raw.replace(
        "repaired[\"kbd\"][map][name] = item.clone();",
        "let _ = (map, name, item);",
        1,
    )
    found = repair_problems(production_rust(bad))
    report.check(
        "SELF-TEST", "negative-control-config-repair-kbd-maps",
        bad != prefs_raw and bool(found),
        "dropping unknown action keys inside kbd.disabled/kbd.bindings is rejected",
        f"mutation={bad != prefs_raw}; problems={found[:4]}",
    )

    bad = prefs_raw.replace(
        'repaired["ops"] = ops.clone();',
        "let _ = ops;",
        1,
    )
    found = repair_problems(production_rust(bad))
    report.check(
        "SELF-TEST", "negative-control-config-repair-ops-table",
        bad != prefs_raw and bool(found),
        "dropping the whole ops-table clone that preserves rename_presets on repair is rejected",
        f"mutation={bad != prefs_raw}; problems={found[:4]}",
    )

    bad = re.sub(
        r"let mut entry = previous\.(?:unwrap_or_default\(\)|unwrap_or_else\([^)]*\));",
        "let mut entry = toml_edit::InlineTable::new();",
        prefs_raw,
        count=1,
    )
    found = rename_presets_problems(production_rust(bad))
    report.check(
        "SELF-TEST", "negative-control-rename-presets-rebuild",
        bad != prefs_raw and bool(found),
        "rebuilding a rename preset from an empty inline table instead of the "
        "previous inline table is rejected",
        f"mutation={bad != prefs_raw}; problems={found[:4]}",
    )

    bad = prefs_raw.replace(
        "previous = entry.as_inline_table().cloned();",
        "previous = None;",
        1,
    )
    found = rename_presets_problems(production_rust(bad))
    report.check(
        "SELF-TEST", "negative-control-rename-presets-previous-capture",
        bad != prefs_raw and bool(found),
        "dropping the captured previous rename-preset inline table is rejected",
        f"mutation={bad != prefs_raw}; problems={found[:4]}",
    )

    info = rename_preset_test_info(prefs_raw)
    if info is not None:
        start = int(info["fixture_end"])
        end = int(info["body_end"])
        key = str(info["key"])
        segment = prefs_raw[start:end].replace(f'"{key}"', f'"{key}_absent"')
        bad = prefs_raw[:start] + segment + prefs_raw[end:]
    else:
        bad = prefs_raw
    found = rename_presets_test_problems(bad)
    report.check(
        "SELF-TEST", "negative-control-rename-presets-test-assertion",
        bad != prefs_raw and bool(found),
        "weakening the rename-preset test's unknown inline-table field "
        "assertion is rejected",
        f"mutation={bad != prefs_raw}; problems={found[:4]}",
    )

    bad = prefs_raw.replace(
        "preserve_unknown(&old, &mut repaired);",
        "let _ = (&old, &repaired);",
        1,
    )
    found = repair_problems(production_rust(bad))
    report.check(
        "SELF-TEST", "negative-control-config-repair-call",
        bad != prefs_raw and bool(found),
        "removing the preserve_unknown call from the repair branch is rejected",
        f"mutation={bad != prefs_raw}; problems={found[:4]}",
    )

    bad = prefs_raw.replace(
        "backup(path, &bytes).map_err(|error| Failure::new(\"write\", error))?;",
        "let _ = (&path, &bytes);",
        1,
    )
    found = repair_problems(production_rust(bad))
    report.check(
        "SELF-TEST", "negative-control-config-repair-backup",
        bad != prefs_raw and bool(found),
        "removing the pre-repair backup of the original bytes is rejected",
        f"mutation={bad != prefs_raw}; problems={found[:4]}",
    )

    bad = prefs_raw.replace(
        "document[\"view\"][\"future_nested\"].as_integer()",
        "document[\"view\"][\"future_nested\"].as_str()",
        1,
    )
    found = regression_test_problems(bad, views_raw)
    report.check(
        "SELF-TEST", "negative-control-repair-test-future-nested",
        bad != prefs_raw and bool(found),
        "weakening the repair test's future_nested assertion is rejected",
        f"mutation={bad != prefs_raw}; problems={found[:4]}",
    )

    bad = prefs_raw.replace(
        "document[\"ops\"][\"copy\"][\"future_copy\"].as_integer()",
        "document[\"ops\"][\"copy\"][\"future_copy\"].as_str()",
        1,
    )
    found = regression_test_problems(bad, views_raw)
    report.check(
        "SELF-TEST", "negative-control-repair-test-future-copy",
        bad != prefs_raw and bool(found),
        "weakening the repair test's future_copy assertion is rejected",
        f"mutation={bad != prefs_raw}; problems={found[:4]}",
    )

    bad = prefs_raw.replace(
        "document[\"search\"][\"index\"][\"future_index\"].as_integer()",
        "document[\"search\"][\"index\"][\"future_index\"].as_str()",
        1,
    )
    found = regression_test_problems(bad, views_raw)
    report.check(
        "SELF-TEST", "negative-control-repair-test-future-index",
        bad != prefs_raw and bool(found),
        "weakening the repair test's future_index assertion is rejected",
        f"mutation={bad != prefs_raw}; problems={found[:4]}",
    )

    bad = prefs_raw.replace(
        "document[\"kbd\"][\"bindings\"][\"future.action\"][0].as_str()",
        "document[\"kbd\"][\"bindings\"][\"future.action\"][0].as_integer()",
        1,
    )
    found = regression_test_problems(bad, views_raw)
    report.check(
        "SELF-TEST", "negative-control-repair-test-future-action",
        bad != prefs_raw and bool(found),
        "weakening the repair test's future.action assertion is rejected",
        f"mutation={bad != prefs_raw}; problems={found[:4]}",
    )

    bad = prefs_raw.replace(
        'text.contains("future_meta")',
        'text.contains("future_meta_absent")',
        1,
    )
    found = regression_test_problems(bad, views_raw)
    report.check(
        "SELF-TEST", "negative-control-repair-test-future-meta",
        bad != prefs_raw and bool(found),
        "weakening the repair test's future_meta assertion is rejected",
        f"mutation={bad != prefs_raw}; problems={found[:4]}",
    )

    bad = views_raw.replace(
        "Some(body) => decode_document(&body)?,",
        "Some(_body) => JsonObject::new(),",
        1,
    )
    found = views_problems(production_rust(bad))
    report.check(
        "SELF-TEST", "negative-control-views-rewrite",
        bad != views_raw and bool(found),
        "starting views.json from an empty object instead of the existing document is rejected",
        f"mutation={bad != views_raw}; problems={found[:4]}",
    )

    bad = views_raw.replace(
        "Box<serde_json::value::RawValue>>;",
        "Box<serde_json::Value>>;",
        1,
    )
    found = views_problems(production_rust(bad))
    report.check(
        "SELF-TEST", "negative-control-views-raw-value",
        bad != views_raw and bool(found),
        "replacing opaque RawValue bytes with interpreted JSON values is rejected",
        f"mutation={bad != views_raw}; problems={found[:4]}",
    )


def connections_note(root: Path, report: Report) -> None:
    places = read_text(root / CONNECTIONS_STORE)
    code = squash(strip_comments(places))
    refused = (
        "#[serde(deny_unknown_fields)] struct Book {" in code
        and "#[serde(deny_unknown_fields)] struct Profile {" in code
    )
    if refused:
        detail = (
            "connections.toml is a separate connection-profile store: "
            "hics-fm-storage/src/places.rs Book and Profile use "
            "#[serde(deny_unknown_fields)] and connection writes serialize that typed "
            "Book, so unknown keys are refused here rather than preserved; this is not "
            "counted as config.toml/views.json preservation evidence"
        )
    else:
        detail = (
            "hics-fm-storage/src/places.rs no longer shows deny_unknown_fields on both "
            "Book and Profile; the previous connections.toml refusal observation needs "
            "rechecking"
        )
    report.note("REQ-ENG-163", "connections-refusal", detail)


def run(root: Path, report: Report, run_self_test: bool) -> None:
    prefs_raw = read_text(root / PREFERENCES)
    views_raw = read_text(root / VIEW_STORE)
    prefs = production_rust(prefs_raw)
    views = production_rust(views_raw)

    problems = config_rewrite_problems(prefs)
    report.check(
        "REQ-ENG-163", "config-rewrite-preserves-unknown-keys",
        bool(prefs) and not problems,
        "preferences::save_setting parses config.toml into toml_edit::DocumentMut, "
        "updates only the requested section/key in that document, and serializes the "
        "same document atomically; unknown top-level keys/tables and comments survive",
        "; ".join(problems[:10]) or "preferences.rs not found",
    )

    problems = repair_problems(prefs)
    report.check(
        "REQ-ENG-163", "repair-preserves-unknown-top-level-keys",
        bool(prefs) and not problems,
        "the invalid-config repair branch backs up the old bytes, calls "
        "preserve_unknown (which copies every top-level key outside the known config "
        "set, every unknown key inside each known table, unknown entries inside "
        "ops.copy/search.index while skipping reflink/enabled, every action entry "
        "inside kbd.disabled/kbd.bindings, and clones the whole ops table intact so "
        "ops.rename_presets entries and their unknown keys survive) into a fresh "
        "DocumentMut, and then applies the explicit setting change",
        "; ".join(problems[:10]) or "preferences.rs not found",
    )

    problems = rename_presets_problems(prefs)
    report.check(
        "REQ-ENG-163", "rename-presets-preserve-previous-inline-table",
        bool(prefs) and not problems,
        "preferences::rename_presets clones the matched preset's previous "
        "inline table and inserts the explicit name/spec into that same table "
        "instead of rebuilding an empty entry, so unknown fields of the "
        "previous preset inline table survive the update",
        "; ".join(problems[:10]) or "preferences.rs not found",
    )

    problems = views_problems(views)
    report.check(
        "REQ-ENG-163", "views-preserve-unknown-keys",
        bool(views) and not problems,
        "view_store::write_at re-reads and decodes the existing views.json, merges "
        "known state into the existing root document, retains unknown root/global/"
        "folder values as opaque RawValue bytes, and serializes the merged document",
        "; ".join(problems[:10]) or "view_store.rs not found",
    )

    problems = regression_test_problems(prefs_raw, views_raw)
    report.check(
        "REQ-ENG-163", "regression-tests",
        not problems,
        "unknown_keys_survive_roundtrip asserts comments and [future] option survival "
        "across two rewrites, invalid_config_repair_preserves_unknown_keys asserts "
        "repair keeps [future].option and the nested view.future_nested, "
        "ops.copy.future_copy, search.index.future_index, "
        "kbd.bindings[\"future.action\"] and [[ops.rename_presets]].future_meta keys "
        "while applying the explicit view change, "
        "and the view-store roundtrip asserts "
        "futureRoot/futureGlobal/futureFolder/legacyExtra survive an actual disk edit",
        "; ".join(problems[:12]),
    )

    problems = rename_presets_test_problems(prefs_raw)
    report.check(
        "REQ-ENG-163", "rename-presets-test-asserts-previous-inline-table",
        not problems,
        "a regression test supplies an inline ops.rename_presets entry with an "
        "unknown field, invokes the preset writer with an explicit update and "
        "asserts that the unknown field of the previous preset inline table "
        "survives",
        "; ".join(problems[:10]),
    )

    connections_note(root, report)
    if run_self_test:
        self_tests(prefs_raw, views_raw, report)


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--root", type=Path,
        default=Path(__file__).resolve().parents[2],
    )
    parser.add_argument("--skip-self-test", action="store_true")
    args = parser.parse_args(argv[1:])
    root = args.root.resolve()
    if not (root / "crates").is_dir():
        print(
            f"qa/config-preserve/acceptance.py: {root} is not a hics-files checkout",
            file=sys.stderr,
        )
        return 2
    report = Report()
    run(root, report, not args.skip_self_test)
    return report.emit()


if __name__ == "__main__":
    sys.exit(main(sys.argv))
