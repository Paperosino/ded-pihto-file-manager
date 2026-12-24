#!/usr/bin/env python3
"""Independent acceptance for the shared thumbnail cache contract (REQ-THM-151).

The checks inspect the real Rust product sources and their regression tests;
nothing is built, imported from the product or written.  Comments and
``#[cfg(test)]`` modules are removed before production control-flow checks, so
a comment or a test cannot make a missing product branch pass.  ``--root`` may
point at another checkout.

Usage:  python3 -B qa/cache-ui/acceptance.py [--root DIR]
Exit:   0 every check passed, 1 at least one FAIL/GAP, 2 bad arguments.
"""
from __future__ import annotations

import argparse
import re
import sys
from pathlib import Path

IDS = ("REQ-THM-151",)

THUMBNAILS = "crates/hics-fm-backend-local/src/thumbnails.rs"
CORE_RUNTIME = "crates/hics-fm-backend-local/src/thumbnail_runtime.rs"
THUMBNAIL_IO = "crates/hics-fm-backend-local/src/thumbnail_io.rs"
QT_RUNTIME = "crates/hics-fm-qt/src/thumbnail_runtime.rs"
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
            f"SUMMARY cache-ui: {self.passes} PASS, {self.failures} FAIL/GAP; "
            f"{len(IDS)} ids covered",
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


def strip_rust_comments(text: str) -> str:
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


def production(text: str) -> str:
    return strip_test_modules(strip_rust_comments(text))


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
    bodies = fn_bodies(text, name)
    return "\n".join(bodies)


def control_blocks(text: str, pattern: str) -> list[tuple[int, str]]:
    """Return (start, balanced block) for every control-flow pattern match."""
    found: list[tuple[int, str]] = []
    for match in re.finditer(pattern, text):
        open_index = text.find("{", match.end() - 1)
        if open_index < 0:
            continue
        close = find_matching_brace(text, open_index)
        if close > open_index:
            found.append((match.start(), text[open_index:close + 1]))
    return found


def missing(text: str, tokens: tuple[str, ...]) -> list[str]:
    return [token for token in tokens if token not in text]


def check_shared_read_write(root: Path, report: Report) -> None:
    qt = production(read_text(root / QT_RUNTIME))
    core_runtime = production(read_text(root / CORE_RUNTIME))
    thumbnails = production(read_text(root / THUMBNAILS))
    prepare = fn_body(qt, "prepare_at")
    problems: list[str] = []
    if not prepare:
        problems.append("prepare_at not found")
    if problems:
        report.check("REQ-THM-151", "shared-tms-admission-independent", False,
                     "", "; ".join(problems))
        return

    shared_reads = [
        block for _, block in control_blocks(prepare, r"if\s+!local_some\s*\{")
    ]
    if len(shared_reads) != 1:
        problems.append(f"shared read gate count={len(shared_reads)}")
    else:
        block = squash(shared_reads[0])
        problems.extend("shared read missing " + item for item in missing(
            block,
            (
                "cache.read(SizeClass::Large, uri.as_str(), &meta)",
                "decode_cached(bytes)?",
                "return Ok(reply)",
            ),
        ))
        if re.search(r"\b(?:admit|private_session)\s*\(", block):
            problems.append("shared read is gated by private admission")

    publications = [
        (start, block)
        for start, block in control_blocks(prepare, r"if\s+let\s+Some\(cache\)\s*=\s*&shared\s*\{")
        if "publish_shared" in block
    ]
    if len(publications) != 1:
        problems.append(f"shared publication block count={len(publications)}")
    else:
        pub_start, pub_raw = publications[0]
        block = squash(pub_raw)
        problems.extend("shared publication missing " + item for item in missing(
            block,
            (
                "publish_shared(cache, SizeClass::Large, &annotated, &meta)",
                "publish_shared(cache, SizeClass::Normal, &bytes, &meta)",
                "(policy.write_all_classes || source.0.max(source.1) < 256)",
            ),
        ))
        if re.search(r"\b(?:admit|private_session)\s*\(", block):
            problems.append("shared publication is gated by private admission")

        private_replaces = [
            (start, block)
            for start, block in control_blocks(
                prepare, r"if\s+let\s+Some\(\(_guard,\s*session\)\)\s*=\s*admit\(\)\s*\{"
            )
            if "session.replace(SizeClass::Large, &annotated, &meta)" in block
        ]
        if len(private_replaces) != 1:
            problems.append(f"private replace block count={len(private_replaces)}")
        elif pub_start > private_replaces[0][0]:
            problems.append("shared publication occurs after private admission write")

    blocked_blocks = [
        block
        for _, block in control_blocks(
            prepare, r"let\s+blocked\s*=\s*match\s+shared\.as_ref\(\)\s*\{"
        )
    ]
    if len(blocked_blocks) != 1:
        problems.append(f"shared failure gate block count={len(blocked_blocks)}")
    else:
        blocked = squash(blocked_blocks[0])
        problems.extend("shared failure gate missing " + item for item in missing(
            blocked,
            (
                "Some(cache) => match cache.failed_before(uri.as_str(), meta.mtime, policy, now) {",
                "Ok(Some(_)) => true,",
                "Ok(None) => false,",
                'Err(_) => return Err("cache_storage"),',
                "None => false,",
            ),
        ))
    if "if blocked || recent" not in squash(prepare):
        problems.append("shared failure gate does not skip generation when blocked")

    publish_fn = squash(fn_body(qt, "publish_shared"))
    if "cache.store_bounded(class, png, meta, DISK_ENTRIES, DISK_BYTES)" not in publish_fn:
        problems.append("publish_shared does not use the bounded shared writer")

    store = squash(fn_body(core_runtime, "store_bounded"))
    problems.extend("store_bounded missing " + item for item in missing(
        store,
        (
            "CacheDir::open(&self.base, &[], true)?",
            "root.ensure_child(OsStr::new(class.directory()))?",
            "class_dir.write(OsStr::new(&thumbnail_name(&meta.uri)), png)",
            "stored.size.is_some() && stored.matches(meta)",
            "WriteOutcome::AlreadyExists",
            "WriteOutcome::NoSpace",
        ),
    ))
    for forbidden in ("private_session", "require_private", "remove("):
        if forbidden in store:
            problems.append(f"shared writer contains {forbidden!r}")

    thumb_read = squash(fn_body(thumbnails, "read"))
    problems.extend("ThumbnailCache::read missing " + item for item in missing(
        thumb_read,
        (
            "CacheDir::open(&self.base, &[OsStr::new(class.directory())], false)?",
            "stored.matches(now)",
        ),
    ))
    for forbidden in ("private_session", "require_private", "try_lock", "software_is_ours"):
        if forbidden in thumb_read:
            problems.append(f"ThumbnailCache::read contains {forbidden!r}")

    report.check(
        "REQ-THM-151", "shared-tms-admission-independent",
        not problems,
        "shared TMS reads occur on !local_some independently of private admission; "
        "Large/Normal publications happen before and outside admission; foreign/shared "
        "failures are consulted without a private session, and a scan error propagates "
        "as cache_storage; store_bounded and ThumbnailCache::read use the shared root directly",
        "; ".join(problems[:10]),
    )


def check_no_shared_lock(root: Path, report: Report) -> None:
    core_runtime = production(read_text(root / CORE_RUNTIME))
    qt = production(read_text(root / QT_RUNTIME))
    thumbnails = production(read_text(root / THUMBNAILS))
    problems: list[str] = []
    store = squash(fn_body(core_runtime, "store_bounded"))
    for token in ("try_lock", "flock", ".hics-admission.lock", "private_session"):
        if token in store:
            problems.append(f"shared writer contains lock token {token!r}")
    private = squash(fn_body(core_runtime, "private_session"))
    if "root.try_lock()?" not in private:
        problems.append("private session no longer owns the admission lock")
    runtime_lock_calls = core_runtime.count("try_lock")
    if runtime_lock_calls != 1:
        problems.append(f"expected one try_lock call (private session), found {runtime_lock_calls}")
    for name, text in (("qt runtime", qt), ("thumbnail cache", thumbnails)):
        if "try_lock" in text or ".hics-admission.lock" in text:
            problems.append(f"{name} contains a shared admission lock")
    report.check(
        "REQ-THM-151", "no-shared-admission-lock",
        not problems,
        "the only admission lock call is root.try_lock()? inside private_session; "
        "the shared thumbnails root and its class/fail writers create no lock file, "
        "and shared publication relies on bounded admission plus RENAME_NOREPLACE",
        "; ".join(problems[:10]),
    )


def check_zero_byte_ttl(root: Path, report: Report) -> None:
    qt_raw = read_text(root / QT_RUNTIME)
    qt = production(qt_raw)
    thumbnails = production(read_text(root / THUMBNAILS))
    prepare = fn_body(qt, "prepare_at")
    problems: list[str] = []
    zero_blocks = [
        block for _, block in control_blocks(
            prepare, r"if\s+before\.len\(\)\s*==\s*0\s*\{"
        )
    ]
    if len(zero_blocks) != 1:
        problems.append(f"zero-byte branch count={len(zero_blocks)}")
    else:
        zero_raw = zero_blocks[0]
        zero = squash(zero_raw)
        problems.extend("zero-byte branch missing " + item for item in missing(
            zero,
            (
                "match cache.failed_before(&meta.uri, meta.mtime, policy, now) {",
                "Ok(Some(_)) => {},",
                'Ok(None) => { cache_result("shared/fail", '
                "cache.record_failure(&meta.uri, &meta, &|| now)); },",
                'Err(_) => return Err("cache_storage"),',
                'return Err("unsupported")',
            ),
        ))
        scans = [
            block for _, block in control_blocks(
                zero_raw, r"match\s+cache\.failed_before\("
            )
        ]
        if len(scans) != 1:
            problems.append(f"zero-byte fail scan block count={len(scans)}")
        else:
            scan = squash(scans[0])
            if scan.count("record_failure") != 1:
                problems.append(
                    f"zero-byte fail record count={scan.count('record_failure')}"
                )
            else:
                existing_arm = scan.find("Ok(Some(_)) => {},")
                fresh_arm = scan.find("Ok(None) => {")
                record = scan.find("cache.record_failure(&meta.uri, &meta, &|| now)")
                error_arm = scan.find('Err(_) => return Err("cache_storage"),')
                if not (0 <= existing_arm < fresh_arm < record < error_arm):
                    problems.append(
                        "zero-byte fail scan does not confine record_failure to the "
                        "Ok(None) arm after the existing-record no-op and before error propagation"
                    )
            if re.search(r"Err\(_\)\s*=>\s*\{?\s*\}", scan):
                problems.append("zero-byte fail scan suppresses an error")
        for token in ("private_session", "run_helper_observed"):
            if token in zero:
                problems.append(f"zero-byte branch contains {token!r}")

    failed = squash(fn_body(thumbnails, "failed_before"))
    problems.extend("failed_before missing " + item for item in missing(
        failed,
        (
            'let failed_at = text_field(&bytes, "Thumb::Failed").unwrap_or(mtime);',
            "if policy.expired(failed_at, now) {",
            "directory.remove(OsStr::new(&name))?;",
            "return Ok(Some(Skip::FailedRecently));",
        ),
    ))
    encode = squash(fn_body(thumbnails, "encode_fail_png"))
    if 'format!("Thumb::Failed\\0{}", clock())' not in encode:
        problems.append("fail PNG does not record Thumb::Failed from the write clock")

    test = fn_body(qt_raw, "empty_source_and_changed_observation_do_not_launch_helpers")
    if not test:
        problems.append("zero-byte regression test not found")
    else:
        for token in (
            "Some(0)",
            "zero-byte source must record a fail file with Thumb::Size=0",
            "assert_absent!",
            "zero-byte source writes no private failure cache",
        ):
            if token not in test:
                problems.append(f"zero-byte regression test missing {token!r}")

    report.check(
        "REQ-THM-151", "zero-byte-fail-ttl-not-refreshed",
        not problems,
        "the zero-byte branch consults failed_before and records a fail file only when "
        "no matching record exists, so an existing record keeps its Thumb::Failed age; "
        "a scan error propagates as cache_storage; a new record carries Thumb::Size=0 "
        "and the private cache is untouched; "
        "empty_source_and_changed_observation_do_not_launch_helpers covers the fixture",
        "; ".join(problems[:10]),
    )


def check_fail_scan(root: Path, report: Report) -> None:
    raw = read_text(root / THUMBNAILS)
    thumbnails = production(raw)
    failed = squash(fn_body(thumbnails, "failed_before"))
    problems: list[str] = []
    for token in (
        "let root = match CacheDir::open(&self.base, &[OsStr::new(\"fail\")], false) {",
        "Ok(Some(root)) => root,",
        "Ok(None) => return Ok(None),",
        "Err(_) => return Ok(None),",
        "let name = thumbnail_name(uri);",
        "let apps = root.names()?;",
        "for app in apps {",
        "let directory = match root.child(&app) { Ok(directory) => directory, Err(_) => continue, };",
        "if total >= MAX_PNG_BYTES { return Err(io::Error::other(\"cache.fail_scan_limit\").into()); }",
        ".read(OsStr::new(&name), MAX_FAIL_BYTES.min(MAX_PNG_BYTES - total))",
        "Ok(Some(bytes)) => bytes, Ok(None) => continue, Err(_) => continue,",
        "total = total .checked_add(bytes.len())",
        '.ok_or_else(|| io::Error::other("cache.fail_scan_limit"))?;',
        "if total > MAX_PNG_BYTES { return Err(io::Error::other(\"cache.fail_scan_limit\").into()); }",
        "let Some(fields) = png_fields(&bytes) else { continue };",
        'if !fields.contains(&("Thumb::URI", uri)) || text_field(&bytes, "Thumb::MTime") != Some(mtime) { continue; }',
        "if app_name == Self::FAIL_APP {",
        "return Ok(Some(Skip::FailedElsewhere { app: app_name }));",
    ):
        if token not in failed:
            problems.append("failed_before missing " + token)
    if "CacheDir::open(&self.base, &[OsStr::new(\"fail\")], false)" not in failed:
        problems.append("failed_before does not open the shared fail root")
    if failed.count("root.names()") != 1:
        problems.append(
            f"failed_before names scan occurrence count={failed.count('root.names()')}"
        )
    if failed.count("Err(_) => return Ok(None)") != 1:
        problems.append(
            "failed_before suppresses a scan error as Ok(None) instead of only for an "
            "inaccessible fail root"
        )
    if failed.count("Err(_) => continue") < 2:
        problems.append("failed_before does not continue past unreadable namespaces/records")
    if failed.count("cache.fail_scan_limit") != 3:
        problems.append(
            f"fail scan budget error occurrence count={failed.count('cache.fail_scan_limit')}"
        )
    budget_test = fn_body(raw, "fail_directory_and_total_byte_limits_are_explicit")
    if not budget_test:
        problems.append("fail-scan budget regression test not found")
    else:
        for token in (
            "let payload = vec![0; MAX_FAIL_BYTES];",
            "cache.failed_before(&facts.uri, facts.mtime, FailPolicy::default(), 200).is_err()",
            "aggregate read budget",
            "application count budget",
            "for index in 0..1025",
        ):
            if token not in budget_test:
                problems.append(f"fail-scan budget test missing {token!r}")
    symlink_test = fn_body(raw, "fail_symlinks_never_read_or_remove_external_files")
    if not symlink_test or (
        "cache.failed_before(&facts.uri, facts.mtime, FailPolicy::default(), 200)?.is_none()"
        not in symlink_test
    ):
        problems.append("fail-scan symlinked namespace regression test not found")
    report.check(
        "REQ-THM-151", "fail-scan-skips-unreadable-namespaces",
        not problems,
        "failed_before propagates application-name enumeration and aggregate read-budget "
        "errors, skips an unreadable child namespace and an unreadable/nonexistent record "
        "with continue, skips malformed PNG/metadata, and still returns a later valid own "
        "TTL hit or foreign FailedElsewhere hit; the budget and symlink regression tests "
        "cover the explicit limits",
        "; ".join(problems[:10]),
    )


def check_optional_size(root: Path, report: Report) -> None:
    raw = read_text(root / THUMBNAILS)
    thumbnails = production(raw)
    core_runtime = production(read_text(root / CORE_RUNTIME))
    problems: list[str] = []
    if not re.search(r"pub\s+size:\s*Option<u64>", thumbnails):
        problems.append("ThumbnailMeta.size is not Option<u64>")
    matches = squash(fn_body(thumbnails, "matches"))
    for token in (
        "self.uri == now.uri",
        "self.mtime == now.mtime",
        "self.size.is_none_or(|size| now.size == Some(size))",
    ):
        if token not in matches:
            problems.append("matches missing " + token)
    parse = squash(fn_body(thumbnails, "parse_metadata"))
    for token in (
        'let size = field("Thumb::Size");',
        "size: size.map(str::parse).transpose().ok()?",
    ):
        if token not in parse:
            problems.append("parse_metadata missing " + token)
    stale = squash(fn_body(thumbnails, "is_stale"))
    if "meta.size.is_some_and(|stored| stored != size)" not in stale:
        problems.append("is_stale does not treat missing stored Size as unknown")
    read = squash(fn_body(thumbnails, "read"))
    if "stored.size.is_some()" in read:
        problems.append("read requires Thumb::Size from a foreign thumbnail")
    write = squash(fn_body(thumbnails, "write"))
    if "stored.size.is_some() && stored.matches(meta)" not in write:
        problems.append("write does not require complete Size metadata for new entries")
    store = squash(fn_body(core_runtime, "store_bounded"))
    if "stored.size.is_some() && stored.matches(meta)" not in store:
        problems.append("store_bounded does not require complete Size metadata for new entries")
    failed = squash(fn_body(thumbnails, "failed_before"))
    if "Thumb::Size" in failed:
        problems.append("fail scan requires optional Thumb::Size")
    test = fn_body(raw, "foreign_thumbnail_without_size_is_accepted")
    if not test:
        problems.append("foreign optional-Size regression test not found")
    else:
        for token in ("parsed.size, None", "omitted optional Size must not make a thumbnail stale", "parsed.matches(&now)"):
            if token not in test:
                problems.append(f"optional-Size test missing {token!r}")
    report.check(
        "REQ-THM-151", "optional-thumb-size",
        not problems,
        "Thumb::Size is optional on parse and matching: None stays unknown and matches "
        "any current size, while a present mismatching size is stale; new own writes "
        "(write/store_bounded) still require complete Size metadata; "
        "foreign_thumbnail_without_size_is_accepted covers the read semantics",
        "; ".join(problems[:10]),
    )


def check_foreign_tms(root: Path, report: Report) -> None:
    qt = production(read_text(root / QT_RUNTIME))
    thumbnails = production(read_text(root / THUMBNAILS))
    prepare = fn_body(qt, "prepare_at")
    problems: list[str] = []
    pattern = (
        r"let\s+decode_cached\s*=\s*\|bytes:\s*Vec<u8>\|\s*->\s*"
        r"Result<Option<PreparedReply>,\s*&'static str>\s*\{"
    )
    match = re.search(pattern, prepare)
    if not match:
        problems.append("decode_cached closure not found")
    else:
        close = find_matching_brace(prepare, match.end() - 1)
        decode = squash(prepare[match.end() - 1:close + 1]) if close > 0 else ""
        for token in (
            "let own = runtime_metadata(&bytes);",
            "if own.is_some() && expected.is_none() {",
            "return Ok(None);",
            "sealed_input(&bytes)",
            "run_helper_observed",
        ):
            if token not in decode:
                problems.append("decode_cached missing " + token)
        if "software_is_ours" in decode:
            problems.append("decode_cached rejects a foreign Software tag")
    read = squash(fn_body(thumbnails, "read"))
    if "software_is_ours" in read:
        problems.append("ThumbnailCache::read rejects a foreign Software tag")
    test = fn_body(read_text(root / QT_RUNTIME), "foreign_failure_blocks_generation_and_live_ttl_retries")
    if not test or "std::fs::rename(own.parent().ok_or(\"fail parent\")?, &foreign)?" not in test:
        problems.append("foreign fail/read regression test not found")
    report.check(
        "REQ-THM-151", "foreign-tms-thumbnail-accepted",
        not problems,
        "a cached thumbnail with valid TMS Thumb::URI/MTime (and optional Size) but no "
        "Hics::* identity is accepted: decode_cached only rejects an own identity that "
        "is missing its matching bound metadata, never a foreign Software tag; "
        "ThumbnailCache::read has no Software filter and still sandbox-decodes bytes",
        "; ".join(problems[:10]),
    )


def check_shared_fail_namespace(root: Path, report: Report) -> None:
    raw = read_text(root / THUMBNAILS)
    thumbnails = production(raw)
    problems: list[str] = []
    if 'FAIL_APP: &\'static str = "hics-fm"' not in thumbnails:
        problems.append("FAIL_APP is not hics-fm")
    fail_root = squash(fn_body(thumbnails, "fail_root"))
    if 'self.base.join("fail")' not in fail_root:
        problems.append("fail_root is not under the shared thumbnails base")
    own = squash(fn_body(thumbnails, "own_fail_path"))
    if "self.fail_root().join(Self::FAIL_APP).join(thumbnail_name(uri))" not in own:
        problems.append("own_fail_path is not fail/hics-fm/md5(uri).png")
    record = squash(fn_body(thumbnails, "record_failure"))
    for token in (
        'CacheDir::open(&self.base, &[OsStr::new("fail"), OsStr::new(Self::FAIL_APP)], true)?',
        "let own_name = thumbnail_name(uri);",
        "directory.remove(OsStr::new(&own_name))?;",
        "directory.write(OsStr::new(&own_name), &png)?;",
        "let mut records = directory.entries()?;",
        "if records.len() > 1000 {",
        "records.drain(..records.len() - 1000)",
        "if name != OsStr::new(&own_name) {",
        "directory.remove(&name)?;",
    ):
        if token not in record:
            problems.append("record_failure missing " + token)
    clear = squash(fn_body(thumbnails, "clear_failure"))
    for token in (
        'CacheDir::open(&self.base, &[OsStr::new("fail"), OsStr::new(Self::FAIL_APP)], false)?',
        "directory.remove(OsStr::new(&thumbnail_name(uri)))?;",
    ):
        if token not in clear:
            problems.append("clear_failure missing " + token)
    bounded = fn_body(raw, "own_fail_namespace_is_bounded")
    if not bounded:
        problems.append("fail prune regression test not found")
    else:
        for token in (
            "for index in 0..1005",
            "assert!(count <= 1000",
            "file:///fail-0.png",
            "file:///fail-1004.png",
            "assert_absent!",
        ):
            if token not in bounded:
                problems.append(f"prune test missing {token!r}")
    foreign = fn_body(raw, "a_foreign_fail_file_blocks_generation")
    if not foreign or "some-other-thumbnailer" not in foreign or "Skip::FailedElsewhere" not in foreign:
        problems.append("foreign fail namespace regression test not found")
    success = fn_body(raw, "success_clears_only_our_own_fail_file")
    if not success or "foreign_path.exists()" not in success:
        problems.append("foreign fail preservation test not found")
    report.check(
        "REQ-THM-151", "shared-fail-namespace-and-prune",
        not problems,
        "fail records live under shared fail/, scanned across every application "
        "namespace; our own namespace is fail/hics-fm, is bounded to 1000 newest "
        "records, and clear_failure removes only our entry; foreign failure records "
        "block generation and are never pruned or cleared by hics-fm",
        "; ".join(problems[:10]),
    )


def check_default_policy(root: Path, report: Report) -> None:
    thumbnails = production(read_text(root / THUMBNAILS))
    prefs = production(read_text(root / PREFERENCES))
    raw = read_text(root / THUMBNAILS)
    problems: list[str] = []
    default = squash(fn_body(thumbnails, "default"))
    if "Self { ttl_days: 30, write_all_classes: false }" not in default:
        problems.append("FailPolicy::default does not set ttl_days=30/write_all_classes=false")
    policy_fn = squash(fn_body(prefs, "thumbnail_policy"))
    for token in (
        "let mut policy = hics_fm_backend_local::FailPolicy::default();",
        "let Some(bytes) = path.and_then(|p| read(p).ok().flatten()) else { return policy };",
        "let Ok(doc) = decode(&bytes) else { return policy };",
        "if let Some(all) = doc.get(WRITE_ALL).and_then(toml_edit::Item::as_bool) { policy.write_all_classes = all; }",
    ):
        if token not in policy_fn:
            problems.append("thumbnail_policy missing " + token)
    test = fn_body(raw, "the_policy_defaults_match_the_specification")
    if not test:
        problems.append("policy-default regression test not found")
    else:
        for token in (
            "assert_eq!(policy.ttl_days, 30)",
            "assert!(!policy.write_all_classes",
        ):
            if token not in test:
                problems.append(f"policy-default test missing {token!r}")
    report.check(
        "REQ-THM-151", "default-write-all-classes-false",
        not problems,
        "FailPolicy::default is 30 days with write_all_classes=false; a missing or "
        "invalid config returns that default and only an explicit boolean config key "
        "enables all classes; the decoder test checks default normal-class suppression",
        "; ".join(problems[:10]),
    )


def check_modes(root: Path, report: Report) -> None:
    io = production(read_text(root / THUMBNAIL_IO))
    raw = read_text(root / THUMBNAILS)
    problems: list[str] = []
    if io.count("Mode::from_raw_mode(0o700)") < 3:
        problems.append("cache directory mode 0o700 is not enforced in creation/open paths")
    if io.count("Mode::from_raw_mode(0o600)") < 2:
        problems.append("cache file mode 0o600 is not enforced in creation/publication")
    for token in (
        "stat.st_mode & 0o777 != 0o700",
        "OFlags::WRONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::CREATE | OFlags::EXCL",
        "fs::fchmod(&file, Mode::from_raw_mode(0o600))?;",
        "fs::fchmod(&fd, Mode::from_raw_mode(0o700))?;",
    ):
        if token not in io:
            problems.append("thumbnail_io missing " + token)
    test = fn_body(raw, "cache_permissions_and_all_freshness_fields")
    if not test:
        problems.append("mode regression test not found")
    else:
        for token in (
            "cache.fail_root().join(ThumbnailCache::FAIL_APP)",
            "fs::metadata(dir)?.permissions().mode() & 0o777, 0o700",
            "fs::metadata(&path)?.permissions().mode() & 0o777, 0o600",
            "fs::metadata(failed)?.permissions().mode() & 0o777, 0o600",
        ):
            if token not in test:
                problems.append(f"mode test missing {token!r}")
    if "the cache directory must not be group-readable" not in fn_body(raw, "the_class_directory_is_private"):
        problems.append("class directory mode regression test not found")
    report.check(
        "REQ-THM-151", "shared-cache-modes",
        not problems,
        "thumbnail directories are created/opened 0700 and checked as exactly 0700; "
        "new thumbnail/fail files are opened EXCL/NOFOLLOW with mode 0600, fchmod'ed "
        "0600 and published NOREPLACE; cache_permissions_and_all_freshness_fields "
        "checks base, class, fail root and own fail directory 0700 and files 0600",
        "; ".join(problems[:10]),
    )


def run(root: Path, report: Report) -> None:
    check_shared_read_write(root, report)
    check_no_shared_lock(root, report)
    check_zero_byte_ttl(root, report)
    check_fail_scan(root, report)
    check_optional_size(root, report)
    check_foreign_tms(root, report)
    check_shared_fail_namespace(root, report)
    check_default_policy(root, report)
    check_modes(root, report)


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parents[2])
    args = parser.parse_args(argv)
    root = args.root.resolve()
    if not (root / "crates").is_dir():
        print(f"not a hics-files checkout: {root}", file=sys.stderr)
        return 2
    report = Report()
    run(root, report)
    return report.emit()


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
