#!/usr/bin/env python3
"""REQ-API-014: inspect public Rustdoc signatures, including expanded private aliases."""
from html import unescape
import json
from pathlib import Path
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[2]
HEADERS = re.compile(r'<(?:pre class="rust item-decl"|h4 class="code-header")>(.*?)</(?:pre|h4)>', re.S)
DYNAMIC = re.compile(r"Box<dyn(?:[\w:]+::)?Error(?:[+>])")
STRING = re.compile(r"(?:&(?:'\w+)?str|(?:std::string::)?String)$")
# Fail closed on changes to Rustdoc markup or omission of a previously affected module.
EXPECTED = {
    "hics_fm_storage/fn.execute.html": "Result<Value,StorageError>",
    "hics_fm_storage/native/struct.Browser.html": "Result<&str,StorageError>",
    "hics_fm_search/fn.search.html": "Result<String,SearchError>",
    "hics_fm_core/test_support/fn.verified_second_filesystem.html": "Result<Option<PathBuf>,FixtureError>",
}


def signatures(page):
    for fragment in HEADERS.findall(page):
        yield "".join(unescape(re.sub(r"<[^>]*>", "", fragment)).split())


def forbidden(signature):
    if DYNAMIC.search(signature):
        return True
    # Ignore String on the success side, including nested tuples and generic arguments.
    for start in re.finditer(r"Result<", signature):
        depth = 0
        comma = None
        for i in range(start.end(), len(signature)):
            char = signature[i]
            if char in "<([":
                depth += 1
            elif char == ">" and signature[i-1] == "-":
                continue
            elif char == ">" and not depth:
                if comma and STRING.fullmatch(signature[comma+1:i]):
                    return True
                break
            elif char in ">)]":
                depth -= 1
            elif char == "," and not depth:
                comma = i
    return False


def main():
    controls = {
        "Result<Option<PathBuf>,Box<dynError>>": True,
        "Result<(),Box<dynstd::error::Error+Send+Sync>>": True,
        "Result<Vec<(u8,String)>,&'staticstr>": True,
        "Future<Output=Result<(),String>>": True,
        "Result<String,SearchError>": False,
        "Result<(),Box<Error>>": False,
        "Result<(&str,String),StorageError>": False,
    }
    for sample, expected in controls.items():
        if forbidden(sample) != expected:
            sys.exit(f"FAIL REQ-API-014 detector control: {sample}")
    flags = ["--offline", "--locked"]
    meta = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--no-deps", "--format-version", "1", *flags], cwd=ROOT))
    libs = {t["name"] for p in meta["packages"] if p["id"] in meta["workspace_members"]
            for t in p["targets"] if "lib" in t["kind"]}
    doc = Path(meta["target_directory"]) / "doc"
    for mode in ("default", "all"):
        extra = ["--all-features"] if mode == "all" else []
        subprocess.run(["cargo", "doc", "--workspace", "--lib", "--no-deps", *flags, *extra],
                       check=True, cwd=ROOT)
        pending = set(EXPECTED)
        count = 0
        for lib in sorted(libs):
            folder = doc / lib
            if not (folder / "index.html").is_file():
                sys.exit(f"FAIL REQ-API-014 missing library: {lib}")
            for page in folder.rglob("*.html"):
                key = page.relative_to(doc).as_posix()
                for sig in signatures(page.read_text(encoding="utf-8")):
                    count += 1
                    if forbidden(sig):
                        sys.exit(f"FAIL REQ-API-014 {key}: {sig[:250]}")
                    if key in pending and EXPECTED[key] in sig:
                        pending.remove(key)
        if pending:
            sys.exit(f"FAIL REQ-API-014 missing signatures: {sorted(pending)}")
        print(f"PASS REQ-API-014 {mode}: {len(libs)} libraries, {count} declarations")
    print("SUMMARY api-014: 2 PASS, 0 FAIL/GAP; 1 ids covered")


if __name__ == "__main__":
    main()
