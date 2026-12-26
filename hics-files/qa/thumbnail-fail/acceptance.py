#!/usr/bin/env python3
"""Independent acceptance for thumbnail-spec 0.8.0 fail files (REQ-THM-251).

The oracle reads the real Rust/C++ sources and their regression tests; it does
not build, import or mutate the product.  Comments and Rust ``#[cfg(test)]``
modules are removed before production checks, so a comment or test cannot make
a missing branch pass.  Negative controls deliberately break the sources in
memory and require the same oracle to reject them.  ``--skip-self-test``
disables only those in-memory mutations.

Usage:  python3 -B qa/thumbnail-fail/acceptance.py [--root DIR] [--skip-self-test]
Exit:   0 every check passed, 1 at least one FAIL/GAP, 2 bad arguments.
"""
from __future__ import annotations

import argparse
import re
import sys
from pathlib import Path

IDS = ("REQ-THM-251",)

THUMBNAILS = "crates/hics-fm-backend-local/src/thumbnails.rs"
CORE_RUNTIME = "crates/hics-fm-backend-local/src/thumbnail_runtime.rs"
MD5 = "crates/hics-fm-core/src/md5.rs"
QT_RUNTIME = "crates/hics-fm-qt/src/thumbnail_runtime.rs"
PREVIEW = "crates/hics-fm-qt/src/preview.rs"
DECODE = "crates/hics-fm-qt/cpp/preview_decode.cpp"
PREFERENCES = "crates/hics-fm-qt/src/preferences.rs"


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
            f"SUMMARY thumbnail-fail: {self.passes} PASS, "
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


def production_cpp(text: str) -> str:
    return strip_comments(text)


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


def missing(text: str, tokens: tuple[str, ...]) -> list[str]:
    return [token for token in tokens if token not in text]


def shared_fail_write(text: str, clock: str) -> bool:
    """Match a shared fail write after normalizing layout and closure syntax."""
    pattern = (
        r'cache_result\s*\(\s*"shared/fail"\s*,\s*'
        r"cache\.record_failure\s*\(\s*&meta\.uri\s*,\s*&meta\s*,\s*"
        r"&\s*(?:\|\|\s*)?" + re.escape(clock) + r"\s*(?:\(\s*\))?"
        r"\s*\)\s*,?\s*\)"
    )
    return re.search(pattern, squash(text)) is not None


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

def tms_problems(thumb: str, thumb_raw: str, md5: str,
                 md5_raw: str, runtime: str,
                 runtime_raw: str) -> list[str]:
    problems: list[str] = []
    t = squash(thumb)
    problems.extend("TMS class mapping missing " + item for item in missing(
        t,
        (
            'Self::Normal => "normal"',
            'Self::Large => "large"',
            'Self::XLarge => "x-large"',
            'Self::XxLarge => "xx-large"',
            "Self::Normal => 128",
            "Self::Large => 256",
            "Self::XLarge => 512",
            "Self::XxLarge => 1024",
            'pub(crate) const SOFTWARE: &str = concat!("HICS Files ", env!("CARGO_PKG_VERSION"));',
        ),
    ))
    md5s = squash(md5)
    problems.extend("TMS thumbnail name missing " + item for item in missing(
        md5s,
        ('format!("{byte:02x}")', 'format!("{}.png", md5_hex(uri.as_bytes()))'),
    ))
    problems.extend("TMS read validation missing " + item for item in missing(
        t,
        (
            "let Some(bytes) = directory.read(OsStr::new(&thumbnail_name(uri)), MAX_PNG_BYTES)? else {",
            "Some(stored) if uri == now.uri && stored.matches(now) && fits_class(&bytes, class) => {",
            "pub fn parse_metadata(bytes: &[u8]) -> Option<ThumbnailMeta> {",
            'let mtime = field("Thumb::MTime")?;',
            'uri: field("Thumb::URI")?.to_owned(),',
            'mime_type: field("Thumb::Mimetype").unwrap_or_default().to_owned(),',
        ),
    ))
    encode = squash(fn_body(thumb, "encode_fail_png"))
    problems.extend("fail PNG missing " + item for item in missing(
        encode,
        (
            'vec![0x89, b\'P\', b\'N\', b\'G\', 0x0d, 0x0a, 0x1a, 0x0a]',
            '0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0',
            'format!("Thumb::URI\\0{}", meta.uri)',
            'format!("Thumb::MTime\\0{}", meta.mtime)',
            'format!("Thumb::Size\\0{size}")',
            'format!("Software\\0{}", SOFTWARE)',
            'format!("Thumb::Failed\\0{}", clock())',
            'format!("Thumb::Mimetype\\0{}", meta.mime_type)',
            'chunk(b"IDAT"',
            'chunk(b"IEND"',
        ),
    ))
    annotate = squash(fn_body(runtime, "annotate"))
    problems.extend("annotated TMS thumbnail missing " + item for item in missing(
        annotate,
        (
            '("Thumb::URI", meta.uri.clone())',
            '("Thumb::MTime", meta.mtime.to_string())',
            '("Thumb::Mimetype", meta.mime_type.clone())',
            '("Software", SOFTWARE.to_owned())',
            '("Thumb::Size", size.to_string())',
            '("Thumb::Failed", failed.to_string())',
            "if let Some(failed) = failed {",
        ),
    ))
    problems.extend("TMS cache path missing " + item for item in missing(
        t,
        (
            'self.base.join("fail")',
            'pub const FAIL_APP: &\'static str = "hics-fm";',
            "self.fail_root().join(Self::FAIL_APP).join(thumbnail_name(uri))",
        ),
    ))
    test_body(md5_raw, "thumbnail_names_match_uri_byte_vectors", (
        'thumbnail_name("file:///home/anna/photo.png")',
        '"65071bf7bc25e232d50b8d89b78aa9ab.png"',
        '"7409ddd1aca064f96804ba2552059888.png"',
    ), problems)
    test_body(thumb_raw, "each_class_uses_the_specified_directory_and_size", (
        'SizeClass::Normal.directory(), "normal"',
        'SizeClass::XxLarge.directory(), "xx-large"',
        "SizeClass::Normal.pixels(), 128",
        "SizeClass::XxLarge.pixels(), 1024",
    ), problems)
    test_body(thumb_raw, "a_written_thumbnail_is_private_and_records_its_source", (
        'parsed.uri, "file:///a b.png"',
        'parsed.mtime, 1700',
        'parsed.size, Some(4096)',
        'parsed.mime_type, "image/png"',
    ), problems)
    test_body(runtime_raw, "annotation_replaces_conflicting_tags_and_rejects_corruption", (
        "parse_metadata(&annotated), Some(new)",
        'runtime_metadata(&annotated), Some(("1:2:17:200:3:200:4".into(), 11, 9))',
        'text_field(&annotated, "Thumb::Failed"), None',
    ), problems)
    return problems


def failure_write_problems(qt: str, qt_raw: str, preview: str,
                           decode: str) -> list[str]:
    problems: list[str] = []
    zero = block_from_marker(qt, "if before.len() == 0")
    if not zero:
        problems.append("zero-byte branch not found")
    else:
        z = squash(zero)
        problems.extend("zero-byte branch missing " + item for item in missing(
            z,
            (
                "cache.failed_before(&meta.uri, meta.mtime, policy, now)",
                "Ok(Some(_)) => {},",
                "Ok(None) => {",
                "Err(_) => return Err(\"cache_storage\"),",
                'return Err("unsupported")',
            ),
        ))
        if not shared_fail_write(zero, "now"):
            problems.append("zero-byte branch does not write the shared fail record")
        if "run_helper_observed" in z:
            problems.append("zero-byte branch launches the helper")

    error_block = block_from_marker(qt, 'if payload.starts_with(b"E:")')
    if not error_block:
        problems.append("helper E: error branch not found")
    else:
        e = squash(error_block)
        problems.extend("helper error branch missing " + item for item in missing(
            e,
            (
                "let prepared = parse_reply(payload.to_vec());",
                'if matches!(prepared, Err("unsupported" | "decode_failed")) {',
                "session.record_runtime_failure(&meta, &identity, unix_seconds()),",
                "return Ok(PreparedReply { prepared, isolation: isolation.to_owned() });",
            ),
        ))
        if not shared_fail_write(error_block, "unix_seconds"):
            problems.append("helper E: error branch does not write the shared fail record")
        if "run_helper_observed" in e:
            problems.append("helper E: error branch relaunches the helper")

    crash = block_from_marker(qt, 'if matches!(error, "helper_failed" | "timeout")')
    if not crash:
        problems.append("helper crash/timeout branch not found")
    else:
        c = squash(crash)
        problems.extend("helper crash/timeout branch missing " + item for item in missing(
            c,
            (
                "session.record_runtime_failure(&meta, &identity, unix_seconds()),",
            ),
        ))
        if not shared_fail_write(crash, "unix_seconds"):
            problems.append("helper crash/timeout branch does not write the shared fail record")

    unreadable = fn_body(qt, "record_unreadable_at")
    if not shared_fail_write(unreadable, "now") or "cache.failed_before(" not in unreadable:
        problems.append("unreadable link must respect and update the shared failure cache")
    if qt.count('cache.record_failure(') != 4:
        problems.append(
            "expected shared fail writes in unreadable link, zero-byte, helper error and helper crash/timeout "
            f"branches, found {qt.count('cache.record_failure(')} calls"
        )
    if qt.count("record_runtime_failure(") != 2:
        problems.append(
            "expected private fail writes for helper error and crash/timeout, "
            f"found {qt.count('record_runtime_failure(')} calls"
        )
    problems.extend("helper failure reasons missing " + item for item in missing(
        squash(preview),
        (
            'return Err("timeout")',
            'b"decode_failed" => "decode_failed"',
            'b"unsupported" => "unsupported"',
            "helper_failed",
        ),
    ))
    problems.extend("decode helper error channels missing " + item for item in missing(
        squash(decode),
        (
            'QByteArray("E:") + code',
            'return error("unsupported")',
            'return error("decode_failed")',
        ),
    ))
    test_body(qt_raw, "empty_source_and_changed_observation_do_not_launch_helpers", (
        "stats.helper_launches.load(Ordering::Relaxed), 0",
        "Some(0)",
        "zero-byte source must record a fail file with Thumb::Size=0",
        "assert_absent!",
        "zero-byte source writes no private failure cache",
    ), problems)
    test_body(qt_raw, "helper_crash_records_shared_fail_file", (
        'b"#!/bin/sh\\nexit 7\\n"',
        "ThumbnailCache::new(&roots.0).own_fail_path(uri.as_str())",
        "parse_metadata(&bytes).and_then(|meta| meta.size)",
        "Some(data.len() as u64)",
        "crashed helper must write a TMS fail file with the source size",
    ), problems)
    test_body(qt_raw, "real_helper_rejects_active_content_archives_and_oversized_headers", (
        "external.svg",
        "launch.desktop",
        'Some("unsupported")',
        'Some("image_too_large")',
    ), problems)
    test_body(qt_raw, "disk_hit_redecodes_cached_raster_and_edits_replacements_and_hostile_idat_miss", (
        "unsupported source unexpectedly decoded",
        "negative cache hit returned an image",
        "a full-identity negative hit suppresses repeat source generation",
        "source_generations",
    ), problems)
    return problems


def blocked_problems(qt: str, qt_raw: str, core_runtime: str,
                     core_runtime_raw: str) -> list[str]:
    problems: list[str] = []
    scan = block_from_marker(qt, "let blocked = match shared.as_ref()")
    if not scan:
        problems.append("shared failed_before scan not found")
    else:
        s = squash(scan)
        problems.extend("shared fail scan missing " + item for item in missing(
            s,
            (
                "cache.failed_before(uri.as_str(), meta.mtime, policy, now)",
                "Ok(Some(_)) => true,",
                "Ok(None) => false,",
                'Err(_) => return Err("cache_storage"),',
            ),
        ))
    recent = squash(fn_body(qt, "prepare_at"))
    problems.extend("private fail scan missing " + item for item in missing(
        recent,
        (
            "let recent = admit().is_some_and(|(_guard, entry)| {",
            "entry.failed_recently(&meta, &identity, now, policy.ttl_seconds()).unwrap_or(false)",
            "if blocked || recent {",
        ),
    ))
    gate = block_from_marker(qt, "if blocked || recent")
    if not gate:
        problems.append("fail-record gate not found")
    else:
        g = squash(gate)
        problems.extend("fail-record gate missing " + item for item in missing(
            g,
            (
                "check_current(file, uri, before, cancel, deadline)?;",
                'return Err("unsupported")',
            ),
        ))
        if "run_helper_observed" in g:
            problems.append("fail-record gate launches a helper")
    blocked_at = qt.find("let blocked = match shared.as_ref()")
    gate_at = qt.find("if blocked || recent")
    source_at = qt.find("stats.source_generations.fetch_add(1")
    if not (0 <= blocked_at < gate_at < source_at):
        problems.append(
            "fail-record scan/gate is not ordered before source generation "
            f"(scan={blocked_at}, gate={gate_at}, source={source_at})"
        )
    failed = squash(fn_body(core_runtime, "failed_recently"))
    problems.extend("private failed_recently missing " + item for item in missing(
        failed,
        (
            "let name = thumbnail_name(&meta.uri);",
            "parse_metadata(&png).is_some_and(|stored| stored.matches(meta))",
            "runtime_metadata(&png).is_some_and(|(stored, _, _)| stored == identity)",
            'text_field(&png, "Thumb::Failed")',
            "now >= when && now.saturating_sub(when) < ttl",
            "if !matches || !fresh { self.fail.remove(OsStr::new(&name))?; }",
        ),
    ))
    test_body(qt_raw, "foreign_failure_blocks_generation_and_live_ttl_retries", (
        "foreign failure record should prevent generation",
        "stats.source_generations.load(Ordering::Relaxed), 0",
        "stats.source_generations.load(Ordering::Relaxed), 1",
        "stats.source_generations.load(Ordering::Relaxed), 2",
        "assert_absent!",
    ), problems)
    test_body(qt_raw, "disk_hit_redecodes_cached_raster_and_edits_replacements_and_hostile_idat_miss", (
        "a full-identity negative hit suppresses repeat source generation",
        "stats.source_generations.load(Ordering::Relaxed), failure_start + 1",
    ), problems)
    return problems


def foreign_problems(thumb: str, thumb_raw: str, qt: str,
                     qt_raw: str) -> list[str]:
    problems: list[str] = []
    t = squash(thumb)
    problems.extend("shared fail namespace missing " + item for item in missing(
        t,
        (
            'pub const FAIL_APP: &\'static str = "hics-fm";',
            'self.base.join("fail")',
            "self.fail_root().join(Self::FAIL_APP).join(thumbnail_name(uri))",
            'CacheDir::open(&self.base, &[OsStr::new("fail"), OsStr::new(Self::FAIL_APP)], true)?',
        ),
    ))
    failed = squash(fn_body(thumb, "failed_before"))
    problems.extend("foreign fail scan missing " + item for item in missing(
        failed,
        (
            'CacheDir::open(&self.base, &[OsStr::new("fail")], false)',
            "let name = thumbnail_name(uri);",
            "let apps = root.names()?;",
            "for app in apps {",
            "let directory = match root.child(&app)",
            ".read(OsStr::new(&name), MAX_FAIL_BYTES.min(MAX_PNG_BYTES - total))",
            'fields.contains(&("Thumb::URI", uri))',
            'text_field(&bytes, "Thumb::MTime") != Some(mtime)',
            "let app_name = app.to_string_lossy().into_owned();",
            "if app_name == Self::FAIL_APP {",
            "return Ok(Some(Skip::FailedElsewhere { app: app_name }));",
        ),
    ))
    if "if app_name != Self::FAIL_APP" in failed:
        problems.append("foreign fail scan skips namespaces other than hics-fm")
    if "Err(_) => continue" not in failed:
        problems.append("foreign fail scan does not skip an unreadable namespace")
    clear = squash(fn_body(thumb, "clear_failure"))
    problems.extend("clear_failure missing " + item for item in missing(
        clear,
        (
            'CacheDir::open(&self.base, &[OsStr::new("fail"), OsStr::new(Self::FAIL_APP)], false)?',
            "directory.remove(OsStr::new(&thumbnail_name(uri)))?;",
        ),
    ))
    if "root.names()" in clear or "for app" in clear:
        problems.append("clear_failure scans foreign namespaces")
    test_body(thumb_raw, "a_foreign_fail_file_blocks_generation", (
        'cache.fail_root().join("some-other-thumbnailer")',
        "cache.failed_before(uri, 500, FailPolicy::default(), 1001)?",
        'Some(Skip::FailedElsewhere { app: "some-other-thumbnailer".to_owned() })',
    ), problems)
    test_body(thumb_raw, "a_fail_file_for_an_older_mtime_does_not_block", (
        'cache.fail_root().join("other")',
        "cache.failed_before(uri, 600, FailPolicy::default(), 1001)?, None",
    ), problems)
    test_body(thumb_raw, "success_clears_only_our_own_fail_file", (
        "cache.clear_failure(uri)?",
        "assert_absent!",
        'cache.own_fail_path(uri), "our fail file is removed"',
        "foreign_path.exists()",
        "another program's fail file is not ours to delete",
    ), problems)
    test_body(thumb_raw, "fail_symlinks_never_read_or_remove_external_files", (
        "std::os::unix::fs::symlink(&outside, cache.fail_root().join(\"foreign\"))?",
        "cache.failed_before(&facts.uri, facts.mtime, FailPolicy::default(), 200)?.is_none()",
        "cache.clear_failure(&facts.uri)?",
        "assert_eq!(fs::read(victim)?, png);",
    ), problems)
    test_body(qt_raw, "foreign_failure_blocks_generation_and_live_ttl_retries", (
        'std::fs::rename(own.parent().ok_or("fail parent")?, &foreign)?',
        "foreign failure record should prevent generation",
        "stats.source_generations.load(Ordering::Relaxed), 0",
    ), problems)
    if not shared_fail_write(qt, "now"):
        problems.append("zero-byte fail record does not use the shared TMS cache")
    return problems


def ttl_prune_problems(thumb: str, thumb_raw: str, prefs: str,
                       qt: str, qt_raw: str) -> list[str]:
    problems: list[str] = []
    t = squash(thumb)
    problems.extend("fail policy missing " + item for item in missing(
        t,
        (
            "Self { ttl_days: 30, write_all_classes: false }",
            "i64::from(self.ttl_days) * 86_400",
            "now.saturating_sub(recorded) >= self.ttl_seconds() || now < recorded",
        ),
    ))
    own = block_from_marker(thumb, "if app_name == Self::FAIL_APP")
    if not own:
        problems.append("own fail TTL branch not found")
    else:
        o = squash(own)
        problems.extend("own fail TTL branch missing " + item for item in missing(
            o,
            (
                'let failed_at = text_field(&bytes, "Thumb::Failed").unwrap_or(mtime);',
                "if policy.expired(failed_at, now) {",
                "directory.remove(OsStr::new(&name))?;",
                "continue;",
                "return Ok(Some(Skip::FailedRecently));",
            ),
        ))
    prune = block_from_marker(thumb, "if records.len() > 1000")
    if not prune:
        problems.append("fail namespace prune branch not found")
    else:
        p = squash(prune)
        problems.extend("fail namespace prune branch missing " + item for item in missing(
            p,
            (
                "records.sort_by_key(|(_, _, seconds, nanos)| (*seconds, *nanos));",
                "for (name, _, _, _) in records.drain(..records.len() - 1000) {",
                "if name != OsStr::new(&own_name) {",
                "directory.remove(&name)?;",
            ),
        ))
        if "remove_dir" in p:
            problems.append("fail prune removes directories")
    clear = squash(fn_body(thumb, "clear_failure"))
    if "directory.remove(OsStr::new(&thumbnail_name(uri)))?;" not in clear:
        problems.append("clear_failure does not remove the own TMS fail record")
    if "cache.clear_failure(uri.as_str())" not in qt:
        problems.append("successful generation does not clear the shared fail record")
    prefs_s = squash(prefs)
    problems.extend("fail TTL preference missing " + item for item in missing(
        prefs_s,
        (
            'const FAIL_TTL: &str = "org.hics.files.thumbs.fail_ttl_days";',
            "doc.get(FAIL_TTL).and_then(toml_edit::Item::as_integer).and_then(|v| u32::try_from(v).ok())",
            "policy.ttl_days = days;",
        ),
    ))
    test_body(thumb_raw, "our_fail_file_expires_after_the_ttl", (
        "cache.record_failure(uri, &meta(uri, 100), &|| RECORDED_AT)?",
        "Some(Skip::FailedRecently)",
        "after the TTL generation may be retried",
        "assert_absent!",
        'cache.own_fail_path(uri), "expired own entry is removed"',
    ), problems)
    test_body(thumb_raw, "own_fail_namespace_is_bounded", (
        "for index in 0..1005 {",
        'cache.fail_root().join("hics-fm")',
        'if index >= 999 {',
        'assert_eq!(fs::read_dir(&dir)?.count(), 1000,',
        'if index < 5 {',
        'assert_absent!(path, "old fail record survived eviction")',
        'path.symlink_metadata()?.is_file()',
        'cache.own_fail_path("file:///fail-0.png")',
        'cache.own_fail_path("file:///fail-1004.png").exists()',
        "newest fail record must remain",
    ), problems)
    test_body(thumb_raw, "a_clock_that_moved_backwards_expires_the_entry", (
        "policy.expired(1000, 500)",
        "policy.ttl_seconds() - 1",
        "one second before the TTL the entry is still honoured",
    ), problems)
    test_body(thumb_raw, "the_policy_defaults_match_the_specification", (
        "policy.ttl_days, 30",
        "!policy.write_all_classes",
        "7 * 86_400",
    ), problems)
    test_body(qt_raw, "foreign_failure_blocks_generation_and_live_ttl_retries", (
        '\\"org.hics.files.thumbs.fail_ttl_days\\"=0',
        "expired failure unexpectedly returned an image",
        "stats.source_generations.load(Ordering::Relaxed), 2",
    ), problems)
    return problems


# ---------------------------------------------------------------------------
# Negative controls: deliberately break sources in memory and require the same
# oracle functions to reject them.
# ---------------------------------------------------------------------------

def self_tests(root: Path, report: Report) -> None:
    thumb_raw = (read_text(root / THUMBNAILS) + "\n" + read_text((root / THUMBNAILS).with_suffix("") / "png.rs"))
    core_runtime_raw = read_text(root / CORE_RUNTIME)
    md5_raw = read_text(root / MD5)
    qt_raw = read_text(root / QT_RUNTIME)
    preview_raw = read_text(root / PREVIEW)
    decode_raw = read_text(root / DECODE)
    prefs_raw = read_text(root / PREFERENCES)

    bad = thumb_raw.replace(
        'format!("Thumb::Failed\\0{}", clock())',
        'format!("Thumb::Other\\0{}", clock())',
        1,
    )
    found = tms_problems(
        production_rust(bad), bad, production_rust(md5_raw), md5_raw,
        production_rust(core_runtime_raw), core_runtime_raw,
    )
    report.check(
        "REQ-THM-251", "negative-control-fail-png-field",
        bad != thumb_raw and bool(found),
        "renaming the fail PNG Thumb::Failed field is rejected by the TMS oracle",
        f"mutation={bad != thumb_raw}; problems={found[:4]}",
    )

    bad = qt_raw.replace(
        'if matches!(error, "helper_failed" | "timeout")',
        'if matches!(error, "helper_failed")',
        1,
    )
    found = failure_write_problems(
        production_rust(bad), bad, production_rust(preview_raw),
        production_cpp(decode_raw),
    )
    report.check(
        "REQ-THM-251", "negative-control-timeout-fail-write",
        bad != qt_raw and bool(found),
        "dropping timeout from the helper fail-record branch is rejected",
        f"mutation={bad != qt_raw}; problems={found[:4]}",
    )

    zero = block_from_marker(qt_raw, "if before.len() == 0")
    broken = zero.replace(
        'cache_result("shared/fail", cache.record_failure(&meta.uri, &meta, &|| now));',
        "Ok(());",
        1,
    )
    bad = qt_raw.replace(zero, broken, 1)
    found = failure_write_problems(
        production_rust(bad), bad, production_rust(preview_raw),
        production_cpp(decode_raw),
    )
    report.check(
        "REQ-THM-251", "negative-control-zero-byte-fail-write",
        bad != qt_raw and bool(found),
        "removing the zero-byte shared fail-file write is rejected",
        f"mutation={bad != qt_raw}; problems={found[:4]}",
    )

    bad = qt_raw.replace("if blocked || recent {", "if blocked && recent {", 1)
    found = blocked_problems(
        production_rust(bad), bad, production_rust(core_runtime_raw),
        core_runtime_raw,
    )
    report.check(
        "REQ-THM-251", "negative-control-fail-gate",
        bad != qt_raw and bool(found),
        "requiring both shared and private failure records is rejected; either one "
        "must block helper launch",
        f"mutation={bad != qt_raw}; problems={found[:4]}",
    )

    bad = thumb_raw.replace(
        "return Ok(Some(Skip::FailedElsewhere { app: app_name }));",
        "return Ok(Some(Skip::FailedRecently));",
        1,
    )
    found = foreign_problems(
        production_rust(bad), bad, production_rust(qt_raw), qt_raw,
    )
    report.check(
        "REQ-THM-251", "negative-control-foreign-fail",
        bad != thumb_raw and bool(found),
        "misreporting a foreign application's fail record as our own is rejected",
        f"mutation={bad != thumb_raw}; problems={found[:4]}",
    )

    bad = thumb_raw.replace(
        "if policy.expired(failed_at, now) {",
        "if false {",
        1,
    )
    found = ttl_prune_problems(
        production_rust(bad), bad, production_rust(prefs_raw),
        production_rust(qt_raw), qt_raw,
    )
    report.check(
        "REQ-THM-251", "negative-control-fail-ttl",
        bad != thumb_raw and bool(found),
        "disabling own fail-file expiry is rejected by the TTL oracle",
        f"mutation={bad != thumb_raw}; problems={found[:4]}",
    )

    bad = thumb_raw.replace(
        "if records.len() > 1000 {",
        "if records.len() > 1005 {",
        1,
    )
    found = ttl_prune_problems(
        production_rust(bad), bad, production_rust(prefs_raw),
        production_rust(qt_raw), qt_raw,
    )
    report.check(
        "REQ-THM-251", "negative-control-fail-prune",
        bad != thumb_raw and bool(found),
        "weakening the 1000-record fail namespace bound is rejected",
        f"mutation={bad != thumb_raw}; problems={found[:4]}",
    )


def run(root: Path, report: Report, run_self_test: bool) -> None:
    thumb_raw = (read_text(root / THUMBNAILS) + "\n" + read_text((root / THUMBNAILS).with_suffix("") / "png.rs"))
    core_runtime_raw = read_text(root / CORE_RUNTIME)
    md5_raw = read_text(root / MD5)
    qt_raw = read_text(root / QT_RUNTIME)
    preview_raw = read_text(root / PREVIEW)
    decode_raw = read_text(root / DECODE)
    prefs_raw = read_text(root / PREFERENCES)
    thumb = production_rust(thumb_raw)
    core_runtime = production_rust(core_runtime_raw)
    md5 = production_rust(md5_raw)
    qt = production_rust(qt_raw)
    preview = production_rust(preview_raw)
    decode = production_cpp(decode_raw)
    prefs = production_rust(prefs_raw)

    problems = tms_problems(
        thumb, thumb_raw, md5, md5_raw, core_runtime, core_runtime_raw,
    )
    report.check(
        "REQ-THM-251", "tms-0.8.0-cache-and-fail-file-format",
        not problems,
        "the shared cache uses the TMS 0.8.0 normal/large/x-large/xx-large directories "
        "and pixel sizes, lowercase md5(uri).png names, required Thumb::URI/MTime/Size/"
        "Mimetype plus Software tEXt fields, a 1x1 PNG fail file with Thumb::Failed, "
        "and fail records under fail/hics-fm; core and MD5 regression tests cover "
        "the class map, URI byte vectors and written metadata",
        "; ".join(problems[:10]),
    )

    problems = failure_write_problems(qt, qt_raw, preview, decode)
    report.check(
        "REQ-THM-251", "fail-files-written-on-decode-crash-timeout-and-zero-byte",
        not problems,
        "the zero-byte branch records a shared fail file only when failed_before finds "
        "none and never launches a helper; helper E:decode_failed/unsupported and "
        "helper_failed/timeout branches both write the shared TMS fail file (and the "
        "private failure record for real decode errors); helper mapping reaches those "
        "codes; tests cover a zero-byte fail with Thumb::Size=0, exit-7 crash fail with "
        "the source size, unsupported sources and repeat-request suppression. Residual: "
        "no dedicated end-to-end timeout-fail-file or decode_failed-fail-file test; "
        "timeout shares the tested crash branch and both helper error codes share the "
        "tested unsupported record branch",
        "; ".join(problems[:10]),
    )

    problems = blocked_problems(qt, qt_raw, core_runtime, core_runtime_raw)
    report.check(
        "REQ-THM-251", "fail-record-respected-without-helper-launch",
        not problems,
        "the shared failed_before scan and private failed_recently check run before "
        "source generation; either fresh record returns unsupported after identity "
        "revalidation and cannot reach run_helper_observed; scan errors propagate as "
        "cache_storage; private records require the full runtime identity and expire; "
        "regression tests assert zero source generations for a foreign fail and only "
        "one generation across two requests for an unsupported source",
        "; ".join(problems[:10]),
    )

    problems = foreign_problems(thumb, thumb_raw, qt, qt_raw)
    report.check(
        "REQ-THM-251", "foreign-fail-and-shared-fail-namespace",
        not problems,
        "failed_before scans every fail/<app> namespace, matches Thumb::URI/MTime, "
        "skips unreadable namespaces, and returns FailedElsewhere for other apps; "
        "our records live in fail/hics-fm/md5(uri).png, clear_failure removes only "
        "our own entry, and tests cover a foreign fail blocking generation, stale "
        "mtime non-blocking, foreign preservation, symlink refusal and the runtime "
        "foreign-fail gate",
        "; ".join(problems[:10]),
    )

    problems = ttl_prune_problems(thumb, thumb_raw, prefs, qt, qt_raw)
    report.check(
        "REQ-THM-251", "fail-ttl-and-prune",
        not problems,
        "FailPolicy defaults to 30 days, expires from Thumb::Failed (or source mtime "
        "when absent), treats clock rollback as expired, removes only our expired "
        "record, configures fail_ttl_days, clears our record on success, and bounds "
        "fail/hics-fm to 1000 records by dropping the oldest; tests cover expiry, "
        "pruning, clock rollback, defaults and the live zero-day retry",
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
            f"qa/thumbnail-fail/acceptance.py: {root} is not a hics-files checkout",
            file=sys.stderr,
        )
        return 2
    report = Report()
    run(root, report, not args.skip_self_test)
    return report.emit()


if __name__ == "__main__":
    sys.exit(main(sys.argv))
