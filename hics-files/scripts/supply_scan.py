"""Fail closed on missing dependency checks, scanner errors or hidden advisories."""
import argparse
import datetime as dt
import hashlib
import json
from pathlib import Path
import re
import tomllib

FILES = Path(__file__).resolve().parents[1]
SECTIONS = ("advisories", "bans", "licenses", "sources")
GPL = "GPL-3.0-or-later"
ALLOWED = {GPL, "MIT", "Apache-2.0", "Apache-2.0 WITH LLVM-exception", "BSD-2-Clause",
           "BSD-3-Clause", "Unicode-3.0", "Zlib", "ISC", "CC0-1.0", "bzip2-1.0.6"}
XXHASH = {"name": "xxhash-rust", "version": "=0.8.21", "allow": ["BSL-1.0"]}
CERTS = {"name": "webpki-root-certs", "version": "=1.0.12", "allow": ["CDLA-Permissive-2.0"]}


def require(ok, message):
    if not ok:
        raise ValueError(message)


def unique(pairs):
    result = dict(pairs)
    require(len(pairs) == len(result), "duplicate report key")
    return result


def read_toml(path):
    return tomllib.loads(path.read_text(encoding="utf-8"))


CHRONO_ID = "RUSTSEC-2026-0543"
CHRONO_REASON = ("chrono 0.4.46 unmaintained only, reviewed 2026-12-29 through 2027-01-29. "
                 "Recheck object_store on lock change.")
REVIEWED_LOCK = "654ecdc861ec9d7b7f061345142c56b9179aecd28f997f5c24b6fa740412f616"


def advisory_review(advisories, lock, today=None):
    today = today or dt.datetime.now(dt.timezone.utc).date()
    require(advisories.get("ignore") == [{"id": CHRONO_ID, "reason": CHRONO_REASON}]
            and dt.date(2026, 12, 29) <= today <= dt.date(2027, 1, 29)
            and hashlib.sha256(lock).hexdigest() == REVIEWED_LOCK,
            "ENG-149: chrono risk review missing, expired or changed graph")


def graph_inputs(root):
    manifest = read_toml(root / "Cargo.toml")
    items = {"workspace": manifest}
    for path in manifest["workspace"]["members"]:
        items[path] = read_toml(root / path / "Cargo.toml")
    raw = json.dumps(items, sort_keys=True, separators=(",", ":")).encode()
    return hashlib.sha256(raw).hexdigest()


def policy(config, root=FILES):
    require(set(config) == set(SECTIONS), "unexpected deny sections or graph filtering")
    advisories = config["advisories"]
    advisory_review(advisories, (root / "Cargo.lock").read_bytes())
    require(advisories.get("unmaintained") == advisories.get("unsound") == "all",
            "scan transitive advisories on the entire graph")
    require(graph_inputs(root) == "fb4c743a896d9ebf3227db0fb9ea7fa9d410dc80dbb150ca7272002971cab6b8",
            "ENG-149: manifests changed, review chrono features and dependency edges")
    require(all(
        key == "ignore" or (key in ("unmaintained", "unsound") and value == "all")
        or (key == "yanked" and value == "deny") for key, value in advisories.items()
    ), "advisory exclusion needs independent review")
    licenses = config["licenses"]
    require(set(licenses) == {"allow", "exceptions"} and set(licenses["allow"]) == ALLOWED
            and licenses["exceptions"] == [CERTS, XXHASH], "license policy or exception changed")
    require(config["sources"] == {"unknown-git": "deny", "unknown-registry": "deny",
            "allow-git": [], "allow-registry": ["https://github.com/rust-lang/crates.io-index"]},
            "source policy changed")
    bans = config["bans"]
    require(bans.get("multiple-versions-include-dev") is True, "dev duplicates excluded")
    require(bans["multiple-versions"] == bans["wildcards"] == "deny"
            and not bans.get("skip-tree"), "open-ended ban exemption")


def licenses(root=FILES):
    policy(read_toml(root / "deny.toml"), root)
    workspace = read_toml(root / "Cargo.toml")["workspace"]
    require(workspace["package"]["license"] == GPL, "workspace SPDX mismatch")
    require(hashlib.sha256((root / "LICENSE").read_bytes()).hexdigest()
            == "3972dc9744f6499f0f9b2dbf76696f2ae7ad8af9b23dde66d6af86c9dfb36986",
            "review changed GPL text")
    package = (root / "packaging/arch/PKGBUILD").read_text()
    require(re.findall(r"^license=.*$", package, re.M) == ["license=('GPL-3.0-or-later')"],
            "Arch SPDX mismatch")
    members = workspace["members"]
    require(members and "crates/hics-fm-app" in members, "missing application")
    names = set()
    for member in members:
        manifest = read_toml(root / member / "Cargo.toml")
        names.add(manifest["package"]["name"])
        require(manifest["package"]["license"] == {"workspace": True},
                "member must inherit workspace license")
    packages = read_toml(root / "Cargo.lock")["package"]
    certs = [p for p in packages if p["name"] == CERTS["name"]]
    require(len(certs) == 1 and "=" + certs[0]["version"] == CERTS["version"]
            and certs[0]["checksum"] == "293198dcebfb821155b5092ab94b5a82ff180eddd7241df3bd6e66a4ffd1a585"
            and hashlib.sha256((root / "vendor/webpki-root-certs/LICENSE").read_bytes()).hexdigest()
            == "e271993808fec50ab29350b39539cdec611a9103f827e0aa26d61da70e2d33f8",
            "review changed CDLA exception")
    hashes = [p for p in packages if p["name"] == XXHASH["name"]]
    require(len(hashes) == 1 and "=" + hashes[0]["version"] == XXHASH["version"]
            and hashes[0].get("source") == "registry+https://github.com/rust-lang/crates.io-index"
            and hashes[0].get("checksum") == "40de123dbb523ebcc00d61ec01840ad192578afc378d859f3429caa38308fad5"
            and hashlib.sha256((root / "vendor/xxhash-rust/LICENSE").read_bytes()).hexdigest()
            == "c9bff75738922193e67fa726fa225535870d2aa1059f91452c411736284ad566",
            "review changed BSL exception")
    require(len(names) == len(members), "duplicate workspace member")
    return names


def deny(text):
    records = [json.loads(line, object_pairs_hook=unique) for line in text.splitlines() if line.strip()]
    require(records and records[-1]["type"] == "summary", "missing final cargo-deny summary")
    summary = records[-1]["fields"]
    require(set(summary) == set(SECTIONS), "missing or unexpected cargo-deny section")
    for values in summary.values():
        require(set(values) == {"errors", "warnings", "notes", "helps"}
                and all(type(n) is int and n >= 0 for n in values.values()), "invalid counters")
    require(summary["licenses"]["helps"] > 0, "empty license scan")
    findings = []
    errors = warnings = 0
    for row in records[:-1]:
        fields = row["fields"]
        if row["type"] == "log":
            require(fields["level"].lower() != "error", "cargo-deny log error")
            continue
        require(row["type"] == "diagnostic", "unexpected cargo-deny record")
        severity = fields["severity"]
        require(severity in {"error", "warning", "note", "help"}, "invalid diagnostic severity")
        errors += severity == "error"
        warnings += severity == "warning"
        if fields.get("code") in {"vulnerability", "unmaintained", "unsound", "notice"}:
            require("advisory" in fields, "missing advisory identity")
        if "advisory" in fields:
            item = fields["advisory"]
            crate = fields["graphs"][0]["Krate"]
            require(item["package"] == crate["name"] and re.fullmatch(r"RUSTSEC-\d{4}-\d{4}", item["id"])
                    and re.fullmatch(r"[a-zA-Z0-9_-]+", crate["name"])
                    and re.fullmatch(r"[0-9][0-9a-zA-Z.+-]*", crate["version"])
                    and re.fullmatch(r"[a-z-]+", fields["code"]), "invalid advisory identity")
            findings.append([crate["name"], crate["version"], item["id"], fields["code"]])
    require(errors == sum(s["errors"] for s in summary.values()), "inconsistent error count")
    require(warnings == sum(s["warnings"] for s in summary.values()), "inconsistent warning count")
    return summary, sorted(findings)


def audit_settings(data, size):
    advisory_count = data["database"]["advisory-count"]
    package_count = data["lockfile"]["dependency-count"]
    require(type(advisory_count) is int and advisory_count > 0
            and type(package_count) is int and package_count == size and size > 0,
            "empty database or incomplete lock")
    settings = data["settings"]
    require(settings["ignore"] == [] and settings["severity"] is None
            and settings["target_arch"] == settings["target_os"] == [], "filtered audit")
    require(isinstance(settings["informational_warnings"], list) and set(settings["informational_warnings"]) >= {"unmaintained", "unsound", "notice"},
            "disabled advisory warnings")


def audit(data, size):
    audit_settings(data, size)
    vulns = data["vulnerabilities"]
    require(vulns["found"] is False and type(vulns["count"]) is int and vulns["count"] == 0
            and vulns["list"] == [], "unresolved audit vulnerabilities")
    accepted = False
    for kind, warnings in data["warnings"].items():
        require(isinstance(warnings, list), "invalid warning list")
        for item in warnings:
            require(not accepted and kind == "unmaintained" and isinstance(item, dict)
                    and item.get("kind") == kind, "unresolved advisory warning")
            advisory, package = item["advisory"], item["package"]
            require(advisory["id"] == CHRONO_ID and advisory["informational"] == kind
                    and package["name"] == advisory["package"] == "chrono"
                    and package["version"] == "0.4.46"
                    and package["source"] == "registry+https://github.com/rust-lang/crates.io-index"
                    and package["checksum"] == "5431821880927e54cba8ee9780c01a498b96e7ae3e8fc9916bdd85c073c1e8cb"
                    and item["versions"]["patched"] == [], "unresolved advisory warning")
            accepted = True
            print("Owner review:", CHRONO_ID, CHRONO_REASON)
    return accepted


def gate(tool, status, text):
    policy(read_toml(FILES / "deny.toml"))
    if tool == "deny":
        summary, findings = deny(text)
        for key in SECTIONS:
            print(key, "errors", summary[key]["errors"], "warnings", summary[key]["warnings"])
        for finding in findings:
            print(*finding)
        require(not findings and not summary["advisories"]["warnings"]
                and not any(s["errors"] for s in summary.values()), "deny findings")
    else:
        accepted = audit(json.loads(text, object_pairs_hook=unique),
                         len(read_toml(FILES / "Cargo.lock")["package"]))
        require(accepted, "reviewed chrono notice absent, recheck database and exception")
    require(status == 0, "scanner failed")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("tool", choices=("deny", "audit"))
    parser.add_argument("status", type=int)
    parser.add_argument("report", type=Path)
    args = parser.parse_args()
    require(args.report.is_file() and not args.report.is_symlink(), "invalid scanner report")
    try:
        gate(args.tool, args.status, args.report.read_text(encoding="utf-8"))
    except (ValueError, KeyError, TypeError, IndexError) as error:
        raise SystemExit(f"{args.tool} rejected: {error}") from None
