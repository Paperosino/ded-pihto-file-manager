#!/usr/bin/env python3
"""Independent acceptance for the governance block (REQ-ENG-034).

Checks the real Rust, C++ and clippy configuration without building anything:
  * production Rust outside the CLI never resolves a path from the process CWD:
    no env::current_dir / set_current_dir or relative fs/File path literals.
    Relative Path literals require a comparison or a pinned descriptor;
  * ``CacheDir::open`` rejects a relative cache root before traversing it;
  * MIME, trash, search, storage and Qt/App environment roots are filtered with
    ``is_absolute()`` and GLib user directories are guarded (directly, through a
    guarded helper, or by every caller);
  * ``shell_palette.cpp`` uses an absolute ``XDG_STATE_HOME`` or an absolute home
    fallback, never an unguarded relative ``homePath`` value;
  * ``remember_key`` rejects a non-absolute known-hosts path before writing;
  * ``clippy.toml`` disallows ``std::env::current_dir`` and the workspace
    enables ``clippy::disallowed_methods`` for every member.

Nothing is built or executed and no files are written.  ``--root`` may point at
another checkout.

Usage:  python3 -B qa/governance/eng_034.py [--root DIR] [--skip-self-test]
Exit:   0 every check passed, 1 at least one FAIL/GAP, 2 bad arguments.
"""
from __future__ import annotations

import argparse
from functools import lru_cache
import re
import sys
from pathlib import Path

IDS = ("REQ-ENG-034",)

GUARD_PATTERN = re.compile(
    r'is_absolute\s*\(|path_uri\s*\(|starts_with\s*\(\s*"/'
)

PATH_ENV_NAMES = (
    "HOME",
    "XDG_DATA_HOME",
    "XDG_CONFIG_HOME",
    "XDG_CACHE_HOME",
    "XDG_STATE_HOME",
    "XDG_RUNTIME_DIR",
    "XDG_DATA_DIRS",
    "HICS_FM_PREVIEW_HELPER",
    "HICS_FM_SMOKE_OUTPUT",
)
PATH_ENV_SITE = re.compile(
    r'\b(?:std::)?env::var(?:_os)?\s*\(\s*"('
    + "|".join(sorted(PATH_ENV_NAMES, key=len, reverse=True))
    + r')"\s*\)'
)
GLIB_SITE = re.compile(
    r"\b(?:gio::)?glib::user_(?:config|cache|data|runtime|special)_dir\s*\("
)

CWD_CALL = re.compile(r"\b(?:std::)?env::(?:current_dir|set_current_dir)\s*\(")
SET_CWD_CALL = re.compile(r"\bset_current_dir\s*\(")
PATH_CTOR = re.compile(r"\b(?:std::path::)?(?:Path::new|PathBuf::from)\s*\(")
FS_CALL = re.compile(r"\b(?:(?:std|tokio)::)?fs::([A-Za-z_]\w*)\s*\(")
FILE_CALL = re.compile(r"\b(?:(?:std|tokio)::fs::)?File::(?:open|create)\s*\(")

FS_FUNCS = {
    "read", "read_to_string", "write", "create_dir", "create_dir_all",
    "remove_file", "remove_dir", "remove_dir_all", "rename", "copy",
    "metadata", "symlink_metadata", "read_dir", "read_link", "hard_link",
    "set_permissions", "canonicalize", "try_exists", "exists", "open",
    "symlink",
}
TWO_PATH_FUNCS = {"rename", "copy", "hard_link", "symlink"}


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
            f"SUMMARY governance: {self.passes} PASS, {self.failures} FAIL/GAP; "
            f"{len(IDS)} ids covered",
            flush=True,
        )
        return 1 if self.failures else 0


def read_text(path: Path) -> str:
    try:
        return path.read_text(encoding="utf-8")
    except (OSError, UnicodeDecodeError):
        return ""


def compact(text: str) -> str:
    return re.sub(r"\s+", " ", text)


def line_of(text: str, position: int) -> int:
    return text.count("\n", 0, position) + 1


# ---------------------------------------------------------------------------
# Rust source stripping (comments and tests keep their byte positions)
# ---------------------------------------------------------------------------

def _skip_quoted(text: str, start: int, quote: str) -> int:
    i, n = start + 1, len(text)
    while i < n:
        if text[i] == "\\":
            i += 2
            continue
        if text[i] == quote:
            return i + 1
        i += 1
    return n


def rust_char_literal_end(text: str, start: int) -> int | None:
    i, n = start, len(text)
    if i + 1 >= n:
        return None
    if text[i + 1] == "\\":
        j = i + 2
        if j < n and text[j] == "u" and j + 1 < n and text[j + 1] == "{":
            end = text.find("}", j + 2)
            if end >= 0 and end + 1 < n and text[end + 1] == "'":
                return end + 2
            return None
        if j + 1 < n and text[j + 1] == "'":
            return j + 2
        return None
    if i + 2 < n and text[i + 2] == "'":
        return i + 3
    return None


def rust_raw_string_at(text: str, i: int) -> tuple[int, int, int] | None:
    """Return (content_start, content_end, next_index) for a Rust raw string."""
    n = len(text)
    if i > 0 and (text[i - 1].isalnum() or text[i - 1] == "_"):
        return None
    j = i
    if text.startswith("br", i):
        j = i + 2
    elif text[i] == "r":
        j = i + 1
    else:
        return None
    hashes = 0
    while j < n and text[j] == "#":
        hashes += 1
        j += 1
    if j >= n or text[j] != '"':
        return None
    start = j + 1
    delimiter = '"' + "#" * hashes
    end = text.find(delimiter, start)
    if end < 0:
        return start, n, n
    return start, end, end + len(delimiter)


def cpp_raw_string_at(text: str, i: int) -> tuple[int, int, int] | None:
    n = len(text)
    if not text.startswith('R"', i):
        return None
    if i > 0 and (text[i - 1].isalnum() or text[i - 1] == "_"):
        return None
    j = i + 2
    delimiter = []
    while j < n and text[j] not in '("\n\r':
        delimiter.append(text[j])
        j += 1
    if j >= n or text[j] != "(":
        return None
    start = j + 1
    close = ")" + "".join(delimiter) + '"'
    end = text.find(close, start)
    if end < 0:
        return start, n, n
    return start, end, end + len(close)


def strip_rust_comments(text: str) -> str:
    """Blank // and nested /* */ comments while preserving positions and strings."""
    chars = list(text)
    i, n = 0, len(text)
    while i < n:
        if text.startswith("//", i):
            j = text.find("\n", i)
            if j < 0:
                j = n
            for k in range(i, j):
                if chars[k] not in "\n\r":
                    chars[k] = " "
            i = j
            continue
        if text.startswith("/*", i):
            depth, j = 1, i + 2
            while j < n and depth:
                if text.startswith("/*", j):
                    depth += 1
                    j += 2
                elif text.startswith("*/", j):
                    depth -= 1
                    j += 2
                else:
                    j += 1
            for k in range(i, j):
                if chars[k] not in "\n\r":
                    chars[k] = " "
            i = j
            continue
        raw = rust_raw_string_at(text, i)
        if raw:
            i = raw[2]
            continue
        if text[i] == '"':
            i = _skip_quoted(text, i, '"')
            continue
        if text[i] == "'":
            end = rust_char_literal_end(text, i)
            i = end if end else i + 1
            continue
        i += 1
    return "".join(chars)


def strip_c_like_comments(text: str) -> str:
    chars = list(text)
    i, n = 0, len(text)
    while i < n:
        if text.startswith("//", i):
            j = text.find("\n", i)
            if j < 0:
                j = n
            for k in range(i, j):
                if chars[k] not in "\n\r":
                    chars[k] = " "
            i = j
            continue
        if text.startswith("/*", i):
            j = text.find("*/", i + 2)
            j = n if j < 0 else j + 2
            for k in range(i, j):
                if chars[k] not in "\n\r":
                    chars[k] = " "
            i = j
            continue
        raw = cpp_raw_string_at(text, i)
        if raw:
            i = raw[2]
            continue
        if text[i] in ('"', "`"):
            i = _skip_quoted(text, i, text[i])
            continue
        if text[i] == "'":
            if i > 0 and (text[i - 1].isalnum() or text[i - 1] == "_"):
                i += 1
                continue
            i = _skip_quoted(text, i, "'")
            continue
        i += 1
    return "".join(chars)


def find_matching_delimiter(text: str, open_index: int,
                            single_string: bool = False) -> int:
    pairs = {"(": ")", "[": "]", "{": "}"}
    if open_index < 0 or open_index >= len(text):
        return -1
    open_ch = text[open_index]
    close_ch = pairs.get(open_ch)
    if close_ch is None:
        return -1
    depth, i, n = 0, open_index, len(text)
    while i < n:
        if text.startswith("//", i):
            j = text.find("\n", i)
            i = n if j < 0 else j + 1
            continue
        if text.startswith("/*", i):
            j = text.find("*/", i + 2)
            i = n if j < 0 else j + 2
            continue
        raw = rust_raw_string_at(text, i)
        if raw:
            i = raw[2]
            continue
        c = text[i]
        if c == '"':
            i = _skip_quoted(text, i, '"')
            continue
        if c == "`":
            i = _skip_quoted(text, i, "`")
            continue
        if c == "'":
            if single_string:
                i = _skip_quoted(text, i, "'")
            else:
                end = rust_char_literal_end(text, i)
                i = end if end else i + 1
            continue
        if c == open_ch:
            depth += 1
        elif c == close_ch:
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
        open_index = text.find("{", match.start())
        close = find_matching_delimiter(text, open_index)
        if close < 0:
            break
        block = text[match.start():close + 1]
        blank = "".join("\n" if ch == "\n" else " " for ch in block)
        text = text[:match.start()] + blank + text[close + 1:]
    return text


TEST_ATTRIBUTE = re.compile(
    r"#\[\s*(?:[A-Za-z_]\w*::)*test(?:\s*\([^]]*\))?\s*\]"
)


def strip_test_functions(text: str) -> str:
    """Blank #[test]/#[tokio::test] function bodies outside cfg(test) modules."""
    out: list[str] = []
    last, i, n = 0, 0, len(text)
    while i < n:
        if text.startswith("//", i):
            j = text.find("\n", i)
            i = n if j < 0 else j + 1
            continue
        if text.startswith("/*", i):
            j = text.find("*/", i + 2)
            i = n if j < 0 else j + 2
            continue
        raw = rust_raw_string_at(text, i)
        if raw:
            i = raw[2]
            continue
        if text[i] == '"':
            i = _skip_quoted(text, i, '"')
            continue
        if text[i] == "'":
            end = rust_char_literal_end(text, i)
            i = end if end else i + 1
            continue
        if text.startswith("#[", i):
            close = find_matching_delimiter(text, i + 1)
            if close > i:
                attribute = text[i:close + 1]
                if TEST_ATTRIBUTE.fullmatch(attribute):
                    fn_match = re.search(
                        r"\b(?:async\s+)?fn\s+[A-Za-z_]\w*", text[close + 1:]
                    )
                    if fn_match:
                        signature_end = close + 1 + fn_match.end()
                        brace = text.find("{", signature_end)
                        if brace >= 0:
                            end = find_matching_delimiter(text, brace)
                            if end > brace:
                                block = text[i:end + 1]
                                out.append(text[last:i])
                                out.append("".join(
                                    "\n" if ch == "\n" else " " for ch in block
                                ))
                                last = end + 1
                                i = end + 1
                                continue
                i = close + 1
                continue
        i += 1
    out.append(text[last:])
    return "".join(out)


def production_rust(text: str) -> str:
    return strip_test_modules(strip_test_functions(strip_rust_comments(text)))


# ---------------------------------------------------------------------------
# Rust function/argument helpers
# ---------------------------------------------------------------------------

@lru_cache(maxsize=1024)
def function_ranges(text: str) -> list[tuple[str, int, int, str]]:
    """Return (name, start, end, body) for every function definition."""
    out: list[tuple[str, int, int, str]] = []
    for match in re.finditer(r"\bfn\s+([A-Za-z_]\w*)", text):
        paren = text.find("(", match.end())
        if paren < 0:
            continue
        gap = text[match.end():paren]
        if len(gap) > 300 or "{" in gap or ";" in gap:
            continue
        pclose = find_matching_delimiter(text, paren)
        if pclose < 0:
            continue
        brace = text.find("{", pclose + 1)
        if brace < 0:
            continue
        if ";" in text[pclose + 1:brace]:
            continue
        close = find_matching_delimiter(text, brace)
        if close < 0:
            continue
        out.append((match.group(1), match.start(), close, text[brace:close + 1]))
    return out


def fn_body(text: str, name: str) -> str:
    for fn_name, _start, _end, body in function_ranges(text):
        if fn_name == name:
            return body
    return ""


def enclosing_function(ranges: list[tuple[str, int, int, str]],
                       position: int) -> tuple[str, int, int, str] | None:
    best = None
    for item in ranges:
        name, start, end, body = item
        if start <= position <= end:
            if best is None or (end - start) < (best[2] - best[1]):
                best = (name, start, end, body)
    return best


def split_arguments(text: str, open_index: int) -> list[str]:
    args: list[str] = []
    if open_index < 0 or open_index >= len(text) or text[open_index] != "(":
        return args
    start, depth = open_index + 1, 0
    i, n = start, len(text)
    while i < n:
        if text.startswith("//", i):
            j = text.find("\n", i)
            i = n if j < 0 else j + 1
            continue
        if text.startswith("/*", i):
            j = text.find("*/", i + 2)
            i = n if j < 0 else j + 2
            continue
        raw = rust_raw_string_at(text, i)
        if raw:
            i = raw[2]
            continue
        c = text[i]
        if c == '"':
            i = _skip_quoted(text, i, '"')
            continue
        if c == "'":
            end = rust_char_literal_end(text, i)
            i = end if end else i + 1
            continue
        if c in "([{":
            depth += 1
        elif c in ")]}":
            if c == ")" and depth == 0:
                args.append(text[start:i])
                return args
            depth -= 1
        elif c == "," and depth == 0:
            args.append(text[start:i])
            start = i + 1
        i += 1
    return args


def literal_value(expr: str) -> str | None:
    """Return the decoded text when ``expr`` is a string/Path literal."""
    s = expr.strip()
    while s.startswith("&"):
        s = s[1:].strip()
    wrapper = re.fullmatch(
        r"(?:std::path::)?(?:Path::new|PathBuf::from|"
        r"(?:std::ffi::)?OsStr::new|OsString::from)\s*\(\s*(.*?)\s*\)",
        s, re.S,
    )
    if wrapper:
        s = wrapper.group(1).strip()
        while s.startswith("&"):
            s = s[1:].strip()
    raw = re.fullmatch(r'(?:b)?r(?P<h>#*)"(?P<raw>.*)"(?P=h)', s, re.S)
    if raw:
        return raw.group("raw")
    plain = re.fullmatch(r'b?"(?P<esc>(?:[^"\\]|\\.)*)"', s, re.S)
    if plain:
        return plain.group("esc")
    return None


# ---------------------------------------------------------------------------
# Production file inventory
# ---------------------------------------------------------------------------

@lru_cache(maxsize=1)
def production_files(root: Path) -> list[tuple[str, str]]:
    """Production Rust in every workspace crate except the CLI (CWD contract)."""
    files: list[tuple[str, str]] = []
    base = root / "crates"
    if not base.is_dir():
        return files
    for path in sorted(base.rglob("*.rs")):
        rel = path.relative_to(root)
        if len(rel.parts) < 4 or rel.parts[0] != "crates" or rel.parts[2] != "src":
            continue
        crate = rel.parts[1]
        if crate == "hics-fm-cli":
            continue
        if any(part in ("tests", "examples") for part in rel.parts):
            continue
        name = path.name
        if name.endswith("_tests.rs") or name.endswith("_test.rs") or name == "tests.rs":
            continue
        text = production_rust(read_text(path))
        if text.strip():
            files.append((str(rel), text))
    return files


# ---------------------------------------------------------------------------
# CWD-relative path oracle
# ---------------------------------------------------------------------------

def tight(text: str) -> str:
    return re.sub(r"\s+", "", text)


def contextual_literal(text: str, pos: int, value: str) -> bool:
    """Only comparisons and reviewed descriptor consumers, never a path allowlist."""
    fn = enclosing_function(function_ranges(text), pos)
    if not fn:
        return False
    _, start, end, _ = fn
    before, tail = compact(text[start:pos]), tight(text[pos:end])
    whole = compact(text[start:end])
    source = tight(text)
    if re.search(r"\bif \w+ == $", before) and tail.startswith(f'Path::new("{value}"){{'):
        return True
    if value == "disk/by-uuid":
        return (
            before.endswith("let folder = ")
            and 'resolution::endpoint(Path::new("/dev"),' in before
            and tail.startswith('Path::new("disk/by-uuid");letrows=resolution::retry(||{fs::openat2(&dev,folder,')
            and 'device_path(&dev,&folder.join(' in tail
            and 'fs::openat2(dev,path,' in tight(fn_body(text, "device_path"))
            and len(re.findall(r"\bfolder\b", whole)) == 3
        )
    if value != ".":
        return False
    if before.endswith("return open_at( &held, "):
        return (tail.startswith('Path::new("."),flags|OFlags::DIRECTORY,WALK|ResolveFlags::NO_XDEV,);')
                and "fs::openat2(dir,name," in tight(fn_body(text, "open_at")))
    if before.endswith("let mut queue = vec!["):
        return ('file::Target::new(path)?.into_owned()' in before
                and 'root: target.directory()?' in before
                and tail.startswith('PathBuf::from(".")];')
                and 'whileletSome(folder)=queue.pop(){letdir=file::open_at(&plan.root,&folder,' in tail
                and 'iffolder==Path::new("."){PathBuf::from(name)}else{folder.join(name)}' in tail
                and 'child(&plan.root,&relative)' in tail
                and 'file::open_at(dir,relative,' in tight(fn_body(text, "child"))
                and len(re.findall(r"\bfolder\b", whole)) == 4
                and len(re.findall(r"\bqueue\b", whole)) == 3)
    if 'path.strip_prefix("/")' not in before or 'Component::ParentDir' not in before:
        return False
    if before.endswith('let name = if relative.as_os_str().is_empty() { '):
        return (tail.startswith('Path::new(".")}else{relative};')
                and len(re.findall(r"\bname\b", whole)) == 2
                and (('root: &File' in before and 'fs::openat2(root,name,' in tail)
                     or ('letroot=fs::open("/",' in tail and 'fs::openat2(&root,name,' in tail)))
    if before.endswith('let relative = if relative.as_os_str().is_empty() { '):
        return (tail == 'Path::new(".")}else{relative};letroot=resolution::endpoint(Path::new("/"),OFlags::PATH|OFlags::DIRECTORY)?;Ok(Self{root,relative:Cow::Borrowed(relative)})'
                and source.count('self.relative') == 4
                and source.count('open_at(&self.root,&self.relative,') == 2
                and 'reopen(&self.root,&self.relative,self.lookup()?,WALK)' in source
                and 'fs::openat2(dir,name,' in tight(fn_body(text, "open_at")))
    return (before.endswith('let relative = if rel.as_os_str().is_empty() { ')
            and 'File::from(fs::open("/",DIR,Mode::empty())?)' in tight(before)
            and tail == 'PathBuf::from(".")}else{rel.to_owned()};Ok(Self{root,relative})'
            and source.count('self.relative') == 1
            and 'confined(&self.root,self.relative.as_path(),' in source
            and 'fs::openat2(dir,name,' in tight(fn_body(text, "confined")))


def profile_valid(text: str, storage: bool = False) -> bool:
    new = tight(fn_body(text, "new"))
    env = tight(fn_body(text, "from_environment"))
    roots = ('[&config,&cache,&data,&state].into_iter().chain(runtime.iter())'
             if storage else '[&config,&cache]')
    return (
        'forrootin' + roots + '{if!root.is_absolute()||root.components().any(' in new
        and 'Component::ParentDir){returnErr(' in new
        and 'env::var_os(key).map(PathBuf::from).filter(|p|p.is_absolute())' in env
        and 'env::var_os("HOME").map(PathBuf::from).filter(|p|p.is_absolute())' in env
        and 'Self::new(root("XDG_CONFIG_HOME",".config")?,root("XDG_CACHE_HOME",".cache")?' in env
        and (not storage or ('root("XDG_DATA_HOME",".local/share")?' in env
             and 'env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|p|p.is_absolute())' in env))
    )


def pinned_root(files: dict[str, str]) -> bool:
    resolution = files.get("crates/hics-fm-vfs/src/resolution.rs", "")
    lease = files.get("crates/hics-fm-vfs/src/mounts/lease.rs", "")
    return (
        tight(fn_body(lease, 'open')).startswith('{letparent=endpoint(base,DIRECTORY)?;private(&parent,uid)?;')
        and 'below_root(&namespace_root()?,path,flags)' in tight(fn_body(resolution, 'endpoint'))
        and 'fs::openat2(fs::CWD,c"/",' in tight(fn_body(resolution, 'namespace_root'))
        and 'letrelative=path.strip_prefix("/").map_err(|_|rustix::io::Errno::INVAL)?;' in tight(fn_body(resolution, 'below_root'))
        and 'fs::openat2(root,name,' in tight(fn_body(resolution, 'below_root'))
    )


def home_consumers(files: dict[str, str]) -> bool:
    """Raw HOME bytes are not a path. Require validation at every conversion."""
    prefix = 'crates/hics-fm-qt/src/'
    def body(unit: str, name: str) -> str:
        return tight(fn_body(files.get(prefix + unit + '.rs', ''), name))
    uses = {
        'view_store': ('memory_default', 'important_places(home_bytes().as_deref(),&[])'),
        'places': ('snapshot', 'system_rows(home.as_deref(),&body,&locale)'),
        'model/templates': ('directory', 'template_directory(&home,&body)'),
        'important_places_watch': ('environment', 'home_bytes().filter(|bytes|super::path_uri(bytes).is_some())'),
    }
    loc = 'view_store/locations'
    return (
        sum(len(re.findall(r'\bhome_bytes\b', text)) for text in files.values()) == 6
        and all('home_bytes()' in body(unit, name) and call in body(unit, name)
                for unit, (name, call) in uses.items())
        and body(loc, 'home_bytes') == (
            '{usestd::os::unix::ffi::OsStrExt;std::env::var_os("HOME").map(|home|home.as_bytes().to_vec())}'
        )
        and all(len(re.findall(r'\bhome\b', fn_body(files[prefix + unit + '.rs'], name))) == expected
                for unit, name, expected in (('places', 'snapshot', 2), ('model/templates', 'directory', 3)))
        and 'if!bytes.starts_with(b"/"){returnNone;}' in body(loc, 'path_uri')
        and 'from_absolute_bytes(trim_path(bytes))' in body(loc, 'path_uri')
        and body(loc, 'important_places').startswith('{lethome=home.filter(|home|path_uri(home).is_some());')
        and 'home.filter(|home|view_store::path_uri(home).is_some())' in body('places', 'system_rows')
        and body('model/templates', 'template_directory').startswith('{lethome_uri=crate::view_store::path_uri(home)?;')
    )


def scan_cwd_relative(text: str) -> list[tuple[int, str, str]]:
    """Find CWD-relative path resolution in already stripped production Rust."""
    findings: list[tuple[int, str, str]] = []
    cwd_spans: list[tuple[int, int]] = []
    for match in CWD_CALL.finditer(text):
        cwd_spans.append((match.start(), match.end()))
        findings.append((line_of(text, match.start()), "env current_dir",
                         match.group(0)[:80]))
    for match in SET_CWD_CALL.finditer(text):
        if any(start <= match.start() < end for start, end in cwd_spans):
            continue
        findings.append((line_of(text, match.start()), "set_current_dir",
                         match.group(0)[:80]))
    for match in PATH_CTOR.finditer(text):
        args = split_arguments(text, match.end() - 1)
        if not args:
            continue
        value = literal_value(args[0])
        if value is not None and not value.startswith("/"):
            if contextual_literal(text, match.start(), value):
                continue
            findings.append((line_of(text, match.start()),
                             "relative Path literal", args[0].strip()[:80]))
    for match in FS_CALL.finditer(text):
        name = match.group(1)
        if name not in FS_FUNCS:
            continue
        args = split_arguments(text, match.end() - 1)
        positions = [0]
        if name in TWO_PATH_FUNCS:
            positions.append(1)
        for position in positions:
            if position >= len(args):
                continue
            value = literal_value(args[position])
            if value is not None and not value.startswith("/"):
                findings.append((line_of(text, match.start()),
                                 f"relative fs::{name} path",
                                 args[position].strip()[:80]))
    for match in FILE_CALL.finditer(text):
        args = split_arguments(text, match.end() - 1)
        if not args:
            continue
        value = literal_value(args[0])
        if value is not None and not value.startswith("/"):
            findings.append((line_of(text, match.start()),
                             "relative File path", args[0].strip()[:80]))
    return findings


def has_abs_filter(body: str, variable: str) -> bool:
    """True when ``variable`` is filtered by a ``filter(...is_absolute())``."""
    text = compact(body)
    pattern = (
        r'"' + re.escape(variable) + r'"[^;]{0,400}?'
        r"filter\(\s*\|[^|]+\|\s*[^)]*is_absolute\(\)\s*\)"
    )
    return re.search(pattern, text) is not None


# ---------------------------------------------------------------------------
# Guarded-site oracle (direct, transitive helper, or every caller)
# ---------------------------------------------------------------------------

CallInstance = tuple[str, str, int, str, bool]


def guard_sites(files: list[tuple[str, str]], site_pattern: re.Pattern[str],
                guard_pattern: re.Pattern[str]) -> tuple[int, list[str]]:
    parsed: dict[str, tuple[str, list[tuple[str, int, int, str]], set[str]]] = {}
    instances: list[CallInstance] = []
    for rel, text in files:
        ranges = function_ranges(text)
        guarded: set[str] = set()
        for name, _start, _end, body in ranges:
            if guard_pattern.search(body):
                guarded.add(name)
        changed = True
        while changed:
            changed = False
            for name, _start, _end, body in ranges:
                if name in guarded:
                    continue
                for helper in list(guarded):
                    call = r"(?:\b[A-Za-z_]\w*::)*\b" + re.escape(helper) + r"\s*\("
                    if re.search(call, body):
                        guarded.add(name)
                        changed = True
                        break
        parsed[rel] = (text, ranges, guarded)
        for name, start, _end, body in ranges:
            instances.append((rel, name, start, body, name in guarded))

    findings: list[str] = []
    site_count = 0
    for rel, (text, ranges, guarded) in parsed.items():
        for match in site_pattern.finditer(text):
            site_count += 1
            enclosing = enclosing_function(ranges, match.start())
            if enclosing is None:
                window = text[max(0, match.start() - 600):match.end() + 800]
                if guard_pattern.search(window):
                    continue
                findings.append(
                    f"{rel}:{line_of(text, match.start())}: "
                    "site has no nearby absolute-path guard"
                )
                continue
            name, start, _end, _body = enclosing
            if site_pattern is PATH_ENV_SITE:
                if rel.endswith('/view_store/locations.rs') and name == 'home_bytes':
                    if home_consumers(dict(files)):
                        continue
                    findings.append(f"{rel}: unvalidated home_bytes consumer")
                    continue
                if rel.endswith('/mount_runtime.rs') and name == 'root':
                    if (tight(_body) == (
                        '{letbase=PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR").ok_or(io::ErrorKind::NotFound)?);'
                        'Root::open(&base,rustix::process::getuid().as_raw(),create)}'
                    ) and pinned_root(dict(files))):
                        continue
                    findings.append(f"{rel}: unvalidated mount runtime")
                    continue
            if name in guarded:
                continue
            callers: list[tuple[str, str, bool]] = []
            call = r"(?:\b[A-Za-z_]\w*::)*\b" + re.escape(name) + r"\s*\("
            for rel2, name2, start2, body2, guarded2 in instances:
                if rel2 == rel and name2 == name and start2 == start:
                    continue
                if re.search(call, body2):
                    callers.append((rel2, name2, guarded2))
            if callers and all(caller[2] for caller in callers):
                continue
            findings.append(
                f"{rel}:{line_of(text, match.start())}: {name} lacks an "
                f"absolute-path guard (callers={[f'{r}:{n}' for r, n, _ in callers][:5]})"
            )
    return site_count, findings


# ---------------------------------------------------------------------------
# Individual checks
# ---------------------------------------------------------------------------

def check_clippy_config(root: Path, report: Report) -> None:
    clippy_text = read_text(root / "clippy.toml")
    cargo_text = read_text(root / "Cargo.toml")
    detail_fail = "clippy configuration incomplete"
    try:
        import tomllib
        clippy = tomllib.loads(clippy_text)
        cargo = tomllib.loads(cargo_text)
    except Exception as exc:  # noqa: BLE001 - report the parser failure
        report.fail("REQ-ENG-034", "clippy-current-dir-disallowed",
                    f"{detail_fail}: {exc}")
        return
    methods = clippy.get("disallowed-methods", [])
    current = [
        entry for entry in methods
        if isinstance(entry, dict)
        and entry.get("path") == "std::env::current_dir"
        and isinstance(entry.get("reason"), str)
        and entry["reason"].strip()
    ]
    module = cargo.get("workspace", {}).get("lints", {}).get("clippy", {})
    deny = module.get("disallowed_methods") if isinstance(module, dict) else None
    members = cargo.get("workspace", {}).get("members", [])
    bad_members: list[str] = []
    overrides: list[str] = []
    for member in members:
        manifest = root / member / "Cargo.toml"
        try:
            data = tomllib.loads(read_text(manifest))
        except Exception:  # noqa: BLE001
            bad_members.append(f"{member}: unreadable")
            continue
        lints = data.get("lints", {})
        if not isinstance(lints, dict) or lints.get("workspace") is not True:
            bad_members.append(f"{member}: lints.workspace missing")
            continue
        clippy_lints = lints.get("clippy", {})
        if isinstance(clippy_lints, dict):
            level = clippy_lints.get("disallowed_methods")
            if level not in (None, "deny"):
                overrides.append(f"{member}: {level}")
    current_reason = current[0].get("reason") if current else None
    ok = (
        len(current) >= 1
        and deny == "deny"
        and len(members) >= 10
        and not bad_members
        and not overrides
    )
    report.check(
        "REQ-ENG-034", "clippy-current-dir-disallowed", ok,
        f"clippy.toml lists std::env::current_dir once with a REQ-ENG-034 "
        f"reason ({current_reason!r}); workspace.lints.clippy."
        f"disallowed_methods={deny!r}; all {len(members)} member manifests "
        f"inherit workspace lints with no allow/warn override",
        f"clippy gate incomplete: current_dir_entries={len(current)} deny={deny!r} "
        f"members={len(members)} bad_members={bad_members[:5]} "
        f"overrides={overrides[:5]}",
    )


def check_core_cwd_paths(root: Path, report: Report) -> None:
    files = production_files(root)
    findings: list[str] = []
    for rel, text in files:
        for line, kind, detail in scan_cwd_relative(text):
            findings.append(f"{rel}:{line}: {kind}: {detail}")
    ok = not findings and len(files) >= 40
    report.check(
        "REQ-ENG-034", "no-cwd-relative-paths-in-core", ok,
        f"scanned {len(files)} production Rust files in non-CLI crates after "
        f"removing comments and tests: no env::current_dir/set_current_dir, no "
        f"unguarded relative Path literal and no relative literal "
        f"passed to fs/File path APIs",
        f"non-CLI production Rust resolves CWD-relative paths: files={len(files)} "
        f"findings={findings[:12]}",
    )


def check_cache_dir(root: Path, report: Report) -> None:
    rel = "crates/hics-fm-backend-local/src/thumbnail_io.rs"
    text = production_rust(read_text(root / rel))
    body = compact(fn_body(text, "open"))
    guard = body.find("if !base.is_absolute()")
    error = body.find("cache.relative_root", guard) if guard >= 0 else -1
    traversal = body.find('crate::namespace::absolute(b"/"')
    ok = (
        guard >= 0
        and error > guard
        and traversal > guard
        and 'if !base.is_absolute() { return Err(invalid("cache.relative_root")); }' in body
    )
    report.check(
        "REQ-ENG-034", "cache-dir-rejects-relative-base", ok,
        f"{rel}: CacheDir::open rejects !base.is_absolute() with "
        f"invalid(\"cache.relative_root\") before opening the root descriptor "
        f"and traversing components",
        f"{rel}: CacheDir::open relative-root guard missing or after traversal: "
        f"guard={guard} error={error} root_open={traversal}",
    )


def check_mime_paths(root: Path, report: Report) -> None:
    rel = "crates/hics-fm-backend-local/src/mime.rs"
    body = fn_body(production_rust(read_text(root / rel)), "search_paths")
    text = compact(body)
    ok = (
        has_abs_filter(body, "XDG_DATA_HOME")
        and has_abs_filter(body, "HOME")
        and "XDG_DATA_DIRS" in body
        and "Path::new(dir).is_absolute()" in text
    )
    report.check(
        "REQ-ENG-034", "mime-search-paths-absolute", ok,
        f"{rel}: search_paths accepts XDG_DATA_HOME and HOME only through "
        f"filter(|...| is_absolute()), falls back to HOME/.local/share, and "
        f"keeps only absolute XDG_DATA_DIRS entries via Path::new(dir).is_absolute()",
        f"{rel}: search_paths absolute filter missing: " f"body_len={len(body)} "
        f"xdg_data_home={has_abs_filter(body, 'XDG_DATA_HOME')} "
        f"home={has_abs_filter(body, 'HOME')} "
        f"data_dirs={'Path::new(dir).is_absolute()' in text}",
    )


def check_trash_paths(root: Path, report: Report) -> None:
    rel = "crates/hics-fm-backend-local/src/trash/location.rs"
    unit = production_rust(read_text(root / rel))
    body = fn_body(unit, "environment_data_home")
    install = tight(fn_body(unit, "install_data_home"))
    trash = production_rust(read_text(root / "crates/hics-fm-backend-local/src/trash.rs"))
    lexical = tight(fn_body(trash, "absolute_lexical"))
    mount = tight(fn_body(unit, "mount_point_of"))
    lexical_ok = (
        lexical.startswith('{letabsolute=ifpath.is_absolute(){path}else{returnNone};')
        and 'forpartinabsolute.components(){matchpart{' in lexical
        and 'Component::ParentDir=>{parts.pop();}' in lexical
        and 'letmutout=PathBuf::from("/");forpartinparts{out.push(part);}Some(out)}' in lexical
        and 'letpath=absolute_lexical(path)?;' in mount
    )
    ok = (lexical_ok and has_abs_filter(body, "XDG_DATA_HOME") and has_abs_filter(body, "HOME")
          and 'if!path.is_absolute()||' in install and 'returnErr(' in install
          and install.index('returnErr(') < install.find('DATA_HOME.set(path)')
          and 'DATA_HOME.get().cloned()' in fn_body(unit, "data_home"))
    report.check(
        "REQ-ENG-034", "trash-data-home-absolute", ok,
        f"{rel}: data_home uses XDG_DATA_HOME only when non-empty and absolute, "
        f"and falls back to HOME only when HOME is non-empty and absolute",
        f"{rel}: data_home absolute filter missing: lexical_ok={lexical_ok} body_len={len(body)} "
        f"xdg_data_home={has_abs_filter(body, 'XDG_DATA_HOME')} "
        f"home={has_abs_filter(body, 'HOME')}",
    )


def check_search_paths(root: Path, report: Report) -> None:
    lib = production_rust(read_text(root / "crates/hics-fm-search/src/lib.rs"))
    saved = production_rust(read_text(root / "crates/hics-fm-search/src/saved.rs"))
    recent = production_rust(read_text(root / "crates/hics-fm-search/src/recent.rs"))
    settings = fn_body(lib, "settings")
    private = fn_body(lib, "private_cache")
    exclusions = fn_body(lib, "exclusions")
    profile = production_rust(read_text(root / "crates/hics-fm-search/src/profile.rs"))
    data = fn_body(recent, "data_root")
    conditions = {
        "profile": profile_valid(profile),
        "lib::settings": 'state_directory(&paths.config.join("hics-fm"),false)' in tight(settings),
        "lib::private_cache": (
            'letbase=&paths.cache;' in tight(private)
            and 'state_directory(&dir,true)?' in tight(private)
        ),
        "lib::exclusions": all(
            has_abs_filter(exclusions, name)
            for name in ("XDG_CACHE_HOME", "XDG_RUNTIME_DIR", "HOME", "XDG_DATA_HOME")
        ),
        "saved::list+update": all(
            'paths.config.join("hics-fm")' in fn_body(saved, name)
            for name in ("list", "update_until")
        ),
        "recent::recent": (
            has_abs_filter(data, "XDG_DATA_HOME") and has_abs_filter(data, "HOME")
            and 'letdata=data_root()?;letdirectory=record::directory(&data,false);' in tight(fn_body(recent, "recent"))
        ),
    }
    failed = [name for name, ok in conditions.items() if not ok]
    report.check(
        "REQ-ENG-034", "search-env-roots-absolute", not failed,
        "hics-fm-search checks is_absolute() for HOME, XDG_CONFIG_HOME, "
        "XDG_CACHE_HOME, XDG_DATA_HOME and XDG_RUNTIME_DIR in settings, "
        "private_cache, exclusions, saved::list/update_until and recent::recent",
        f"hics-fm-search absolute environment guards missing: failed={failed}",
    )


def trust_roots(root: Path, auth: str) -> bool:
    profile = production_rust(read_text(root / "crates/hics-fm-storage/src/profile.rs"))
    resolution = production_rust(read_text(root / "crates/hics-fm-vfs/src/resolution.rs"))
    roots = tight(fn_body(auth, "roots"))
    return (
        profile_valid(profile, storage=True)
        and 'let home = PathBuf::from(std::env::var_os("HOME").ok_or(HostKey)?);' in compact(fn_body(auth, "roots"))
        and 'if!home.is_absolute(){returnErr(HostKey);}Ok((crate::profile::paths()?.data.join("hics-files"),home.join(".ssh")))' in roots
        and 'match state_directory(path, create)' in fn_body(auth, "directory")
        and 'matchbelow_root(&parent,path,flags)' in tight(fn_body(resolution, 'state_directory'))
        and 'fs::openat2(dir,NAME,' in tight(fn_body(auth, "open"))
        and pinned_root(dict(production_files(root)))
    )


def check_storage_env(root: Path, report: Report) -> None:
    bridge = production_rust(
        read_text(root / "crates/hics-fm-storage/src/native/bridge.rs")
    )
    auth = production_rust(
        read_text(root / "crates/hics-fm-storage/src/native/auth.rs")
    )
    root_fn = compact(fn_body(bridge, "root"))
    agent = compact(fn_body(auth, "agent"))
    hosts = production_rust(read_text(root / "crates/hics-fm-storage/src/native/auth/hosts.rs"))
    known = tight(fn_body(hosts, "known_keys"))
    bridge_ok = (
        'crate::profile::paths().map_err(std::io::Error::other)?.runtime.clone().ok_or(' in tight(root_fn)
        and "Root::open(&base," in root_fn
        and profile_valid(production_rust(read_text(root / "crates/hics-fm-storage/src/profile.rs")), storage=True)
        and pinned_root(dict(production_files(root)))
    )
    agent_ok = (
        agent.count('"SSH_AUTH_SOCK"') == 1
        and "connect_env" not in agent
        and agent.count("AgentClient::connect_uds") == 1
        and ('letsocket=std::env::var_os("SSH_AUTH_SOCK").ok_or(crate::StorageError::Agent)?;'
             'if!std::path::Path::new(&socket).is_absolute(){returnErr(crate::StorageError::Agent);}'
             'letmutagent=AgentClient::connect_uds(socket).await') in tight(agent)
    )
    known_ok = (
        trust_roots(root, hosts)
        and 'let(app,ssh)=roots(host)?;letdir=directory(&app,false)?;' in known
        and 'lookup(local.as_ref(),&ssh,host,port)' in known
        and 'directory(ssh,false)?' in tight(fn_body(hosts, "lookup"))
    )
    conditions = {
        "bridge::root": bridge_ok,
        "auth::agent": agent_ok,
        "auth::known_keys": known_ok,
    }
    failed = [name for name, ok in conditions.items() if not ok]
    report.check(
        "REQ-ENG-034", "storage-env-and-ssh-paths-absolute", not failed,
        "storage XDG_RUNTIME_DIR bridge root, SSH_AUTH_SOCK agent socket and "
        "known_hosts HOME/local paths are rejected when not absolute before use",
        f"storage environment/path guards missing: failed={failed} "
        f"bridge={bridge_ok} agent={agent_ok} known_keys={known_ok}",
    )


def check_glib_user_dirs(root: Path, report: Report) -> None:
    files = production_files(root)
    count, findings = guard_sites(files, GLIB_SITE, GUARD_PATTERN)
    ok = not findings and count >= 8
    report.check(
        "REQ-ENG-034", "glib-user-dirs-absolute", ok,
        f"all {count} GLib user directory call sites in production storage are "
        f"guarded by an is_absolute() check through the enclosing function, a "
        f"guarded helper, or every caller (routes, places, transfer, tls, "
        f"jump, auth, cloud mount)",
        f"GLib user directory guard audit failed: sites={count} "
        f"findings={findings[:10]}",
    )


def check_env_guards(root: Path, report: Report) -> None:
    files = production_files(root)
    count, findings = guard_sites(files, PATH_ENV_SITE, GUARD_PATTERN)
    ok = not findings and count >= 20
    report.check(
        "REQ-ENG-034", "path-environment-roots-absolute", ok,
        f"all {count} production env::var/var_os path roots (HOME, XDG_*, "
        f"preview helper, smoke output) are absolute-filtered directly, via a "
        f"guarded helper, or by every caller; the CLI crate is excluded because "
        f"CWD is part of its contract",
        f"path environment guard audit failed: sites={count} "
        f"findings={findings[:10]}",
    )


def check_qt_env_paths(root: Path, report: Report) -> None:
    qt = root / "crates" / "hics-fm-qt" / "src"
    view_store = production_rust(read_text(qt / "view_store.rs"))
    thumbnail = production_rust(read_text(qt / "thumbnail_runtime.rs"))
    properties = production_rust(read_text(qt / "properties.rs"))
    operations = production_rust(read_text(qt / "operations.rs"))
    bookmark = production_rust(read_text(qt / "bookmark_import.rs"))
    gvfs = production_rust(read_text(qt / "gvfs.rs"))
    navigation = production_rust(read_text(qt / "model" / "navigation.rs"))
    preview = production_rust(read_text(qt / "preview.rs"))
    app = production_rust(read_text(root / "crates" / "hics-fm-app" / "src" / "main.rs"))
    profile = production_rust(read_text(qt / "qt_profile.rs"))
    search = production_rust(read_text(root / "crates/hics-fm-search/src/profile.rs"))
    mounted = production_rust(read_text(root / "crates/hics-fm-backend-local/src/mounted_read/properties.rs"))
    state = fn_body(profile, "from_environment")
    gvfs_inner = tight(fn_body(gvfs, "open_inner"))
    gui = tight(fn_body(app, "run_gui"))
    views = tight(fn_body(view_store, "views_path"))
    conditions = {
        "profile": (
            profile_valid(search)
            and all(has_abs_filter(state, name) for name in ("XDG_STATE_HOME", "HOME"))
            and 'Self::new(SearchPaths::from_environment()' in state
            and 'if !state.is_absolute()' in fn_body(profile, "new")
            and 'return Err(' in fn_body(profile, "new")
            and tight(fn_body(search, "cache_root")) == '{&self.cache}'
            and tight(fn_body(search, "config_root")) == '{&self.config}'
            and tight(fn_body(profile, "state_root")) == '{&self.state}'
        ),
        "view_store::views_path": (
            'crate::qt_profile::current()?.search.config_root().join("hics-fm")' in views
            and 'name.components().count()==1' in views
            and 'ifvalid{Some(config.join(name))}' in views
        ),
        "thumbnail_runtime::ROOTS": (
            'letbase=crate::qt_profile::current()?.search.cache_root();Some((base.join("thumbnails"),base.join("hics-fm/thumbs")))' in tight(thumbnail)
        ),
        "properties::read_user_fields": (
            'inspect_fields(&parsed,expected,extra,profile.search.cache_root(),profile.search.config_root(),' in tight(properties)
            and 'fordirin[cache,config]{letbytes=dir.as_os_str().as_bytes();if!dir.is_absolute()||bytes.len()>=4096||parent.send(bytes)?!=bytes.len(){returnErr(invalid());}' in tight(mounted)
            and '&cache.join("hics-fm")' in fn_body(properties, "read_user_fields")
        ),
        "operations::journal_path": (
            'crate::qt_profile::current()' in fn_body(operations, "journal_path")
            and '.state_root();Ok(base.join("hics-fm/undo.jsonl"))' in tight(fn_body(operations, "journal_path"))
        ),
        "bookmark_import::read": (
            has_abs_filter(fn_body(bookmark, "read"), "XDG_DATA_HOME")
            and has_abs_filter(fn_body(bookmark, "read"), "HOME")
        ),
        "gvfs::open": (
            'open_inner(input, cx)' in fn_body(gvfs, "open")
            and gvfs_inner.count('"XDG_RUNTIME_DIR"') == 1
            and ('letroot=std::path::PathBuf::from('
                 'std::env::var_os("XDG_RUNTIME_DIR").ok_or(StorageError::NoBridge)?,);'
                 'if!root.is_absolute(){returnErr(StorageError::NoBridge);}'
                 'letpath=Path::new(OsStr::from_bytes(bytes));'
                 'ifpath.parent()!=Some(Path::new(&root).join("gvfs").as_path())'
                 '||path.file_name().is_none(){returnErr(StorageError::NoBridge);}') in gvfs_inner
        ),
        "model::home_location": (
            "HOME" in fn_body(navigation, "home_location")
            and "is_absolute()" in compact(fn_body(navigation, "home_location"))
        ),
        "model::go_home": (
            "HOME" in fn_body(navigation, "go_home")
            and "is_absolute()" in compact(fn_body(navigation, "go_home"))
        ),
        "preview::helper_path": (
            "HICS_FM_PREVIEW_HELPER" in fn_body(preview, "helper_path")
            and "path.is_absolute()" in compact(fn_body(preview, "helper_path"))
        ),
        "app::run_gui": (
            gui.count('"HICS_FM_SMOKE_OUTPUT"') == 1
            and gui.count("hics_fm_qt::smoke(") == 1
            and ('letoutput=std::env::var("HICS_FM_SMOKE_OUTPUT")?;'
                 'if!std::path::Path::new(&output).is_absolute(){'
                 'returnErr("smokeoutputmustbeabsolute".into());}'
                 'letexpected=std::env::var("HICS_FM_EXPECTED_ROWS")?.parse::<i32>()?;'
                 'hics_fm_qt::smoke(pinned,&QString::from(&output),expected)') in gui
        ),
    }
    failed = [name for name, ok in conditions.items() if not ok]
    report.check(
        "REQ-ENG-034", "qt-app-env-roots-absolute", not failed,
        "Qt view store, thumbnail roots, property cache, undo journal, bookmark "
        "import, GVFS bridge root, navigation HOME, preview helper and app smoke "
        "output all require absolute environment-derived paths",
        f"Qt/app environment absolute checks missing: failed={failed}",
    )


def check_palette_fallback(root: Path, report: Report) -> None:
    rel = "crates/hics-fm-hics/cpp/shell_palette.cpp"
    raw = read_text(root / rel)
    text = strip_c_like_comments(raw)
    match = re.search(
        r"HicsPalette::HicsPalette\s*\([^)]*\)\s*:\s*QObject\s*\([^)]*\)\s*\{",
        text,
    )
    if not match:
        report.fail("REQ-ENG-034", "palette-state-path-absolute",
                    f"{rel}: HicsPalette constructor not found")
        return
    open_index = text.find("{", match.start())
    close = find_matching_delimiter(text, open_index)
    body = compact(text[open_index:close + 1]) if close > open_index else ""
    direct_home_assignment = re.search(
        r"(?:state|m_path)\s*=\s*[^;]*QDir::homePath\s*\(\s*\)", body
    )
    ok = (
        'qEnvironmentVariable("XDG_STATE_HOME")' in body
        and "!QDir::isAbsolutePath(state)" in body
        and "QDir::isAbsolutePath(home)" in body
        and direct_home_assignment is None
        and 'state = QDir::isAbsolutePath(home) ? home + "/.local/state" : QString();' in body
        and 'if (!state.isEmpty()) m_path = schemePath(state);' in body
        and 'return state + "/hics/scheme.json";' in text
    )
    report.check(
        "REQ-ENG-034", "palette-state-path-absolute", ok,
        f"{rel}: HicsPalette takes XDG_STATE_HOME only when absolute; the "
        f"home fallback is used only when QDir::isAbsolutePath(home) is true, "
        f"and state/m_path is never assigned a bare QDir::homePath() value",
        f"{rel}: palette state fallback check failed: body_len={len(body)} "
        f"direct_home_assignment={bool(direct_home_assignment)}",
    )


def check_remember_key(root: Path, report: Report) -> None:
    rel = "crates/hics-fm-storage/src/native/auth/hosts.rs"
    auth = production_rust(read_text(root / rel))
    entry = tight(fn_body(auth, "remember_key"))
    remember = tight(fn_body(auth, "remember"))
    append = tight(fn_body(auth, "append"))
    ok = (
        trust_roots(root, auth)
        and entry == '{let(app,ssh)=roots(host)?;remember(&app,&ssh,host,port,key)}'
        and remember.startswith('{letdir=directory(app,true)?.ok_or(HostKey)?;')
        and 'append(&dir,local.as_ref(),line.as_bytes())' in remember
        and 'open(dir,OFlags::WRONLY|OFlags::APPEND,' in append
        and 'open(dir,OFlags::WRONLY|OFlags::CREATE|OFlags::EXCL,' in append
        and 'output.write_all(&record)' in append
    )
    report.check(
        "REQ-ENG-034", "remember-key-absolute-guard", ok,
        f"{rel}: remember_key checks host profile and HOME before creating the "
        "state directory and appending or exclusively creating known_hosts by fd",
        f"{rel}: remember_key host root validation or pinned write missing",
    )


# ---------------------------------------------------------------------------
# Self-test negative controls
# ---------------------------------------------------------------------------

def fd_mutations(files: dict[str, str]) -> list[str]:
    """Exercise all nine reviewed literals on in-memory copies of real inputs."""
    failed = []
    cases = (
        ('meta/src/file', r'fn lookup\(&self\) -> Result<File> \{', 'fn lookup(&self) -> Result<File> { std::fs::read(&self.relative);'),
        ('backend-archive/src/namespace', r'fs::openat2\(\s*dir,\s*name,', 'fs::openat2(fs::CWD, name,'),
        ('meta/src/file', r'fs::openat2\(dir, name,', 'fs::openat2(fs::CWD, name,'),
        ('meta/src/file', r'return open_at\(\s*&held,', 'return open_at(fs::CWD,'),
        ('meta/src/rename', r'file::open_at\(&plan.root, &folder,', 'file::open_at(fs::CWD, &folder,'),
        ('meta/src/rename', r'if folder == Path::new\("\."\)', 'if Path::new(".").exists()'),
        ('search/src/durable/directory', r'if path == Path::new\("meta.json"\)', 'if Path::new("meta.json").exists()'),
        ('storage/src/shares', r'fs::openat2\(\s*&root,\s*name,', 'fs::openat2(fs::CWD, name,'),
        ('vfs/src/mounts/volume', r'fs::openat2\(\s*&dev,\s*folder,', 'fs::openat2(fs::CWD, folder,'),
        ('vfs/src/resolution', r'fs::openat2\(\s*root,\s*name,', 'fs::openat2(fs::CWD, name,'),
        ('vfs/src/resolution', r'else \{ relative \};', 'else { relative }; std::fs::read(name);'),
    )
    for unit, pattern, substitute in cases:
        source = files.get(f'crates/hics-fm-{unit}.rs', '')
        altered, count = re.subn(pattern, substitute, source, count=1)
        if count != 1 or not scan_cwd_relative(altered):
            failed.append(f'{unit}: {pattern}')
    return failed


def root_mutations(root: Path, files: dict[str, str]) -> list[str]:
    """Remove a real guard while retaining neighbouring unrelated guards."""
    from unittest.mock import patch
    failed = []
    for check, unit, guard, replacement in (
        (check_trash_paths, 'backend-local/src/trash.rs', 'if path.is_absolute() { path }', 'if true { path }'),
        (check_trash_paths, 'backend-local/src/trash.rs', 'let mut out = PathBuf::from("/");', 'let mut out = PathBuf::from(".");'),
        (check_trash_paths, 'backend-local/src/trash/location.rs', 'absolute_lexical(path)?', 'path.to_path_buf()'),
        (check_storage_env, 'storage/src/native/auth.rs', 'connect_uds(socket)', 'connect_env()'),
        (check_storage_env, 'storage/src/native/auth.rs', 'let socket =', 'let _ = std::env::var_os("SSH_AUTH_SOCK"); let socket ='),
        (check_qt_env_paths, 'qt/src/gvfs.rs', 'if !root.is_absolute()', 'if true'),
        (check_qt_env_paths, 'qt/src/gvfs.rs', 'let root = std::path::PathBuf::from(',
         'let _ = std::env::var_os("XDG_RUNTIME_DIR"); let root = std::path::PathBuf::from('),
        (check_qt_env_paths, 'app/src/main.rs', 'if !std::path::Path::new(&output).is_absolute()', 'if false'),
        (check_qt_env_paths, 'app/src/main.rs', 'let output = std::env::var("HICS_FM_SMOKE_OUTPUT")?',
         'let _ = std::env::var("HICS_FM_SMOKE_OUTPUT"); let output = std::env::var("HICS_FM_SMOKE_OUTPUT")?'),
        (check_cache_dir, 'backend-local/src/thumbnail_io.rs', '!base.is_absolute()', 'false'),
        (check_mime_paths, 'backend-local/src/mime.rs', 'Path::new(dir).is_absolute()', 'true'),
        (check_trash_paths, 'backend-local/src/trash/location.rs', '!path.is_absolute()', 'false'),
        (check_search_paths, 'search/src/profile.rs', '!root.is_absolute()', 'false'),
        (check_search_paths, 'search/src/recent.rs', 'p.is_absolute()', 'true'),
        (check_storage_env, 'storage/src/profile.rs', '.chain(runtime.iter())', ''),
        (check_qt_env_paths, 'qt/src/qt_profile.rs', '!state.is_absolute()', 'false'),
        (check_qt_env_paths, 'backend-local/src/mounted_read/properties.rs', '!dir.is_absolute()', 'false'),
        (check_palette_fallback, 'hics/cpp/shell_palette.cpp', 'QDir::isAbsolutePath(home)', 'true'),
        (check_remember_key, 'storage/src/native/auth/hosts.rs', '!home.is_absolute()', 'false'),
    ):
        path = root / ('crates/hics-fm-' + unit)
        reader = read_text
        original = reader(path)
        edited = original.replace(guard, replacement)
        result = Report()
        with patch.dict(globals(), read_text=lambda p: edited if p == path else reader(p)):
            check(root, result)
        if edited == original or result.failures != 1:
            failed.append(f"{unit}: {guard}")
    for check, unit, guard in (
        (home_consumers, 'qt/src/places', 'view_store::path_uri(home).is_some()'),
        (home_consumers, 'qt/src/view_store/locations', 'home.as_bytes().to_vec()'),
        (home_consumers, 'qt/src/model/templates', 'crate::view_store::path_uri(home)?'),
        (home_consumers, 'qt/src/important_places_watch', 'super::path_uri(bytes).is_some()'),
        (home_consumers, 'qt/src/view_store/locations', 'path_uri(home).is_some()'),
        (pinned_root, 'vfs/src/resolution', 'path.strip_prefix("/")'),
        (pinned_root, 'vfs/src/mounts/lease', 'endpoint(base, DIRECTORY)?'),
    ):
        key = f'crates/hics-fm-{unit}.rs'
        altered = files.get(key, '').replace(guard, 'true')
        if altered == files.get(key) or check({**files, key: altered}):
            failed.append(f"{unit}: {guard}")
    return failed


def self_tests(root: Path, report: Report) -> None:
    files = dict(production_files(root))
    fd_errors = fd_mutations(files)
    root_errors = root_mutations(root, files)
    good = (
        'fn ok() { let _ = std::fs::read("/abs"); '
        'let _ = std::fs::write("/abs", b"relative data"); }\n'
        '#[test]\nfn t() { let _ = std::fs::read("relative"); '
        'let _ = std::env::current_dir(); }\n'
        '#[cfg(test)] mod tests { fn t() { let _ = Path::new("relative"); } }\n'
    )
    bad = (
        'fn a() { let _ = std::env::current_dir(); }\n'
        'fn b() { let _ = std::fs::read("relative"); }\n'
        'fn c() { let _ = Path::new("relative"); }\n'
        'fn d() { let _ = std::fs::rename("/abs", "relative"); }\n'
    )
    good_findings = scan_cwd_relative(production_rust(good))
    bad_findings = scan_cwd_relative(production_rust(bad))
    report.check(
        "SELF-TEST", "cwd-relative-path-oracle",
        not good_findings and len(bad_findings) == 4 and not fd_errors,
        "11 fd/comparison mutations rejected; "
        "absolute fs calls, a byte payload and tests/current_dir are ignored; "
        "env::current_dir, fs::read(\"relative\"), Path::new(\"relative\") and "
        "the destination of fs::rename(..., \"relative\") are rejected",
        f"fd_errors={fd_errors} good={good_findings} bad={bad_findings}",
    )

    good_files = [(
        "good.rs",
        "fn guard(p: &str) -> bool { std::path::Path::new(p).is_absolute() }\n"
        "fn helper(p: &str) -> bool { guard(p) }\n"
        "fn uses() { let _ = std::env::var_os(\"HOME\"); helper(\"x\"); }\n",
    )]
    bad_files = [(
        "bad.rs",
        "fn uses() { let _ = std::env::var_os(\"HOME\"); }\n",
    )]
    good_count, good_guard = guard_sites(good_files, PATH_ENV_SITE, GUARD_PATTERN)
    bad_count, bad_guard = guard_sites(bad_files, PATH_ENV_SITE, GUARD_PATTERN)
    report.check(
        "SELF-TEST", "absolute-guard-oracle",
        good_count == 1 and not good_guard
        and bad_count == 1 and len(bad_guard) == 1 and not root_errors,
        "26 validation mutations rejected; "
        "an env root guarded through a transitive helper passes; the same root "
        "without a guard or a guarded caller is rejected",
        f"root_errors={root_errors} good_count={good_count} good_findings={good_guard} "
        f"bad_count={bad_count} bad_findings={bad_guard}",
    )


def run(root: Path, report: Report, run_self_test: bool) -> None:
    production_files.cache_clear()
    check_clippy_config(root, report)
    check_core_cwd_paths(root, report)
    check_cache_dir(root, report)
    check_mime_paths(root, report)
    check_trash_paths(root, report)
    check_search_paths(root, report)
    check_storage_env(root, report)
    check_glib_user_dirs(root, report)
    check_env_guards(root, report)
    check_qt_env_paths(root, report)
    check_palette_fallback(root, report)
    check_remember_key(root, report)
    if run_self_test:
        self_tests(root, report)


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path,
                        default=Path(__file__).resolve().parents[2])
    parser.add_argument("--skip-self-test", action="store_true")
    args = parser.parse_args(argv)
    root = args.root.resolve()
    if not (root / "crates").is_dir():
        print(f"not a hics-files checkout: {root}", file=sys.stderr)
        return 2
    report = Report()
    run(root, report, not args.skip_self_test)
    return report.emit()


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
