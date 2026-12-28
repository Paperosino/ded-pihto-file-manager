#!/usr/bin/env python3
"""Safely reorder top-level Rust items per REQ-ENG-016.

Only whole top-level items (including attributes, doc comments and inter-item
trivia) are permuted.  Macro items and macro-use modules are hard barriers so
textual macro scope is never changed.  A same-line trailing comment stays with
the item it follows; a trailing doc/attribute or an open block comment stays
with the next item.  The script never edits a file unless --write is given.

This helper is not an acceptance oracle: it only performs a reviewed lexical
split and stable permutation.  Always verify results with
scripts/check-rust-order.py (syn), rustfmt --check, and a semantic diff.
Residual inversions across macro barriers are reported and must be justified
in the specific file rather than forced through a barrier.
"""
from __future__ import annotations

import argparse
import sys
from dataclasses import dataclass, field
from pathlib import Path


@dataclass
class Tok:
    kind: str
    start: int
    end: int

    def text(self, s: str) -> str:
        return s[self.start:self.end]


def is_ident_start(c: str) -> bool:
    return c.isalpha() or c == "_" or ord(c) >= 128


def is_ident_cont(c: str) -> bool:
    return c.isalnum() or c == "_" or ord(c) >= 128


def scan_string(s: str, quote: int) -> int:
    i = quote + 1
    n = len(s)
    while i < n:
        if s[i] == "\\":
            i += 2
            continue
        if s[i] == '"':
            return i + 1
        i += 1
    return n


def raw_string_end(s: str, i: int) -> int | None:
    n = len(s)
    for prefix in ("br", "cr", "r"):
        if not s.startswith(prefix, i):
            continue
        j = i + len(prefix)
        k = j
        while k < n and s[k] == "#":
            k += 1
        if k >= n or s[k] != '"':
            continue
        hashes = k - j
        close = '"' + "#" * hashes
        p = s.find(close, k + 1)
        return n if p < 0 else p + len(close)
    return None


def scan_char_or_lifetime(s: str, i: int) -> int | None:
    n = len(s)
    if i + 1 >= n:
        return None
    j = i + 1
    if s[j] == "\\":
        j += 1
        if j >= n:
            return None
        if s[j] == "x":
            j += 3
        elif s[j] == "u":
            k = s.find("}", j)
            if k < 0:
                return None
            j = k + 1
        else:
            j += 1
        if j < n and s[j] == "'":
            return j + 1
        return None
    if i + 2 < n and s[i + 2] == "'":
        return i + 3
    return None


def tokenize(s: str) -> list[Tok]:
    toks: list[Tok] = []
    i = 0
    n = len(s)
    while i < n:
        c = s[i]
        if c in " \t\r\n":
            i += 1
            continue
        if c == "/" and i + 1 < n and s[i + 1] == "/":
            j = s.find("\n", i)
            i = n if j < 0 else j
            continue
        if c == "/" and i + 1 < n and s[i + 1] == "*":
            depth = 1
            j = i + 2
            while j < n and depth:
                if s.startswith("/*", j):
                    depth += 1
                    j += 2
                elif s.startswith("*/", j):
                    depth -= 1
                    j += 2
                else:
                    j += 1
            i = j
            continue
        end = raw_string_end(s, i)
        if end is not None:
            toks.append(Tok("string", i, end))
            i = end
            continue
        if c == '"':
            end = scan_string(s, i)
            toks.append(Tok("string", i, end))
            i = end
            continue
        if c in ("b", "c") and i + 1 < n and s[i + 1] == '"':
            end = scan_string(s, i + 1)
            toks.append(Tok("string", i, end))
            i = end
            continue
        if c == "b" and i + 1 < n and s[i + 1] == "'":
            end = scan_char_or_lifetime(s, i + 1)
            if end is not None:
                toks.append(Tok("char", i, end))
                i = end
                continue
        if c == "'":
            end = scan_char_or_lifetime(s, i)
            if end is None:
                j = i + 1
                while j < n and is_ident_cont(s[j]):
                    j += 1
                toks.append(Tok("lifetime", i, j))
                i = j
            else:
                toks.append(Tok("char", i, end))
                i = end
            continue
        if c == "r" and i + 1 < n and s[i + 1] == "#" and i + 2 < n and is_ident_start(s[i + 2]):
            j = i + 2
            while j < n and is_ident_cont(s[j]):
                j += 1
            toks.append(Tok("ident", i, j))
            i = j
            continue
        if is_ident_start(c):
            j = i + 1
            while j < n and is_ident_cont(s[j]):
                j += 1
            toks.append(Tok("ident", i, j))
            i = j
            continue
        toks.append(Tok("punct", i, i + 1))
        i += 1
    return toks


OPEN = {"(": ")", "[": "]", "{": "}"}
CLOSE = {")": "(", "]": "[", "}": "{"}


def match_group(toks: list[Tok], s: str, i: int) -> int:
    if i >= len(toks) or toks[i].kind != "punct":
        raise ValueError(f"not a group at {i}: {toks[i].text(s)!r}")
    opener = toks[i].text(s)
    if opener not in OPEN:
        raise ValueError(f"not an opener: {opener!r}")
    stack = [OPEN[opener]]
    j = i + 1
    while j < len(toks):
        t = toks[j]
        if t.kind == "punct":
            ch = t.text(s)
            if ch in OPEN:
                stack.append(OPEN[ch])
            elif ch in CLOSE:
                if not stack or stack[-1] != ch:
                    raise ValueError(f"unbalanced {ch!r} at {t.start}")
                stack.pop()
                if not stack:
                    return j
        j += 1
    raise ValueError("unterminated group")


@dataclass
class Item:
    kind: str
    group: int | None
    attrs: list[str] = field(default_factory=list)
    body_start: int = 0
    body_end: int = 0
    barrier: bool = False
    chunk: str = ""


GROUP = {"use": 0, "value": 1, "type": 2, "impl": 3, "function": 4, "tests": 5}


def skip_attrs(toks: list[Tok], s: str, i: int) -> tuple[int, list[str]]:
    attrs = []
    while i + 1 < len(toks) and toks[i].kind == "punct" and toks[i].text(s) == "#":
        nxt = toks[i + 1].text(s) if toks[i + 1].kind == "punct" else ""
        if nxt == "[":
            j = match_group(toks, s, i + 1)
            attrs.append(s[toks[i].start:toks[j].end])
            i = j + 1
            continue
        if nxt == "!" and i + 2 < len(toks) and toks[i + 2].text(s) == "[":
            j = match_group(toks, s, i + 2)
            attrs.append(s[toks[i].start:toks[j].end])
            i = j + 1
            continue
        break
    return i, attrs


def _unclosed_block_comment(text: str) -> bool:
    i = 0
    while i < len(text):
        if text.startswith("//", i):
            return False
        if text.startswith("/*", i):
            depth = 1
            j = i + 2
            while j < len(text) and depth:
                if text.startswith("/*", j):
                    depth += 1
                    j += 2
                elif text.startswith("*/", j):
                    depth -= 1
                    j += 2
                else:
                    j += 1
            if depth:
                return True
            i = j
        else:
            i += 1
    return False


def _extend_trailing(s: str, end: int, next_start: int | None) -> int:
    """Keep a same-line trailing comment with its item, never a next doc/attr."""
    line_end = s.find("\n", end)
    if line_end < 0:
        line_end = len(s)
    if next_start is not None and next_start < line_end:
        return end
    tail = s[end:line_end]
    if any(marker in tail for marker in ("///", "//!", "/**", "/*!")):
        return end
    if _unclosed_block_comment(tail):
        return end
    return line_end


def parse_items(s: str) -> tuple[list[Item], int, int]:
    toks = tokenize(s)
    items: list[Item] = []
    i = 0
    n = len(toks)
    while i < n:
        start_tok = i
        i, attrs = skip_attrs(toks, s, i)
        if i >= n:
            raise ValueError("dangling attributes at end of file")
        item_start = toks[start_tok].start
        t = toks[i]
        kind = None
        keyword_i = i
        if t.kind == "ident" and t.text(s) == "pub":
            i += 1
            if i < n and toks[i].kind == "punct" and toks[i].text(s) == "(":
                i = match_group(toks, s, i) + 1
        while i < n:
            t = toks[i]
            if t.kind != "ident":
                break
            w = t.text(s)
            if w in ("default", "auto", "safe", "unsafe", "async"):
                i += 1
                continue
            if w == "const":
                j = i + 1
                while j < n:
                    wj = toks[j].text(s) if toks[j].kind == "ident" else ""
                    if wj in ("unsafe", "async", "extern"):
                        j += 1
                        if wj == "extern" and j < n and toks[j].kind == "string":
                            j += 1
                        continue
                    break
                if j < n and toks[j].kind == "ident" and toks[j].text(s) == "fn":
                    kind = "fn"
                    i = j
                    break
                kind = "const"
                i += 1
                break
            if w == "extern":
                j = i + 1
                if j < n and toks[j].kind == "string":
                    j += 1
                if j < n and toks[j].kind == "ident" and toks[j].text(s) == "crate":
                    kind = "extern_crate"
                    i = j + 1
                    break
                if j < n and toks[j].kind == "ident" and toks[j].text(s) == "fn":
                    kind = "fn"
                    i = j
                    break
                kind = "foreign_mod"
                i = j
                break
            if w in ("fn", "struct", "enum", "union", "type", "trait", "impl", "static", "mod", "use"):
                kind = w
                i += 1
                break
            if w == "macro_rules":
                kind = "macro"
                break
            kind = "unknown"
            break
        if kind is None:
            kind = "unknown"
        # Find the end of the item.
        def find_end(start_index: int, mode: str, base: int) -> tuple[int, int]:
            depth = 0
            j = start_index
            while j < n:
                tt = toks[j]
                ch = tt.text(s) if tt.kind == "punct" else ""
                if ch in OPEN:
                    if depth == 0:
                        if mode == "brace" and ch == "{":
                            close = match_group(toks, s, j)
                            return close, toks[close].end
                        if mode == "scan" and ch == "{":
                            close = match_group(toks, s, j)
                            return close, toks[close].end
                    depth += 1
                    j += 1
                    continue
                if ch in CLOSE:
                    depth -= 1
                    j += 1
                    continue
                if depth == 0 and ch == ";":
                    if mode in ("semi", "scan"):
                        return j, tt.end
                j += 1
            raise ValueError(f"cannot find end of {kind} item at line {s.count(chr(10), 0, item_start)+1}")

        if kind in ("fn", "impl", "trait", "enum", "union", "foreign_mod"):
            end_tok, body_end = find_end(keyword_i, "brace", 0)
        elif kind in ("const", "static", "type", "use", "extern_crate"):
            end_tok, body_end = find_end(keyword_i, "semi", 0)
        elif kind in ("struct", "mod"):
            end_tok, body_end = find_end(keyword_i, "scan", 0)
        elif kind == "macro":
            # macro_rules! name { ... } / name ( ... );  or a macro invocation.
            j = keyword_i
            if toks[j].kind == "ident" and toks[j].text(s) == "macro_rules":
                j += 1
            else:
                # generic macro path: find '!'
                while j < n and not (toks[j].kind == "punct" and toks[j].text(s) == "!"):
                    j += 1
            if j >= n or toks[j].text(s) != "!":
                # macro_rules without '!' is impossible; fall back
                raise ValueError(f"expected '!' at {toks[min(j, n-1)].start}")
            j += 1
            if j < n and toks[j].kind == "ident":
                j += 1
            if j >= len(toks) or toks[j].kind != "punct" or toks[j].text(s) not in OPEN:
                raise ValueError(f"expected macro delimiter at {toks[min(j, n-1)].start}")
            close = match_group(toks, s, j)
            end_tok = close
            body_end = toks[close].end
            if close + 1 < n and toks[close + 1].kind == "punct" and toks[close + 1].text(s) == ";":
                end_tok = close + 1
                body_end = toks[end_tok].end
        else:  # unknown: macro invocation or unparsed item
            j = keyword_i
            while j < n:
                tt = toks[j]
                ch = tt.text(s) if tt.kind == "punct" else ""
                if ch == "!":
                    j += 1
                    if j < n and toks[j].kind == "ident":
                        j += 1
                    if j < n and toks[j].kind == "punct" and toks[j].text(s) in OPEN:
                        close = match_group(toks, s, j)
                        end_tok = close
                        body_end = toks[close].end
                        if close + 1 < n and toks[close + 1].text(s) == ";":
                            end_tok = close + 1
                            body_end = toks[end_tok].end
                        break
                    raise ValueError("macro invocation without group")
                if ch == ";":
                    end_tok = j
                    body_end = tt.end
                    break
                if ch == "{":
                    close = match_group(toks, s, j)
                    end_tok = close
                    body_end = toks[close].end
                    break
                j += 1
            else:
                raise ValueError(f"cannot find end of unknown item at {item_start}")
        group = None
        if kind == "use":
            group = GROUP["use"]
        elif kind in ("const", "static"):
            group = GROUP["value"]
        elif kind in ("struct", "enum", "union", "type", "trait"):
            group = GROUP["type"]
        elif kind == "impl":
            group = GROUP["impl"]
        elif kind == "fn":
            group = GROUP["function"]
        elif kind == "mod":
            mod_ident = None
            jj = keyword_i + 1
            if jj < len(toks) and toks[jj].kind == "ident":
                mod_ident = toks[jj].text(s)
            if mod_ident == "tests" and any(
                    a.replace(" ", "").replace("\t", "").replace("\n", "") == "#[cfg(test)]"
                    for a in attrs):
                group = GROUP["tests"]
        barrier = kind in ("macro", "unknown")
        if kind in ("mod", "extern_crate"):
            for a in attrs:
                compact = "".join(a.split())
                if "macro_use" in compact:
                    barrier = True
        item = Item(kind=kind, group=group, attrs=attrs, body_start=item_start,
                    body_end=body_end, barrier=barrier)
        items.append(item)
        i = end_tok + 1
    for idx, item in enumerate(items):
        next_start = items[idx + 1].body_start if idx + 1 < len(items) else None
        item.body_end = _extend_trailing(s, item.body_end, next_start)
    return items, (toks[0].start if toks else 0), (toks[-1].end if toks else 0)


def preamble_end(s: str) -> int:
    """Return offset where the first item (attrs/docs/keyword) begins."""
    i = 0
    n = len(s)
    while i < n:
        c = s[i]
        if c in " \t\r\n":
            i += 1
            continue
        if s.startswith("//", i):
            if s.startswith("///", i) or s.startswith("//!", i):
                # Outer doc starts the first item; inner doc stays in preamble.
                if s.startswith("///", i):
                    return i
                j = s.find("\n", i)
                i = n if j < 0 else j
                continue
            j = s.find("\n", i)
            i = n if j < 0 else j
            continue
        if s.startswith("/*", i):
            if s.startswith("/*!", i):
                depth = 1
                j = i + 3
                while j < n and depth:
                    if s.startswith("/*", j):
                        depth += 1
                        j += 2
                    elif s.startswith("*/", j):
                        depth -= 1
                        j += 2
                    else:
                        j += 1
                i = j
                continue
            if s.startswith("/**", i) and not s.startswith("/**/", i):
                return i
            depth = 1
            j = i + 2
            while j < n and depth:
                if s.startswith("/*", j):
                    depth += 1
                    j += 2
                elif s.startswith("*/", j):
                    depth -= 1
                    j += 2
                else:
                    j += 1
            i = j
            continue
        if s.startswith("#![", i):
            depth = 1
            j = i + 3
            while j < n and depth:
                if s[j] == "[":
                    depth += 1
                elif s[j] == "]":
                    depth -= 1
                j += 1
            i = j
            continue
        if s.startswith("#[", i):
            return i
        return i
    return i


def reorder(s: str) -> tuple[str, list[Item], int]:
    items, _, _ = parse_items(s)
    if not items:
        return s, items, 0
    preamble = preamble_end(s)
    # assign chunk text: leading trivia from previous body end (or preamble end)
    cursor = preamble
    for it in items:
        # body_start must be >= cursor; leading trivia included
        it.chunk = s[cursor:it.body_end]
        cursor = it.body_end
    epilogue = s[items[-1].body_end:]
    # Stably sort classified items within barrier-delimited segments.
    segments: list[list[int]] = []
    current: list[int] = []
    for idx, it in enumerate(items):
        if it.barrier:
            segments.append(current)
            current = []
        else:
            current.append(idx)
    segments.append(current)
    ordered = list(range(len(items)))
    for segment in segments:
        classified = [i for i in segment if items[i].group is not None]
        classified.sort(key=lambda i: items[i].group)
        if not classified:
            continue
        slots = [i for i in segment if items[i].group is not None]
        for slot, source in zip(slots, classified):
            ordered[slot] = source
    out = s[:preamble] + "".join(items[i].chunk for i in ordered) + epilogue
    # Count residual inversions exactly like the syn analyzer (adjacent classified).
    residual = 0
    prev = None
    for i in ordered:
        it = items[i]
        if it.group is None:
            continue
        if prev is not None and it.group < prev:
            residual += 1
        prev = it.group
    return out, items, residual


def inversions(s: str) -> int:
    items, _, _ = parse_items(s)
    prev = None
    count = 0
    for it in items:
        if it.group is None:
            continue
        if prev is not None and it.group < prev:
            count += 1
        prev = it.group
    return count


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--write", action="store_true", help="write changes (default: dry-run report)")
    ap.add_argument("--json", action="store_true")
    ap.add_argument("files", nargs="+", type=Path)
    args = ap.parse_args()
    changed = 0
    failed = 0
    for path in args.files:
        s = path.read_text()
        try:
            before = inversions(s)
            out, items, residual = reorder(s)
            after = inversions(out)
        except Exception as exc:  # noqa: BLE001
            print(f"ERROR {path}: {exc}", file=sys.stderr)
            failed += 1
            continue
        classified = sum(1 for it in items if it.group is not None)
        skipped = len(items) - classified
        print(f"{path}: inversions {before}->{after} residual_across_barriers={residual} "
              f"classified={classified} skipped={skipped} changed={out != s}")
        if out != s:
            changed += 1
            if args.write:
                path.write_text(out)
    print(f"files={len(args.files)} changed={changed} errors={failed}")
    return 1 if failed else 0


if __name__ == "__main__":
    raise SystemExit(main())
