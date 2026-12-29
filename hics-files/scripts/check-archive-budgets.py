"""Recompute chapter 16 §12.1 from the published measurements, independently of Rust."""
import hashlib
import json
import re
import sys
from pathlib import Path
import xml.etree.ElementTree as ET


def unique(pairs):
    obj = dict(pairs)
    if len(obj) != len(pairs):
        raise ValueError("duplicate key")
    return obj


def check(report):
    samples = report["samples_ns"]
    results = report["results"]
    if not isinstance(samples, dict) or not isinstance(results, dict):
        raise ValueError("invalid measurements")
    if any(type(n) is not int or n <= 0 for n in samples.values()):
        raise ValueError("invalid duration")

    cp = samples.get("cp")
    limits = dict(
        open_10k_cold=120_000_000, open_10k_warm=40_000_000, open_100k_cold=900_000_000,
        list_root=16_000_000, list_subdir=4_000_000, store=25_000_000,
        deflate=60_000_000, lzma=180_000_000, extract_small=1_200_000_000,
        extract_large=3 * cp if cp else None, create=4 * cp if cp else None,
        delete=3_000_000_000, fuse=524_288_000,
    )
    reference = (report["reference"] is True and report["filesystem"] == "ext4"
                 and bool(re.fullmatch(r"nvme[0-9]+n[0-9]+(?:p[0-9]+)?", report.get("nvme_node") or "")))
    print("### Archive budgets (§12.1)")
    print(f"\nReference storage: {reference}. cp (ns): {cp or 'missing'}.\n")
    print("| Case | Time (ns) | Budget (ns) | Verdict |")
    print("|---|---:|---:|---|")
    valid = (samples.keys() == limits.keys() | {"cp"} and results.keys() == limits.keys())
    for name, limit in limits.items():
        ns = samples.get(name)
        row = results.get(name)
        if not ns or not limit:
            verdict = "MISSING"
        elif ns > limit:
            verdict = "FAIL"
        elif (not isinstance(row, dict) or type(row.get("ns")) is not int
              or type(row.get("limit_ns")) is not int or row["ns"] != ns
              or row["limit_ns"] != limit or row.get("pass") is not True):
            verdict = "INVALID"
        else:
            verdict = "PASS"
        print(f"| {name} | {ns or '—'} | {limit or '—'} | {verdict} |")
        valid &= verdict == "PASS"

    rate = report["fuse_bytes_per_second"]
    return (valid and type(rate) is int and rate == 104_857_600_000_000_000 // samples["fuse"]
            and reference and report["errors"] == {} and report["passed"] is True)


def artifact(path, limit):
    path = Path(path)
    if path.is_symlink() or not path.is_file():
        raise ValueError("expected regular archive artifact")
    with path.open("rb") as stream:
        data = stream.read(limit + 1)
    if len(data) > limit:
        raise ValueError("oversized archive artifact")
    return data


def published(raw, digest, junit):
    if hashlib.sha256(raw).hexdigest() != digest:
        raise ValueError("published JSON differs from the original")
    verdict = artifact(junit, 4096)
    if b"<!" in verdict or b"\0" in verdict:
        raise ValueError("unexpected verdict format")
    suite = ET.fromstring(verdict)
    name = "files-archive-budgets"
    if (suite.tag != "testsuite" or suite.attrib != dict(name=name, tests="1", failures="0")
            or any(text.strip() for text in suite.itertext())
            or len(suite) != 1 or suite[0].tag != "testcase" or len(suite[0])
            or suite[0].attrib != dict(classname=name, name="archive")):
        raise ValueError("missing or failed archive job verdict")


if __name__ == "__main__":
    try:
        path, *args = sys.argv[1:]
        raw = artifact(path, 64 * 1024)
        ok = check(json.loads(raw, object_pairs_hook=unique))
        if args:
            if len(args) != 3 or args[0] != "--published":
                raise ValueError("invalid publication arguments")
            published(raw, *args[1:])
    except (ValueError, KeyError, TypeError, OSError, RecursionError, ET.ParseError):
        sys.exit("Invalid or missing archive benchmark report")
    print("\nArchive gate:", "PASS" if ok else "FAIL")
    sys.exit(0 if ok else 1)
