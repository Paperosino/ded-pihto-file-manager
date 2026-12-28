"""Reconcile local scanner output by package, version and RustSec ID. Never waive a finding."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess

from supply_scan import FILES, audit_settings, deny, read_toml, require, unique


def reconcile(raw_deny, raw_audit, lock):
    counts, diagnosed = deny(raw_deny)
    report = json.loads(raw_audit, object_pairs_hook=unique)
    audit_settings(report, len(lock))
    packages = {(p["name"], p["version"]) for p in lock}
    vulnerabilities = report["vulnerabilities"]
    require(type(vulnerabilities["count"]) is int and isinstance(vulnerabilities["list"], list)
            and vulnerabilities["count"] == len(vulnerabilities["list"])
            and vulnerabilities["found"] is bool(vulnerabilities["list"]), "audit counts")
    records = {}

    def add(key, scanner, patched):
        name, version, advisory, kind = key
        require((name, version) in packages and re.fullmatch(r"RUSTSEC-\d{4}-\d{4}", advisory)
                and kind in {"vulnerability", "unmaintained", "unsound", "notice"}, "unknown finding")
        entry = records.setdefault(key, {"package": name, "version": version, "id": advisory,
                                         "kind": kind, "scanners": [], "patched": patched})
        require(scanner not in entry["scanners"], "duplicate finding")
        entry["scanners"].append(scanner)

    def audited(kind, item):
        package = item["package"]
        require(item["advisory"]["package"] == package["name"], "audit package mismatch")
        require(any(row["name"] == package["name"] and row["version"] == package["version"]
                    and row.get("source") == package.get("source") for row in lock),
                "unknown finding source")
        add((package["name"], package["version"], item["advisory"]["id"], kind),
            "audit", (item.get("versions") or {}).get("patched", []))

    for item in vulnerabilities["list"]:
        audited("vulnerability", item)
    other_warnings = 0
    for kind, entries in report["warnings"].items():
        require(isinstance(entries, list), "invalid audit warnings")
        for item in entries:
            if item["advisory"] is not None:
                audited(kind, item)
            else:
                other_warnings += 1
    for row in diagnosed:
        add(tuple(row), "deny", None)
    return {"summary": counts, "lock_packages": len(lock),
            "audit_non_advisory_warnings": other_warnings,
            "rustsec_advisories": report["database"]["advisory-count"],
            "findings": [records[k] for k in sorted(records)]}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("database", type=Path)
    parser.add_argument("deny_jsonl", type=Path)
    parser.add_argument("audit_json", type=Path)
    args = parser.parse_args()
    lockfile = FILES / "Cargo.lock"
    result = reconcile(args.deny_jsonl.read_text(), args.audit_json.read_text(),
                       read_toml(lockfile)["package"])
    result["database_checkout"] = subprocess.check_output(
        ["git", "-C", args.database, "rev-parse", "HEAD"], text=True).strip()
    result["sha256"] = {p.name: hashlib.sha256(p.read_bytes()).hexdigest() for p in
                        (lockfile, FILES / "deny.toml", args.deny_jsonl, args.audit_json)}
    print(json.dumps(result, indent=2))
    blocked = (result["findings"] or result["audit_non_advisory_warnings"]
               or result["summary"]["advisories"]["warnings"]
               or any(row["errors"] for row in result["summary"].values()))
    raise SystemExit(int(bool(blocked)))
