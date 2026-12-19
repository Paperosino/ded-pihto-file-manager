#!/usr/bin/env python3
"""Independent acceptance for the acronym naming rule (REQ-ENG-044).

REQ-ENG-044: abbreviations in repository identifiers MUST be written as
words: ``uri``, ``http``, ``mime``, ``dir_id``; in UpperCamelCase ``Uri``,
``Mime``, ``Id``, ``Url``, ``Uuid``.  The oracle scans the real Rust, QML,
C/C++ and Python sources under production, tests, scripts, qa, fuzz, tooling
and native directories.  Comments and string literals are excluded so that
prose and external protocol strings are not mistaken for repo identifiers.

Rules enforced on every identifier:

* non-SCREAMING identifiers may not contain an all-uppercase acronym word
  (``FileID``, ``dirID``, ``HTTPClient``, ``entryURI``); the titlecase forms
  ``Uri``/``Mime``/``Http``/``Id``/``Url``/``Uuid`` are accepted in
  UpperCamel/lowerCamel names;
* all-uppercase acronym words are rejected in every non-SCREAMING name
  (``file_ID``/``get_URI``/``m_reportFirstURI``/``m_ownedMIME`` fail);
  titlecase ``Uri``/``Mime``/``Http``/``Id``/``Url``/``Uuid`` is accepted in
  UpperCamel segments, including mixed snake+UpperCamel member names such as
  ``m_reportFirstUri``, ``m_ownedMime`` and ``m_foreignMime``;
  pure snake_case spellings remain lowercase (``file_id``, ``get_uri``);
* fused acronym spellings are rejected in every name: uppercase SCREAMING
  segments such as ``FILEID``/``ENTRYURI``/``DIRID`` must separate the acronym
  with an underscore (``FILE_ID``/``ENTRY_URI``/``DIR_ID``), and lowercase
  compounds that fuse an acronym anywhere with known word components
  (``mimetype``=mime+type, ``uripath``=uri+path, ``geturls``=get+urls,
  ``filemime``=file+mime, ``dirid``=dir+id, ``fileid``=file+id, and similar
  prefix/suffix/middle forms) must use a word boundary or the titlecase
  CamelCase forms.  Ordinary words such as ``security``, ``valid``,
  ``invalid``, ``void``, ``uid``, ``typeid`` and ``curl`` are not fused repo
  acronyms;
* SCREAMING_SNAKE_CASE acronym identifiers are accepted ONLY for declarations
  of const/static/env constants (Rust ``const``/``static``, C/C++
  ``const``/``constexpr``/``static``/object-like ``#define``, Python
  module-level constants, JS/QML ``const``) and references to those constants;
  a reference must match an actual declaration in the same language, and
  identifiers merely occurring inside a C/C++ initializer do not become
  declarations.  SCREAMING acronyms on locals, fields, parameters, types or
  functions fail.  ``HICS_FM_*`` names are accepted only as env constant
  declarations/references or as keyword entries of Python ``dict``/``update``
  environment maps, never as locals, functions or other identifiers;
* a short documented external-API table permits only foreign library names
  whose spelling contains an acronym (Python stdlib http.server/http.client,
  urllib.parse ``urlsplit``, urllib.request ``urlretrieve``, urllib3,
  ``rustix``/``linux_raw_sys`` constants, Qt
  ``Q_PLUGIN_METADATA(IID ...)``).  An exception applies only to a reference
  in its validated external context, never to a declaration; repo identifiers
  using foreign spellings are still failures.

Nothing is built or executed and no files are written.  ``--root`` may point
at another checkout.  The self-tests are negative controls for the oracle.

Usage:  python3 -B qa/naming/acceptance.py [--root DIR] [--skip-self-test]
Exit:   0 every check passed, 1 at least one FAIL/GAP, 2 bad arguments.
"""
from __future__ import annotations

import argparse
import re
import sys
from bisect import bisect_left
from dataclasses import dataclass
from functools import lru_cache
from pathlib import Path

IDS = ("REQ-ENG-044",)

# Canonical UpperCamelCase spelling of each tracked acronym.  The lowercase
# form (uri, mime, http, id, url, uuid) is the snake_case spelling.
ACRONYMS = {
    "URI": "Uri",
    "MIME": "Mime",
    "HTTP": "Http",
    "ID": "Id",
    "URL": "Url",
    "UUID": "Uuid",
}
ACRONYM_LOWER = {acronym.lower() for acronym in ACRONYMS}
TITLE_FORMS = set(ACRONYMS.values())

CONST_KINDS = {"const", "static", "module_const", "macro_const"}

# Lowercase acronyms checked for fusion with known word components anywhere in
# an identifier segment (prefix, middle or suffix).  ``id`` is included because
# the component heuristic distinguishes fused repo names (fileid, dirid, getid)
# from ordinary words (valid, invalid, void, uid, gid, pid, grid).
LOWER_FUSED_ACRONYMS = ("uri", "mime", "http", "id", "url", "uuid")

# Ordinary English/technical SCREAMING segments that merely contain/end in a
# tracked acronym; they are not fused repo identifiers.  Used to keep the
# rule precise (e.g. ACL_INVALID, STATX_UID, S_ISUID, HICS_FM_*_PID and
# IO_URING/URING).
UPPER_NON_FUSED_SEGMENTS = {
    "ACID", "AID", "AIDS", "ANDROID", "ARID", "ASTEROID", "AVID", "BID",
    "BIDS", "BRAID", "CANDID", "CELLULOID", "CID", "COVID", "CURL", "CURLS",
    "DELTOID", "DID", "FETID", "FID", "FLORID", "FLUID", "FLUIDS", "FORBID",
    "FRIGID", "FURL", "FURLS", "GELID", "GID", "GRID", "GRIDS", "HID",
    "HORRID", "HUMANOID", "HUMID", "HURL", "HURLS", "HYBRID", "INLAID",
    "INSIPID", "INVALID", "INVALIDS", "ISGID", "ISUID", "INTREPID", "KID",
    "KIDS", "LAID", "LID", "LIDS", "LIQUID", "LIPID", "LUCID", "LURID",
    "MAID", "MID", "MISPAID", "MORBID", "OID", "OUTBID", "OVERBID", "PAID",
    "PALLID", "PANTOMIME", "PARANOID", "PID", "PLAID", "PLACID", "PREPAID",
    "PURL", "PURLS", "PYRAMID", "QUID", "RABID", "RANCID", "RAPID", "REBID",
    "RELAID", "REPAID", "RID", "RIDS", "RIGID", "SAID", "SGID", "SID",
    "SLID", "SOLID", "SOLIDS", "SORDID", "SPLENDID", "SQUALID", "SQUID",
    "STEROID", "STUPID", "SUID", "TABLOID", "TEPID", "THYROID", "TID",
    "TIMID", "TORRID", "TURBID", "UID", "UNBID", "UNDID", "UNFURL", "UNFURLS",
    "UNLAID", "UNPAID", "URIC", "URING", "URINE", "URINAL", "URINARY",
    "URINATE", "URINATION", "URINALYSIS", "VALID", "VALIDS", "VIVID", "VOID",
    "VOIDS", "XID",
}
# Ordinary lowercase words and foreign spellings that merely contain or end in
# a tracked acronym.  ``typeid`` is a C/C++ keyword, ``setsid``/``getsid`` are
# POSIX APIs and ``urllib``/``urllib3`` are Python modules.
LOWER_NON_FUSED_SEGMENTS = {
    "burl", "curl", "furl", "hurl", "pantomime", "purl", "unfurl",
    "security", "valid", "invalid", "void", "uid", "gid", "pid",
    "typeid", "setsid", "getsid", "urllib", "urllib3", "https",
}

# Known lowercase word components used to recognize fused acronym compounds.
# The acronym may sit at either edge or in the middle; every non-acronym side
# must split completely into these components (with a simple plural suffix on
# the right or left), so ordinary words that happen to contain the acronym's
# letters are not mistaken for fused repo identifiers.
LOWER_WORD_COMPONENTS = frozenset({
    "add", "all", "app", "archive", "backup", "begin", "body", "buffer",
    "buf", "button", "byte", "bytes", "cache", "call", "case", "cell", "check",
    "child", "children", "class", "clear", "client", "close", "code",
    "column", "command", "config", "content", "copy", "count", "create",
    "current", "data", "debug", "default", "delete", "desc", "description",
    "dest", "destination", "device", "dialog", "dir", "directory", "display",
    "document", "download", "dst", "edit", "element", "empty", "encode",
    "decode", "end", "entry", "entries", "err", "error", "event", "exec",
    "false", "field", "file", "filename", "files", "filter", "find", "first",
    "flag", "folder", "format", "from", "get", "global", "group", "groups",
    "handler", "head", "header", "home", "host", "image", "index", "info",
    "input", "item", "items", "join", "key", "keys", "label", "last",
    "length", "link", "list", "load", "local", "lookup", "main", "make",
    "manager", "map", "mask", "menu", "message", "meta", "metadata", "mode",
    "model", "mount", "move", "name", "names", "native", "new", "next", "node",
    "none", "null", "num", "number", "object", "old", "open", "operation",
    "origin", "output", "owner", "page", "panel", "parent", "parse", "part",
    "path", "paths", "pending", "permission", "picture", "place", "pointer",
    "policy", "pos", "position", "prev", "previous", "private", "process",
    "property", "public", "raw", "read", "record", "remove", "rename", "request",
    "response", "result", "retrieve", "root", "row", "rows", "run", "save",
    "search", "select", "self", "server", "service", "set", "show", "signal",
    "size", "slot", "source", "split", "src", "start", "state", "status",
    "stop", "store", "str", "string", "strip", "target", "temp", "text",
    "thread", "time", "title", "tmp", "token", "tree", "true", "type", "types",
    "update", "user", "users", "value", "values", "version", "video", "view",
    "visible", "window", "worker", "write",
}) | frozenset(ACRONYM_LOWER)

# Documented external API spellings.  Key = exact foreign identifier; value =
# (origin, context mode).  The context mode verifies that the occurrence is
# an external import/qualified reference and never a repo declaration.
EXTERNAL_EXCEPTIONS = {
    "BaseHTTPRequestHandler": (
        "Python stdlib http.server (DAV/S3 fixture scripts)",
        "http_server_import",
    ),
    "HTTPServer": (
        "Python stdlib http.server (DAV/S3 fixture scripts)",
        "http_server_import",
    ),
    "ThreadingHTTPServer": (
        "Python stdlib http.server (S3 fixture scripts)",
        "http_server_import",
    ),
    "HTTPConnection": (
        "Python stdlib http.client (DAV bridge script)",
        "http_client_qualified",
    ),
    "HTTPError": (
        "urllib3 exception class (S3 fixture script)",
        "urllib3_qualified",
    ),
    "urlsplit": (
        "Python stdlib urllib.parse (DAV/S3/release scripts)",
        "urllib_parse",
    ),
    "urlparse": (
        "Python stdlib urllib.parse",
        "urllib_parse",
    ),
    "urljoin": (
        "Python stdlib urllib.parse",
        "urllib_parse",
    ),
    "urlencode": (
        "Python stdlib urllib.parse",
        "urllib_parse",
    ),
    "urlopen": (
        "Python stdlib urllib.request",
        "urllib_request",
    ),
    "urlretrieve": (
        "Python stdlib urllib.request (Qt runtime build helper)",
        "urllib_request",
    ),
    "MNT_ID": (
        "rustix::fs::StatxFlags::MNT_ID constant (external crate)",
        "rustix_statx",
    ),
    "STATX_MNT_ID_UNIQUE": (
        "linux_raw_sys::general::STATX_MNT_ID_UNIQUE constant (external crate)",
        "linux_raw_general",
    ),
    "IID": (
        "Qt Q_PLUGIN_METADATA(IID ...) metadata macro interface id token",
        "qt_plugin_metadata_iid",
    ),
}

SCOPE_ROOTS = (
    "crates", "qml", "scripts", "tests", "qa", "fuzz", "tooling", "native",
)
EXCLUDED_DIRS = {".git", "target", "vendor", "node_modules", "__pycache__"}
SOURCE_SUFFIXES = {
    ".rs": "rust",
    ".qml": "qml",
    ".cpp": "cpp",
    ".cc": "cpp",
    ".cxx": "cpp",
    ".c": "cpp",
    ".h": "cpp",
    ".hpp": "cpp",
    ".hh": "cpp",
    ".py": "python",
}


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
            f"SUMMARY naming: {self.passes} PASS, {self.failures} FAIL/GAP; "
            f"{len(IDS)} ids covered",
            flush=True,
        )
        return 1 if self.failures else 0


@dataclass
class Occurrence:
    name: str
    start: int
    end: int
    line: int
    kind: str | None


def read_text(path: Path) -> str | None:
    try:
        return path.read_text(encoding="utf-8")
    except (OSError, UnicodeDecodeError):
        return None


def blank(chars: list[str], start: int, end: int) -> None:
    for index in range(start, end):
        if chars[index] not in "\r\n":
            chars[index] = " "


# ---------------------------------------------------------------------------
# Lexers: return code-only text with comments and string literals blanked.
# Newlines and character offsets are preserved.
# ---------------------------------------------------------------------------

def lex_rust(text: str) -> str:
    out = list(text)
    n = len(text)
    i = 0
    while i < n:
        if text.startswith("//", i):
            j = text.find("\n", i)
            if j < 0:
                j = n
            blank(out, i, j)
            i = j
            continue
        if text.startswith("/*", i):
            depth = 1
            j = i + 2
            while j < n and depth:
                if text.startswith("/*", j):
                    depth += 1
                    j += 2
                elif text.startswith("*/", j):
                    depth -= 1
                    j += 2
                else:
                    j += 1
            blank(out, i, j)
            i = j
            continue
        if (text[i] in "rbc"
                and (i == 0 or not (text[i - 1].isalnum() or text[i - 1] == "_"))):
            prefix_len = 0
            if text.startswith("br", i) or text.startswith("cr", i):
                prefix_len = 2
            elif text[i] == "r":
                prefix_len = 1
            if prefix_len:
                k = i + prefix_len
                hashes = 0
                while k < n and text[k] == "#":
                    hashes += 1
                    k += 1
                if k < n and text[k] == '"':
                    close = '"' + "#" * hashes
                    end_pos = text.find(close, k + 1)
                    if end_pos < 0:
                        end_pos = n
                    else:
                        end_pos += len(close)
                    blank(out, i, end_pos)
                    i = end_pos
                    continue
        c = text[i]
        if c == '"':
            j = i + 1
            while j < n:
                if text[j] == "\\":
                    j += 2
                    continue
                if text[j] == '"':
                    j += 1
                    break
                j += 1
            blank(out, i, j)
            i = j
            continue
        if c == "'":
            if i + 1 < n and text[i + 1] == "\\":
                j = i + 2
                while j < n and j < i + 14 and text[j] != "'":
                    j += 1
                if j < n and text[j] == "'":
                    blank(out, i, j + 1)
                    i = j + 1
                    continue
            elif i + 2 < n and text[i + 2] == "'":
                blank(out, i, i + 3)
                i = i + 3
                continue
            j = i + 1
            while j < n and (text[j].isalnum() or text[j] == "_"):
                j += 1
            blank(out, i, j)
            i = j
            continue
        i += 1
    return "".join(out)


def lex_python(text: str) -> str:
    out = list(text)
    n = len(text)
    i = 0
    while i < n:
        c = text[i]
        if c == "#":
            j = text.find("\n", i)
            if j < 0:
                j = n
            blank(out, i, j)
            i = j
            continue
        if c in "\"'":
            p = i
            while p > 0 and i - p < 2 and text[p - 1] in "fFrRbBuU":
                p -= 1
            if p > 0 and (text[p - 1].isalnum() or text[p - 1] == "_"):
                p = i
            prefix = text[p:i]
            quote = c
            triple = text.startswith(quote * 3, i)
            raw = "r" in prefix.lower()
            fstring = "f" in prefix.lower()
            j = i + (3 if triple else 1)
            expressions: list[tuple[int, int]] = []
            while j < n:
                if text[j] == "\\":
                    j += 2
                    continue
                if fstring and text[j] == "{":
                    if j + 1 < n and text[j + 1] == "{":
                        j += 2
                        continue
                    depth = 1
                    k = j + 1
                    while k < n and depth:
                        ch = text[k]
                        if ch in "\"'":
                            quote2 = ch
                            k += 1
                            while k < n:
                                if text[k] == "\\":
                                    k += 2
                                    continue
                                if text[k] == quote2:
                                    k += 1
                                    break
                                k += 1
                            continue
                        if ch == "{":
                            depth += 1
                        elif ch == "}":
                            depth -= 1
                            if depth == 0:
                                break
                        k += 1
                    expressions.append((j + 1, k))
                    j = k + 1 if k < n else n
                    continue
                if triple:
                    if text.startswith(quote * 3, j):
                        j += 3
                        break
                else:
                    if text[j] == quote:
                        j += 1
                        break
                j += 1
            blank(out, p, j)
            if fstring:
                for a, b in expressions:
                    if a < b:
                        segment = lex_python(text[a:b])
                        for offset, char in enumerate(segment):
                            if out[a + offset] not in "\r\n":
                                out[a + offset] = char
            i = j
            continue
        i += 1
    return "".join(out)


def lex_qml(text: str) -> str:
    out = list(text)
    n = len(text)
    i = 0
    while i < n:
        if text.startswith("//", i):
            j = text.find("\n", i)
            if j < 0:
                j = n
            blank(out, i, j)
            i = j
            continue
        if text.startswith("/*", i):
            j = text.find("*/", i + 2)
            if j < 0:
                j = n
            else:
                j += 2
            blank(out, i, j)
            i = j
            continue
        c = text[i]
        if c in "\"'`":
            quote = c
            j = i + 1
            while j < n:
                if text[j] == "\\":
                    j += 2
                    continue
                if text[j] == quote:
                    j += 1
                    break
                j += 1
            blank(out, i, j)
            i = j
            continue
        i += 1
    return "".join(out)


def lex_cpp(text: str) -> str:
    out = list(text)
    n = len(text)
    i = 0
    while i < n:
        if text.startswith("//", i):
            j = text.find("\n", i)
            if j < 0:
                j = n
            blank(out, i, j)
            i = j
            continue
        if text.startswith("/*", i):
            j = text.find("*/", i + 2)
            if j < 0:
                j = n
            else:
                j += 2
            blank(out, i, j)
            i = j
            continue
        if (text.startswith('R"', i)
                and (i == 0 or not (text[i - 1].isalnum() or text[i - 1] == "_"))):
            j = i + 2
            delimiter = []
            while j < n and j - i < 18 and text[j] not in "(\n":
                delimiter.append(text[j])
                j += 1
            if j < n and text[j] == "(":
                end_token = ")" + "".join(delimiter) + '"'
                k = text.find(end_token, j + 1)
                if k < 0:
                    k = n
                else:
                    k += len(end_token)
                blank(out, i, k)
                i = k
                continue
        c = text[i]
        if c in "\"'":
            quote = c
            j = i + 1
            while j < n:
                if text[j] == "\\":
                    j += 2
                    continue
                if text[j] == quote:
                    j += 1
                    break
                j += 1
            blank(out, i, j)
            i = j
            continue
        i += 1
    return "".join(out)


def lex_source(lang: str, text: str) -> str:
    if lang == "rust":
        return lex_rust(text)
    if lang == "python":
        return lex_python(text)
    if lang == "qml":
        return lex_qml(text)
    return lex_cpp(text)


# ---------------------------------------------------------------------------
# Identifier word splitting and declaration classification
# ---------------------------------------------------------------------------

def is_screaming(name: str) -> bool:
    return bool(re.search(r"[A-Z]", name)) and not re.search(r"[a-z]", name)


def camel_tokens(segment: str) -> list[str]:
    return re.findall(
        r"[A-Z]+(?=[A-Z][a-z]|[0-9]|$)|[A-Z]?[a-z]+|[0-9]+|[A-Z]+",
        segment,
    )


def screaming_acronym_tokens(name: str) -> list[str]:
    tokens: list[str] = []
    for segment in name.split("_"):
        if not segment:
            continue
        base = segment
        if segment.endswith("S") and segment[:-1] in ACRONYMS:
            base = segment[:-1]
        if base in ACRONYMS:
            tokens.append(base)
    return tokens


def identifier_acronym_tokens(name: str) -> list[str]:
    if is_screaming(name):
        return screaming_acronym_tokens(name)
    found: list[str] = []
    for segment in name.split("_"):
        for token in camel_tokens(segment):
            if token.lower() in ACRONYM_LOWER:
                found.append(token)
    return found


def fused_screaming_acronyms(name: str) -> list[str]:
    """Acronyms fused into a SCREAMING segment without an underscore boundary."""
    found: list[str] = []
    for segment in name.split("_"):
        if not segment:
            continue
        if segment in ACRONYMS:
            continue
        if segment.endswith("S") and segment[:-1] in ACRONYMS:
            continue
        if segment in UPPER_NON_FUSED_SEGMENTS:
            continue
        for acronym in ACRONYMS:
            for form in (acronym, acronym + "S"):
                if len(segment) <= len(form):
                    continue
                if segment.endswith(form):
                    found.append(acronym)
                elif acronym != "ID" and segment.startswith(form):
                    found.append(acronym)
    return list(dict.fromkeys(found))


@lru_cache(maxsize=4096)
def exact_component_split(text: str) -> bool:
    """True when text is entirely made of known lowercase word components."""
    if not text:
        return True
    reachable = [False] * (len(text) + 1)
    reachable[0] = True
    for index in range(len(text)):
        if not reachable[index]:
            continue
        for component in LOWER_WORD_COMPONENTS:
            end = index + len(component)
            if end <= len(text) and text.startswith(component, index):
                reachable[end] = True
    return reachable[len(text)]


def lowercase_component_sequence(text: str) -> bool:
    """True for known components, optionally with a simple trailing plural s."""
    if not text:
        return True
    if exact_component_split(text):
        return True
    if len(text) > 1 and text.endswith("s") and exact_component_split(text[:-1]):
        return True
    return False


def lowercase_fused_acronyms(name: str) -> list[str]:
    """Lowercase compounds such as mimetype/uripath/geturls/fileid that fuse an acronym.

    The acronym may appear at the start, end or middle of a lowercase segment.
    The segment is flagged only when every non-acronym side is made of known
    word components (or a simple plural), so ordinary words that merely contain
    the acronym's letters (security/valid/void/uid/curl) stay valid.
    """
    found: list[str] = []
    for segment in name.split("_"):
        if not segment or segment != segment.lower():
            continue
        if segment in LOWER_NON_FUSED_SEGMENTS:
            continue
        if segment in ACRONYM_LOWER:
            continue
        for acronym in LOWER_FUSED_ACRONYMS:
            start = segment.find(acronym)
            while start != -1:
                end = start + len(acronym)
                left = segment[:start]
                right = segment[end:]
                if right == "s":
                    # A plural acronym alone (urls/ids/uris) is accepted; fused
                    # with a known component (geturls/fileids) it is rejected.
                    if left and lowercase_component_sequence(left):
                        found.append(acronym)
                    start = segment.find(acronym, start + 1)
                    continue
                if (left or right) and (
                    (not left or lowercase_component_sequence(left))
                    and (not right or lowercase_component_sequence(right))
                ):
                    found.append(acronym)
                start = segment.find(acronym, start + 1)
    return list(dict.fromkeys(found))


def casing_reasons(name: str) -> list[str]:
    reasons: list[str] = []
    for acronym, title in ACRONYMS.items():
        if re.search(acronym, name):
            reasons.append(
                f"`{acronym}` must be written as {title} (UpperCamel) or "
                f"{acronym.lower()} (snake)"
            )
    for acronym in lowercase_fused_acronyms(name):
        reasons.append(
            f"fused lowercase acronym `{acronym}` must be a separate word "
            f"(underscore or titlecase)"
        )
    return list(dict.fromkeys(reasons))


def rust_kind(code: str, start: int, end: int, name: str) -> str | None:
    pre = code[max(0, start - 60):start].rstrip()
    after = code[end:end + 60].lstrip()
    if re.search(r"\bconst(?:\s+mut)?$", pre):
        return "const"
    if re.search(r"\bstatic(?:\s+mut)?$", pre):
        return "static"
    if re.search(r"\blet(?:\s+mut)?$", pre):
        return "local"
    if re.search(r"\bfn$", pre):
        return "function"
    if re.search(r"\b(?:struct|enum|trait|type|union|mod|macro_rules!)$", pre):
        return "type"
    if re.search(r"\bfor$", pre) or re.search(r"\|\s*(?:mut\s*)?$", pre):
        return "local"
    if after.startswith(":") and not pre.endswith("::"):
        return "field"
    return None


def python_kind(code: str, start: int, end: int, name: str) -> str | None:
    before = code[max(0, start - 80):start]
    line_start = code.rfind("\n", 0, start) + 1
    line_prefix = code[line_start:start]
    after = code[end:end + 60]
    if re.search(r"\bdef\s+$", before):
        return "function"
    if re.search(r"\bclass\s+$", before):
        return "type"
    if re.search(r"\bas\s+$", line_prefix):
        return "local"
    if re.search(r"\bfor\s+$", line_prefix):
        return "local"
    if re.search(r"\blambda\s+$", line_prefix):
        return "local"
    if re.search(r"\bdef\s+[A-Za-z_][A-Za-z0-9_]*\s*\([^\n]*$", line_prefix):
        return "param"
    stripped = line_prefix.lstrip(" \t")
    indent = len(line_prefix) - len(stripped)
    if stripped == "" and re.match(r"\s*(?::[^=\n]+)?=", after):
        return "module_const" if indent == 0 else "local"
    return None


def qml_kind(code: str, start: int, end: int, name: str) -> str | None:
    before = code[max(0, start - 80):start]
    line_start = code.rfind("\n", 0, start) + 1
    line_prefix = code[line_start:start]
    if re.search(r"\bfunction\s+$", before):
        return "function"
    if re.search(r"\b(?:let|var)\s+$", before):
        return "local"
    if re.search(r"\bconst\s+$", before):
        return "const"
    if re.search(
        r"\b(?:property|signal)\s+(?:[A-Za-z_][A-Za-z0-9_.<>]*\s+)*$",
        line_prefix,
    ):
        return "field"
    if re.search(r"\bfunction\s+[A-Za-z_][A-Za-z0-9_]*\s*\([^\n]*$", line_prefix):
        return "param"
    return None


def cpp_kind(code: str, start: int, end: int, name: str) -> str | None:
    line_start = code.rfind("\n", 0, start) + 1
    line_prefix = code[line_start:start]
    after = code[end:end + 60]
    after_l = after.lstrip()
    if re.match(r"\s*#\s*define\s+$", line_prefix):
        return "macro_const" if not after_l.startswith("(") else "macro"
    lower = max(0, start - 400)
    pos = start - 1
    while pos >= lower and code[pos] not in ";{}":
        pos -= 1
    stmt = code[pos + 1:start]
    before_trim = code[max(0, start - 80):start].rstrip()
    if re.search(r"\b(?:class|struct|enum|union|namespace)\s+$", before_trim):
        return "type"
    depth = stmt.count("(") - stmt.count(")")
    if depth <= 0:
        if (re.search(r"\b(?:const|constexpr|consteval|static)\b", stmt)
                and not after_l.startswith("(")
                and after_l
                and after_l[0] in "=;,{["):
            part = stmt.rsplit(",", 1)[-1]
            if "=" not in part:
                trimmed = part.rstrip()
                while trimmed.endswith(("*", "&")):
                    trimmed = trimmed[:-1].rstrip()
                if trimmed == "":
                    if "," in stmt:
                        return "const"
                elif trimmed[-1].isalnum() or trimmed[-1] in "_>]":
                    return "const"
                elif trimmed.endswith("::"):
                    return "const"
    if after_l.startswith("("):
        if not re.search(r"(?:\.|->|::)\s*$", before_trim):
            if (re.search(r"[A-Za-z_][A-Za-z0-9_]*\s*[*&]*$", before_trim)
                    and not re.search(
                        r"\b(?:return|if|while|for|switch|case|sizeof|else|do)\s*$",
                        before_trim,
                    )):
                return "function"
    if after_l[:1] in "=;[," or after_l.startswith(")"):
        if before_trim and (before_trim[-1].isalnum() or before_trim[-1] in "*&_"):
            match = re.search(r"([A-Za-z_][A-Za-z0-9_]*|[*&]+)$", before_trim)
            if match and match.group(1) not in {
                "return", "case", "sizeof", "delete", "throw", "new",
                "else", "do", "if", "while", "for", "switch",
            }:
                return "variable"
    return None


def classify_kind(lang: str, code: str, start: int, end: int, name: str) -> str | None:
    if lang == "rust":
        return rust_kind(code, start, end, name)
    if lang == "python":
        return python_kind(code, start, end, name)
    if lang == "qml":
        return qml_kind(code, start, end, name)
    return cpp_kind(code, start, end, name)


def collect_occurrences(lang: str, code: str) -> list[Occurrence]:
    newlines = [index for index, char in enumerate(code) if char == "\n"]
    result: list[Occurrence] = []
    for match in re.finditer(r"[A-Za-z_][A-Za-z0-9_]*", code):
        name = match.group(0)
        start, end = match.span()
        kind = None
        if is_screaming(name) or name in EXTERNAL_EXCEPTIONS:
            kind = classify_kind(lang, code, start, end, name)
        line = bisect_left(newlines, start) + 1
        result.append(Occurrence(name, start, end, line, kind))
    return result


# ---------------------------------------------------------------------------
# Documented external API exceptions
# ---------------------------------------------------------------------------

def external_allowed(name: str, code: str, start: int) -> bool:
    rule = EXTERNAL_EXCEPTIONS.get(name)
    if rule is None:
        return False
    _origin, mode = rule
    before = code[max(0, start - 80):start].rstrip()
    if mode == "http_server_import":
        return bool(re.search(
            r"from\s+http\.server\s+import\s+[^\n]*\b" + re.escape(name) + r"\b",
            code,
        ))
    if mode == "http_client_qualified":
        return before.endswith("http.client.") and "import http.client" in code
    if mode == "urllib_parse":
        if before.endswith("urllib.parse.") and re.search(
            r"\bimport\s+urllib\.parse\b", code,
        ):
            return True
        return bool(re.search(
            r"from\s+urllib\.parse\s+import\s+[^\n]*\b" + re.escape(name) + r"\b",
            code,
        ))
    if mode == "urllib_request":
        if before.endswith("urllib.request.") and re.search(
            r"\bimport\s+urllib\.request\b", code,
        ):
            return True
        return bool(re.search(
            r"from\s+urllib\.request\s+import\s+[^\n]*\b" + re.escape(name) + r"\b",
            code,
        ))
    if mode == "urllib3_qualified":
        return before.endswith("urllib3.exceptions.") and "import urllib3" in code
    if mode == "rustix_statx":
        return before.endswith("StatxFlags::") and "rustix" in code
    if mode == "linux_raw_general":
        return before.endswith("general::") and "linux_raw_sys" in code
    if mode == "qt_plugin_metadata_iid":
        prefix = code[max(0, start - 120):start].rstrip()
        suffix = code[start + len(name):start + len(name) + 80].lstrip()
        return bool(
            re.search(r"Q_PLUGIN_METADATA\s*\(\s*$", prefix)
            and re.match(r"[A-Za-z_][A-Za-z0-9_]*\b", suffix)
        )
    return False


def python_env_keyword_context(code: str, start: int, end: int) -> bool:
    """True for a keyword entry of a Python dict(...) or .update(...) call."""
    after = code[end:end + 4].lstrip()
    if not after.startswith("=") or after.startswith("=="):
        return False
    before = code[:start]
    trimmed = before.rstrip()
    if not trimmed or trimmed[-1] not in "(,":
        return False
    depth = 0
    index = start - 1
    while index >= 0:
        char = code[index]
        if char == ")":
            depth += 1
        elif char == "(":
            if depth == 0:
                break
            depth -= 1
        index -= 1
    if index < 0:
        return False
    callee = re.search(r"([A-Za-z_][A-Za-z0-9_]*)\s*$", code[:index])
    if callee is None:
        return False
    return callee.group(1) in {"dict", "update"}


def env_constant_allowed(lang: str, code: str, occurrence: Occurrence,
                         kind: str | None, const_names: set[str]) -> bool:
    if kind in CONST_KINDS:
        return True
    if kind is None and occurrence.name in const_names:
        return True
    if lang == "python" and python_env_keyword_context(
        code, occurrence.start, occurrence.end,
    ):
        return True
    return False


def evaluate_identifier(lang: str, rel: str, code: str, occurrence: Occurrence,
                        const_names: set[str], external_uses: set[str],
                        stats: dict) -> tuple[str, str] | None:
    name = occurrence.name
    kind = occurrence.kind
    if is_screaming(name):
        if kind is None and external_allowed(name, code, occurrence.start):
            stats["external_ref"] += 1
            external_uses.add(name)
            return None
        fused_upper = fused_screaming_acronyms(name)
        if fused_upper:
            return (
                "screaming",
                f"{rel}:{occurrence.line}: SCREAMING identifier `{name}` fuses "
                f"{'/'.join(fused_upper)} without an underscore separator",
            )
        if name.startswith("HICS_FM_"):
            if env_constant_allowed(lang, code, occurrence, kind, const_names):
                stats["env_const"] += 1
                return None
            return (
                "screaming",
                f"{rel}:{occurrence.line}: HICS_FM_* identifier `{name}` is only "
                f"allowed as an env constant declaration/reference or environment "
                f"map keyword, not as a local, function, field or type",
            )
        tokens = screaming_acronym_tokens(name)
        if not tokens:
            return None
        if kind in CONST_KINDS:
            stats["const_decl"] += 1
            return None
        if kind is None and name in const_names:
            stats["const_ref"] += 1
            return None
        return (
            "screaming",
            f"{rel}:{occurrence.line}: SCREAMING acronym identifier `{name}` is not a "
            f"const/static/env constant declaration or reference",
        )
    reasons = casing_reasons(name)
    if not reasons:
        return None
    if (kind is None and external_allowed(name, code, occurrence.start)):
        stats["external_ref"] += 1
        external_uses.add(name)
        return None
    return (
        "casing",
        f"{rel}:{occurrence.line}: `{name}`: " + "; ".join(reasons),
    )


# ---------------------------------------------------------------------------
# Repository scan
# ---------------------------------------------------------------------------

def new_stats() -> dict:
    return {
        "files_total": 0,
        "files_rust": 0,
        "files_qml": 0,
        "files_cpp": 0,
        "files_python": 0,
        "root_crates": 0,
        "root_qml": 0,
        "root_scripts": 0,
        "root_tests": 0,
        "identifiers": 0,
        "acronym_identifiers": 0,
        "const_decl": 0,
        "const_ref": 0,
        "env_const": 0,
        "external_ref": 0,
    }


def source_files(root: Path) -> list[tuple[str, str, Path]]:
    result: list[tuple[str, str, Path]] = []
    for top in SCOPE_ROOTS:
        base = root / top
        if not base.is_dir():
            continue
        for path in sorted(base.rglob("*")):
            if not path.is_file():
                continue
            relative = path.relative_to(root)
            if any(part in EXCLUDED_DIRS for part in relative.parts):
                continue
            lang = SOURCE_SUFFIXES.get(path.suffix.lower())
            if lang is None:
                continue
            rel = str(relative).replace("\\", "/")
            result.append((rel, lang, path))
    result.sort(key=lambda item: item[0])
    return result


def scan_repository(root: Path) -> dict:
    stats = new_stats()
    files_data: list[tuple[str, str, str, list[Occurrence]]] = []
    findings: list[tuple[str, str]] = []
    for rel, lang, path in source_files(root):
        text = read_text(path)
        if text is None:
            findings.append(("io", f"{rel}: unreadable source file"))
            continue
        code = lex_source(lang, text)
        occurrences = collect_occurrences(lang, code)
        files_data.append((rel, lang, code, occurrences))
        stats["files_total"] += 1
        stats["files_" + lang] += 1
        top_key = "root_" + rel.split("/", 1)[0]
        if top_key in stats:
            stats[top_key] += 1

    const_names: dict[str, set[str]] = {}
    for _rel, lang, _code, occurrences in files_data:
        for occurrence in occurrences:
            if occurrence.kind in CONST_KINDS:
                const_names.setdefault(lang, set()).add(occurrence.name)

    external_uses: set[str] = set()
    for rel, lang, code, occurrences in files_data:
        language_consts = const_names.get(lang, set())
        for occurrence in occurrences:
            stats["identifiers"] += 1
            if identifier_acronym_tokens(occurrence.name):
                stats["acronym_identifiers"] += 1
            result = evaluate_identifier(
                lang, rel, code, occurrence, language_consts, external_uses, stats,
            )
            if result is not None:
                findings.append(result)
    return {
        "findings": findings,
        "stats": stats,
        "external_uses": external_uses,
    }


# ---------------------------------------------------------------------------
# REQ-ENG-044 checks
# ---------------------------------------------------------------------------

def check_eng_044(root: Path, report: Report, scan: dict) -> None:
    stats = scan["stats"]
    findings = scan["findings"]
    casing = [detail for category, detail in findings if category == "casing"]
    screaming = [detail for category, detail in findings if category == "screaming"]
    io_errors = [detail for category, detail in findings if category == "io"]
    scope_ok = (
        stats["files_total"] > 0
        and stats["files_rust"] > 0
        and stats["files_qml"] > 0
        and stats["files_cpp"] > 0
        and stats["files_python"] > 0
        and stats["root_crates"] > 0
        and stats["root_qml"] > 0
        and stats["root_scripts"] > 0
        and stats["root_tests"] > 0
    )
    report.check(
        "REQ-ENG-044", "acronym-casing",
        not casing and not io_errors and scope_ok,
        f"scanned {stats['files_total']} source files ({stats['files_rust']} Rust, "
        f"{stats['files_qml']} QML, {stats['files_cpp']} C/C++, {stats['files_python']} "
        f"Python) in production, tests and scripts; checked {stats['identifiers']} "
        f"identifiers ({stats['acronym_identifiers']} acronym-bearing): URI/MIME/HTTP/ID/"
        f"URL/UUID are Uri/Mime/Http/Id/Url/Uuid in UpperCamelCase and uri/mime/http/id/"
        f"url/uuid in snake_case; fused lowercase acronyms anywhere in a segment "
        f"with known word components (mimetype/uripath/geturls/filemime/dirid/fileid) "
        f"are rejected while ordinary words (security/valid/void/uid/curl) pass; "
        f"comments and string literals are excluded; 0 wrong-casing identifiers",
        f"acronym casing audit failed: scope_ok={scope_ok} files={stats['files_total']} "
        f"rust={stats['files_rust']} qml={stats['files_qml']} cpp={stats['files_cpp']} "
        f"python={stats['files_python']} findings={(casing + io_errors)[:12]}",
    )
    documented_ok = all(
        isinstance(origin, str) and origin and isinstance(mode, str) and mode
        for origin, mode in EXTERNAL_EXCEPTIONS.values()
    )
    exception_names = sorted(scan["external_uses"])
    report.check(
        "REQ-ENG-044", "screaming-constants-and-external-apis",
        not screaming and documented_ok and scope_ok,
        f"SCREAMING acronym identifiers occur only on properly separated declared "
        f"constants and their references: {stats['const_decl']} const/static/module "
        f"constant declarations, {stats['const_ref']} references to declarations in the "
        f"same language, {stats['env_const']} HICS_FM_* env constant uses; fused "
        f"uppercase forms (FILEID/ENTRYURI/DIRID) are rejected; "
        f"{stats['external_ref']} references to {len(exception_names)} documented "
        f"external API names ({', '.join(exception_names) or 'none'}); no local, field, "
        f"parameter, type or function carries a SCREAMING acronym",
        f"SCREAMING acronym scope/external evidence failed: documented={documented_ok} "
        f"scope_ok={scope_ok} findings={screaming[:12]}",
    )


# ---------------------------------------------------------------------------
# Self-test negative controls
# ---------------------------------------------------------------------------

def analyze_text(lang: str, text: str) -> list[tuple[str, str]]:
    code = lex_source(lang, text)
    occurrences = collect_occurrences(lang, code)
    const_names = {
        occurrence.name for occurrence in occurrences
        if occurrence.kind in CONST_KINDS
    }
    stats = new_stats()
    external_uses: set[str] = set()
    findings: list[tuple[str, str]] = []
    for occurrence in occurrences:
        result = evaluate_identifier(
            lang, "<self-test>", code, occurrence, const_names,
            external_uses, stats,
        )
        if result is not None:
            findings.append(result)
    return findings


def self_tests(report: Report) -> None:
    good_upper = (
        "struct FileId;\nstruct UriParser;\nstruct MimeTable;\n"
        "struct UrlCodec;\nstruct UuidValue;\nstruct HttpClient;\n"
    )
    bad_upper = (
        "struct FileID;\nstruct dirID;\nstruct URITable;\n"
        "struct MIMEReader;\nstruct HTTPClient;\n"
    )
    good_upper_result = analyze_text("rust", good_upper)
    bad_upper_result = analyze_text("rust", bad_upper)
    report.check(
        "SELF-TEST", "upper-camel-acronyms",
        not good_upper_result and bool(bad_upper_result),
        "FileId, UriParser, MimeTable, UrlCodec, UuidValue and HttpClient pass; "
        "FileID, dirID, URITable, MIMEReader and HTTPClient are rejected",
        f"good={good_upper_result} bad={bad_upper_result}",
    )

    good_snake = (
        "fn get_uri() {\n"
        "    let dir_id = 1;\n    let mime_kind = 2;\n    let http_code = 3;\n"
        "    let url_text = 4;\n    let uuid_text = 5;\n    dir_id\n}\n"
        "class View { QString m_reportFirstUri; QString m_ownedMime; "
        "QString m_foreignMime; };\n"
    )
    bad_snake = (
        "fn get_URI() {}\n"
        "fn other() {\n    let file_ID = 1;\n    let entryURI = 2;\n}\n"
        "class View { QString m_reportFirstURI; QString m_ownedMIME; "
        "QString m_FILE_ID; };\n"
    )
    good_snake_result = analyze_text("rust", good_snake)
    bad_snake_result = analyze_text("rust", bad_snake)
    report.check(
        "SELF-TEST", "snake-case-acronyms",
        not good_snake_result and bool(bad_snake_result),
        "get_uri, dir_id, mime_kind, http_code, url_text and uuid_text pass; "
        "m_reportFirstUri, m_ownedMime and m_foreignMime pass as mixed "
        "snake+UpperCamel names with required titlecase acronyms; get_URI, "
        "entryURI, file_ID, m_reportFirstURI, m_ownedMIME and m_FILE_ID are rejected",
        f"good={good_snake_result} bad={bad_snake_result}",
    )

    good_scope = {
        "rust": (
            "const FILE_ID: u32 = 1;\n"
            "static MIME_TABLE: u32 = 2;\n"
            "fn use_it() -> u32 { FILE_ID + MIME_TABLE }\n"
        ),
        "python": (
            'IDS = ("a",)\n'
            'URL = "https://example.invalid"\n'
            "TABLE_ID = 3\n"
            "def use_it():\n"
            "    return IDS, URL, TABLE_ID\n"
        ),
        "qml": (
            'Item { property string entryUri: ""; '
            "function getUrl() { return entryUri } }\n"
        ),
        "cpp": (
            "static const int FILE_ID = 1;\n"
            "const int MIME_LIMIT = 2;\n"
            "int use_it() { return FILE_ID + MIME_LIMIT; }\n"
        ),
    }
    bad_scope = {
        "rust": (
            "fn use_it() { let FILE_ID = 1; }\n"
            "fn FILE_ID() {}\n"
            "struct Holder { FILE_ID: u32 }\n"
            "struct URI {}\n"
        ),
        "python": (
            "def use_it():\n"
            "    FILE_ID = 1\n"
            "def FILE_ID():\n"
            "    pass\n"
        ),
        "qml": 'Item { property string FILE_ID: "" }\n',
        "cpp": (
            "void use_it() { int FILE_ID = 1; }\n"
            "void FILE_ID() {}\n"
        ),
    }
    good_scope_results = {
        lang: analyze_text(lang, text) for lang, text in good_scope.items()
    }
    bad_scope_results = {
        lang: analyze_text(lang, text) for lang, text in bad_scope.items()
    }
    scope_ok = (
        all(not findings for findings in good_scope_results.values())
        and all(bool(findings) for findings in bad_scope_results.values())
    )
    report.check(
        "SELF-TEST", "screaming-constants-only",
        scope_ok,
        "const/static/module constants and their references pass in Rust, Python, "
        "QML and C/C++; all-caps locals, functions, fields and types are rejected",
        f"good={good_scope_results} bad={bad_scope_results}",
    )

    fused_bad = {
        "FILEID": ("rust", "fn probe() { let FILEID = 1; }\n"),
        "ENTRYURI": ("rust", "fn probe() { let ENTRYURI = 1; }\n"),
        "DIRID": ("rust", "fn probe() { let DIRID = 1; }\n"),
        "FILEID_const": ("rust", "const FILEID: u32 = 1;\n"),
        "entryuri": ("rust", "fn probe() { let entryuri = 1; }\n"),
        "mimetype": ("rust", "fn probe() { let mimetype = 1; }\n"),
        "uripath": ("rust", "fn probe() { let uripath = 1; }\n"),
        "geturls": ("python", "def probe():\n    geturls = []\n    return geturls\n"),
        "filemime": ("python", "def probe():\n    filemime = 1\n    return filemime\n"),
        "dirid": ("rust", "fn probe() { let dirid = 1; }\n"),
        "fileid": ("rust", "fn probe() { let fileid = 1; }\n"),
        "fileids": ("rust", "fn probe() { let fileids = 1; }\n"),
        "geturl": ("qml", "Item { function geturl() { return 1 } }\n"),
    }
    fused_good = {
        "rust": (
            "const FILE_ID: u32 = 1;\n"
            'const ENTRY_URI: &str = "";\n'
            "const DIR_ID: u32 = 2;\n"
            "fn probe() {\n"
            "    let file_id = 1;\n"
            "    let entry_uri = 2;\n"
            "    let file_mime = 3;\n"
            "    let get_url = 4;\n"
            "    let urls = 5;\n"
            "    let ids = 6;\n"
            "    let security = 7;\n"
            "    let valid = true;\n"
            "    let invalid = false;\n"
            "    let void = 0;\n"
            "    let uid = 8;\n"
            "    let curl = 9;\n"
            "    let typeid = 10;\n"
            "    let _ = (entry_uri, file_mime, get_url, urls, ids, security, valid,\n"
            "             invalid, void, uid, curl, typeid, file_id);\n"
            "    let _ = (FILE_ID, DIR_ID);\n"
            "}\n"
        ),
        "cpp": (
            "const int DIR_ID = 1;\n"
            "const int IO_URING = 1;\n"
            "void probe() { int file_id = 1; bool valid = true; int uid = 1; int curl = 2; }\n"
        ),
    }
    fused_bad_results = {
        name: analyze_text(lang, text) for name, (lang, text) in fused_bad.items()
    }
    fused_good_results = {
        lang: analyze_text(lang, text) for lang, text in fused_good.items()
    }
    fused_ok = (
        all(bool(findings) for findings in fused_bad_results.values())
        and all(not findings for findings in fused_good_results.values())
    )
    report.check(
        "SELF-TEST", "fused-acronyms",
        fused_ok,
        "FILEID, ENTRYURI, DIRID (also const FILEID), entryuri, mimetype, "
        "uripath, geturls, filemime, dirid, fileid, fileids and geturl are "
        "rejected; FILE_ID, ENTRY_URI, DIR_ID, IO_URING, file_id, entry_uri, "
        "file_mime, get_url, plural urls/ids and ordinary words security, valid, "
        "invalid, void, uid, curl and typeid pass",
        f"bad={fused_bad_results} good={fused_good_results}",
    )

    good_env = {
        "python": (
            "def probe():\n"
            "    env = dict(HICS_FM_SMOKE_OUTPUT='1', HICS_FM_DISABLE_IO_URING='1')\n"
            "    env.update(\n"
            "        HICS_FM_TEST_FLOW='a',\n"
            "    )\n"
            "    return env\n"
        ),
        "rust": (
            'const HICS_FM_LOG: &str = "HICS_FM_LOG";\n'
            "fn probe() -> &'static str { HICS_FM_LOG }\n"
        ),
    }
    bad_env = {
        "rust_local": ("rust", "fn probe() { let HICS_FM_LOCAL = 1; }\n"),
        "python_local": (
            "python",
            "def probe():\n    HICS_FM_LOCAL = 1\n    return HICS_FM_LOCAL\n",
        ),
        "python_call": ("python", "def probe():\n    consume(HICS_FM_LOCAL=1)\n"),
    }
    good_env_results = {
        lang: analyze_text(lang, text) for lang, text in good_env.items()
    }
    bad_env_results = {
        name: analyze_text(lang, text) for name, (lang, text) in bad_env.items()
    }
    env_ok = (
        all(not findings for findings in good_env_results.values())
        and all(bool(findings) for findings in bad_env_results.values())
    )
    report.check(
        "SELF-TEST", "env-constants-only",
        env_ok,
        "HICS_FM_* passes only as a const declaration/reference or a Python "
        "dict/update environment keyword; HICS_FM_LOCAL as a Rust/Python local "
        "or in an unrelated call is rejected",
        f"good={good_env_results} bad={bad_env_results}",
    )

    good_refs = {
        "rust": ("rust", "const FILE_ID: u32 = 1;\nfn use_it() -> u32 { FILE_ID }\n"),
        "cpp": ("cpp", "const int FILE_ID = 1;\nint use_it() { return FILE_ID; }\n"),
        "python": ("python", "URL = 'x'\ndef use_it():\n    return URL\n"),
    }
    bad_refs = {
        "rust_undeclared": ("rust", "fn use_it() -> u32 { FILE_ID }\n"),
        "cpp_initializer": ("cpp", "const int OTHER = FILE_ID;\n"),
        "python_undeclared": ("python", "def use_it():\n    return URL\n"),
    }
    good_refs_results = {
        name: analyze_text(lang, text) for name, (lang, text) in good_refs.items()
    }
    bad_refs_results = {
        name: analyze_text(lang, text) for name, (lang, text) in bad_refs.items()
    }
    refs_ok = (
        all(not findings for findings in good_refs_results.values())
        and all(bool(findings) for findings in bad_refs_results.values())
    )
    report.check(
        "SELF-TEST", "constant-references-declared",
        refs_ok,
        "SCREAMING acronym references pass only when the same language declares a "
        "const/static/module constant; an undeclared reference, including one "
        "inside a C/C++ const initializer, is rejected",
        f"good={good_refs_results} bad={bad_refs_results}",
    )

    good_rust_external = (
        "fn probe() -> u32 {\n"
        "    let _ = rustix::fs::StatxFlags::MNT_ID;\n"
        "    linux_raw_sys::general::STATX_MNT_ID_UNIQUE\n"
        "}\n"
    )
    bad_rust_external = "fn MNT_ID() {}\n"
    good_python_external = (
        "from http.server import BaseHTTPRequestHandler, HTTPServer, ThreadingHTTPServer\n"
        "import http.client\n"
        "from urllib.parse import urlsplit\n"
        "import urllib.request\n"
        "class Handler(BaseHTTPRequestHandler):\n"
        "    pass\n"
        "def serve():\n"
        "    import urllib3\n"
        "    urlsplit('x')\n"
        "    urllib.request.urlretrieve('https://example.invalid/x', 'x')\n"
        '    http.client.HTTPConnection("x")\n'
        "    try:\n"
        "        pass\n"
        "    except urllib3.exceptions.HTTPError:\n"
        "        pass\n"
        "    return HTTPServer, ThreadingHTTPServer\n"
    )
    bad_python_external = (
        "class HTTPServer:\n    pass\n"
        "def urlsplit():\n    pass\n"
    )
    good_cpp_external = (
        "class Observer final : public QGenericPlugin {\n"
        "  Q_OBJECT\n"
        '  Q_PLUGIN_METADATA(IID QGenericPluginFactoryInterface_iid FILE "observer.json")\n'
        "};\n"
    )
    bad_cpp_external = (
        "void probe() { int IID = 1; }\n"
        "int other() { return IID; }\n"
    )
    trivia = (
        ("rust", '// FileID entryURI\nconst MESSAGE: &str = "FileID entryURI";\n'),
        ("python", '# FileID entryURI\ntext = "FileID entryURI"\n'),
        ("qml", 'Item { // decodeURIComponent fileID\n    property string label: "entryURI"\n}\n'),
        ("cpp", '// fileID entryURI\nconst char *label = "entryURI";\n'),
    )
    external_results = {
        "rust_good": analyze_text("rust", good_rust_external),
        "rust_bad": analyze_text("rust", bad_rust_external),
        "python_good": analyze_text("python", good_python_external),
        "python_bad": analyze_text("python", bad_python_external),
        "cpp_good": analyze_text("cpp", good_cpp_external),
        "cpp_bad": analyze_text("cpp", bad_cpp_external),
    }
    trivia_results = {
        lang: analyze_text(lang, text) for lang, text in trivia
    }
    external_ok = (
        not external_results["rust_good"]
        and bool(external_results["rust_bad"])
        and not external_results["python_good"]
        and bool(external_results["python_bad"])
        and not external_results["cpp_good"]
        and bool(external_results["cpp_bad"])
        and all(not findings for findings in trivia_results.values())
    )
    report.check(
        "SELF-TEST", "external-apis-and-literals",
        external_ok,
        "the documented rustix/linux_raw_sys constants, Python http.server/http.client/"
        "urllib.parse urlsplit/urllib.request urlretrieve/urllib3 names and Qt "
        "Q_PLUGIN_METADATA(IID ...) token pass only as external references; repo "
        "declarations or other uses with the same spellings fail; comments and "
        "string literals are ignored in all languages",
        f"external={external_results} trivia={trivia_results}",
    )


def run(root: Path, report: Report, run_self_test: bool) -> None:
    scan = scan_repository(root)
    check_eng_044(root, report, scan)
    if run_self_test:
        self_tests(report)


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--root", type=Path,
        default=Path(__file__).resolve().parents[2],
    )
    parser.add_argument("--skip-self-test", action="store_true")
    args = parser.parse_args(argv)
    root = args.root.resolve()
    if not (root / "crates").is_dir() or not (root / "qml").is_dir():
        print(f"not a hics-files checkout: {root}", file=sys.stderr)
        return 2
    report = Report()
    run(root, report, not args.skip_self_test)
    return report.emit()


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
