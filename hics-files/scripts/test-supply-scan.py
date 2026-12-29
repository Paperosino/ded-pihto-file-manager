"""Small offline controls for the hosted dependency job."""
from contextlib import redirect_stdout
import copy
import io
import json
from pathlib import Path
import subprocess
import tempfile
import textwrap
import unittest

from supply_findings import reconcile
from supply_licenses import inventory
import supply_scan as scan


def summary():
    return {"type": "summary", "fields": {
        name: {"errors": 0, "warnings": 0, "notes": 0, "helps": 1 if name == "licenses" else 0}
        for name in scan.SECTIONS}}


def workflow(text):
    header, jobs = text.split("\njobs:\n")
    event = header.split("\n  pull_request:\n")[1].split("\n  schedule:")[0]
    scan.require(event == "    types: [opened, synchronize, reopened, ready_for_review, edited]",
                 "PR events or filters")
    job = jobs.split("\n  scan:\n")[1].split("\n  history:\n")[0]
    scan.require(job.startswith("""    strategy:
      fail-fast: false
      matrix:
        tool: [audit, deny]
    runs-on: ubuntu-24.04
    timeout-minutes: 22
    steps:
      - uses: actions/checkout@v4
        with:
          persist-credentials: false
      - name: Scan the locked graph
        id: scan
        working-directory: hics-files
        shell: bash
        run: |
""") and "continue-on-error" not in job, "scanner coverage")
    return textwrap.dedent(job.split("run: |\n", 1)[1].split("\n      - name: Check audit output")[0])


class ScanTests(unittest.TestCase):
    def test_denials(self):
        clean = json.dumps(summary())
        with redirect_stdout(io.StringIO()):
            scan.gate("deny", 0, clean)
            with self.assertRaisesRegex(ValueError, "scanner failed"):
                scan.gate("deny", 7, clean)
        for text in ("", clean + "\n" + clean, clean.replace('"errors": 0', '"errors": false'),
                     clean.replace('"helps": 1', '"helps": 0'), clean.replace('"errors": 0', '"errors": 1'),
                     clean.replace('"errors": 0', '"errors": 0, "errors": 0')):
            with self.assertRaises((ValueError, KeyError)):
                scan.deny(text)
        warned = summary()
        warned["fields"]["advisories"]["warnings"] = 1
        with redirect_stdout(io.StringIO()), self.assertRaisesRegex(ValueError, "inconsistent warning count"):
            scan.gate("deny", 0, json.dumps(warned))
        for section in scan.SECTIONS:
            obj = summary()
            del obj["fields"][section]
            with self.assertRaises(ValueError):
                scan.deny(json.dumps(obj))

    def test_advisory_warning(self):
        warning = {"type": "diagnostic", "fields": {
            "advisory": {"id": "RUSTSEC-2000-0001", "package": "fixture"},
            "graphs": [{"Krate": {"name": "fixture", "version": "0.1.0"}}],
            "severity": "warning", "code": "unmaintained"}}
        end = summary()
        end["fields"]["advisories"]["warnings"] = 1
        with redirect_stdout(io.StringIO()), self.assertRaisesRegex(ValueError, "deny findings"):
            scan.gate("deny", 0, json.dumps(warning) + "\n" + json.dumps(end))
        with self.assertRaisesRegex(ValueError, "warning count"):
            scan.deny(json.dumps(warning) + "\n" + json.dumps(summary()))
        del warning["fields"]["advisory"]
        with self.assertRaisesRegex(ValueError, "missing advisory"):
            scan.deny(json.dumps(warning) + "\n" + json.dumps(end))
        warning["fields"]["severity"] = "dropped"
        with self.assertRaisesRegex(ValueError, "severity"):
            scan.deny(json.dumps(warning) + "\n" + json.dumps(end))

    def test_chrono_is_only_transitive_via_object_store(self):
        for lock in [scan.FILES / "Cargo.lock", scan.FILES / "fuzz/parsers/Cargo.lock"]:
            packages = scan.read_toml(lock)["package"]
            parents = [(p["name"], p["version"]) for p in packages
                       if any(dep.split()[0] == "chrono" for dep in p.get("dependencies", []))]
            self.assertEqual(parents, [("object_store", "0.14.3")], lock)
            self.assertEqual([p["version"] for p in packages if p["name"] == "chrono"],
                             ["0.4.46"], lock)

    def test_chrono_review_window(self):
        lock = (scan.FILES / "Cargo.lock").read_bytes()
        rules = scan.read_toml(scan.FILES / "deny.toml")["advisories"]
        deadline = scan.dt.date(2027, 1, 29)
        scan.advisory_review(rules, lock, deadline)
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "Cargo.lock").write_bytes(lock)
            manifest = scan.read_toml(scan.FILES / "Cargo.toml")
            for name in ["", *manifest["workspace"]["members"]]:
                target = root / name / "Cargo.toml"
                target.parent.mkdir(parents=True, exist_ok=True)
                target.write_bytes((scan.FILES / name / "Cargo.toml").read_bytes())
            policy = scan.read_toml(scan.FILES / "deny.toml")
            scan.policy(policy, root)
            archive = root / "crates/hics-fm-backend-archive/Cargo.toml"
            archive.write_text(archive.read_text().replace('"tz-system", "tzdb-zoneinfo"', '"tz-system"'))
            with self.assertRaisesRegex(ValueError, "manifests changed"):
                scan.policy(policy, root)
        for date, data in ((deadline + scan.dt.timedelta(days=1), lock),
                           (scan.dt.date(2026, 12, 28), lock), (deadline, lock + b" ")):
            with self.assertRaisesRegex(ValueError, "ENG-149"):
                scan.advisory_review(rules, data, date)

    def test_audit(self):
        clean = {"database": {"advisory-count": 1}, "lockfile": {"dependency-count": 3},
                 "settings": {"ignore": [], "target_arch": [], "target_os": [], "severity": None,
                              "informational_warnings": ["unmaintained", "unsound", "notice"]},
                 "vulnerabilities": {"found": False, "count": 0, "list": []}, "warnings": {}}
        self.assertFalse(scan.audit(clean, 3))
        missing = copy.deepcopy(clean)
        missing["lockfile"]["dependency-count"] = len(scan.read_toml(scan.FILES / "Cargo.lock")["package"])
        with self.assertRaisesRegex(ValueError, "notice absent"):
            scan.gate("audit", 0, json.dumps(missing))
        reviewed = copy.deepcopy(clean)
        notice = {
            "kind": "unmaintained",
            "package": {"name": "chrono", "version": "0.4.46",
                        "source": "registry+https://github.com/rust-lang/crates.io-index",
                        "checksum": "5431821880927e54cba8ee9780c01a498b96e7ae3e8fc9916bdd85c073c1e8cb"},
            "advisory": {"package": "chrono", "id": "RUSTSEC-2026-0543",
                         "informational": "unmaintained"},
            "versions": {"patched": []},
        }
        reviewed["warnings"]["unmaintained"] = [notice]
        with redirect_stdout(io.StringIO()):
            self.assertTrue(scan.audit(reviewed, 3))
        for key, field, value in (("advisory", "id", "RUSTSEC-2026-0001"),
                                  ("advisory", "informational", "unsound"),
                                  ("package", "version", "0.4.47"),
                                  ("package", "source", "git+example"),
                                  ("package", "checksum", "00"), ("versions", "patched", ["1"])):
            altered = copy.deepcopy(reviewed)
            altered["warnings"]["unmaintained"][0][key][field] = value
            with self.assertRaisesRegex(ValueError, "unresolved"):
                scan.audit(altered, 3)
        reviewed["warnings"]["unmaintained"].append(notice)
        with redirect_stdout(io.StringIO()), self.assertRaisesRegex(ValueError, "unresolved"):
            scan.audit(reviewed, 3)
        for key, field, value in (("settings", "ignore", ["RUSTSEC-2000-0001"]),
                                  ("settings", "informational_warnings", []),
                                  ("settings", "target_os", ["linux"]), ("settings", "severity", "high"),
                                  ("vulnerabilities", "list", [{}]), ("vulnerabilities", "found", True),
                                  ("lockfile", "dependency-count", 2), ("database", "advisory-count", 0),
                                  ("database", "advisory-count", True), ("lockfile", "dependency-count", 3.0),
                                  ("warnings", "yanked", [{"advisory": None}]),
                                  ("warnings", "unmaintained", [{"advisory": {"package": "fixture"}}])):
            altered = copy.deepcopy(clean)
            altered[key][field] = value
            with self.assertRaises(ValueError):
                scan.audit(altered, 3)

    def test_union(self):
        item = {"advisory": {"id": "RUSTSEC-2000-0001", "package": "fixture"},
                "package": {"name": "fixture", "version": "0.1.0"},
                "versions": {"patched": [">=1.0.0"]}}
        audit = {"database": {"advisory-count": 1}, "lockfile": {"dependency-count": 1},
                 "settings": {"ignore": [], "target_arch": [], "target_os": [], "severity": None,
                              "informational_warnings": ["unmaintained", "unsound", "notice"]},
                 "vulnerabilities": {"found": True, "count": 1, "list": [item]}, "warnings": {}}
        clean = json.dumps(summary())
        lock = [item["package"]]
        result = reconcile(clean, json.dumps(audit), lock)
        self.assertEqual(result["findings"][0]["scanners"], ["audit"])
        self.assertEqual(result["findings"][0]["patched"], [">=1.0.0"])
        # A shared ID must not hide a second, audit-only warning on the same crate.
        diagnostic = {"type": "diagnostic", "fields": {
            "advisory": item["advisory"], "graphs": [{"Krate": item["package"]}],
            "severity": "error", "code": "vulnerability"}}
        end = summary()
        end["fields"]["advisories"]["errors"] = 1
        raw = json.dumps(diagnostic) + "\n" + json.dumps(end)
        warning = dict(item, advisory=dict(item["advisory"], id="RUSTSEC-2000-0002"),
                       versions={"patched": [">=1.1.0"]})
        mixed = audit | {"database": {"advisory-count": 2}, "warnings": {"unsound": [warning]}}
        rows = reconcile(raw, json.dumps(mixed), lock)["findings"]
        self.assertEqual([(r["id"], r["kind"], r["scanners"], r["patched"]) for r in rows], [
            ("RUSTSEC-2000-0001", "vulnerability", ["audit", "deny"], [">=1.0.0"]),
            ("RUSTSEC-2000-0002", "unsound", ["audit"], [">=1.1.0"]),
        ])
        mixed["warnings"]["unsound"].append(warning)
        with self.assertRaisesRegex(ValueError, "duplicate finding"):
            reconcile(raw, json.dumps(mixed), lock)
        with self.assertRaisesRegex(ValueError, "unknown finding"):
            reconcile(clean, json.dumps(audit), [dict(lock[0], version="0.2.0")])
        for key, value in (("advisory", {"package": "another"}), ("package", {"source": "other"})):
            altered = copy.deepcopy(audit)
            altered["vulnerabilities"]["list"][0][key].update(value)
            with self.assertRaises(ValueError):
                reconcile(clean, json.dumps(altered), lock)
        for key, value in (("warnings", {"unsound": {}}),
                           ("vulnerabilities", dict(audit["vulnerabilities"], count=True))):
            with self.assertRaises(ValueError):
                reconcile(clean, json.dumps(audit | {key: value}), lock)
        audit["vulnerabilities"]["count"] = 0
        with self.assertRaisesRegex(ValueError, "audit counts"):
            reconcile(clean, json.dumps(audit), lock)

    def test_exception_scope(self):
        packages = [
            dict(id="app", name="app", source=None, version="1", license=scan.GPL),
            dict(id="parent", name="rustls-platform-verifier", source="registry", version="1", license="Apache-2.0 OR BSL-1.0"),
            dict(id="cert", name="webpki-root-certs", source="registry", version="1.0.12",
                 license="CDLA-Permissive-2.0",
                 manifest_path=str(scan.FILES / "vendor/webpki-root-certs/Cargo.toml")),
            dict(id="notify", name="notify", source="registry", version="9.0.1", license="MIT"),
            dict(id="hash", name="xxhash-rust", source="registry", version="0.8.21", license="BSL-1.0",
                 manifest_path=str(scan.FILES / "vendor/xxhash-rust/Cargo.toml")),
        ]
        nodes = [dict(id=p["id"], deps=[], dependencies=[]) for p in packages]
        nodes[0]["dependencies"].append("parent")
        nodes[0]["deps"].append(dict(pkg="parent"))
        nodes[1]["dependencies"].append("cert")
        nodes[1]["deps"].append(dict(pkg="cert", dep_kinds=[dict(kind=None, target='cfg(target_arch = "wasm32")')]))
        for idx, child in ((0, "notify"), (3, "hash")):
            nodes[idx]["dependencies"].append(child)
            nodes[idx]["deps"].append(dict(pkg=child))
        data = dict(workspace_members=["app"], packages=packages, resolve=dict(nodes=nodes))
        self.assertEqual(inventory(data, packages, {"app"}), (5, 0))
        for idx, field, value in ((4, "name", "other"), (4, "version", "0.8.22"),
                                  (4, "license", "BSL-1.0 OR MIT"), (3, "name", "other"),
                                  (4, "manifest_path", packages[2]["manifest_path"])):
            altered = copy.deepcopy(data)
            altered["packages"][idx][field] = value
            with self.assertRaisesRegex(ValueError, "BSL"):
                inventory(altered, altered["packages"], {"app"})
        with self.assertRaisesRegex(ValueError, "workspace member mismatch"):
            inventory(data, packages, {"other"})
        detached = copy.deepcopy(data)
        detached["resolve"]["nodes"][0].update(deps=[], dependencies=[])
        with self.assertRaisesRegex(ValueError, "unreachable"):
            inventory(detached, packages, {"app"})
        for field, value in (("license", "MIT"), ("license", ""), ("version", "1.0.13")):
            altered = copy.deepcopy(data)
            altered["packages"][2][field] = value
            with self.assertRaises(ValueError):
                inventory(altered, packages, {"app"})
        with self.assertRaises(ValueError):
            inventory(data, [*packages, dict(name="extra", version="1")], {"app"})
        for index, field, value in ((0, "license", "MIT OR CDLA-Permissive-2.0"),
                                    (2, "license", "CDLA-Permissive-2.0 AND MIT")):
            altered = copy.deepcopy(data)
            altered["packages"][index][field] = value
            with self.assertRaises(ValueError):
                inventory(altered, packages, {"app"})
        with self.assertRaises(ValueError):
            inventory(data, [*packages, packages[0]], {"app"})
        with self.assertRaises(ValueError):
            inventory(data | {"workspace_members": ["app", "app"]}, packages, {"app"})
        hidden = copy.deepcopy(data)
        hidden["resolve"]["nodes"][0]["dependencies"].append("cert")
        with self.assertRaisesRegex(ValueError, "dependency edges"):
            inventory(hidden, packages, {"app"})
        nodes[1]["deps"][0]["dep_kinds"][0]["target"] = None
        with self.assertRaisesRegex(ValueError, "outside reviewed target"):
            inventory(data, packages, {"app"})

    def test_policy(self):
        self.assertIn("hics-fm-app", scan.licenses())
        policy = scan.read_toml(scan.FILES / "deny.toml")
        scan.policy(policy)
        for key in ("unmaintained", "unsound"):
            altered = copy.deepcopy(policy)
            del altered["advisories"][key]
            with self.assertRaisesRegex(ValueError, "transitive"):
                scan.policy(altered)
        for value in (None, False):
            altered = copy.deepcopy(policy)
            if value is None:
                del altered["bans"]["multiple-versions-include-dev"]
            else:
                altered["bans"]["multiple-versions-include-dev"] = value
            with self.assertRaisesRegex(ValueError, "dev duplicates excluded"):
                scan.policy(altered)
        for key, field, value in (("licenses", "allow", [*scan.ALLOWED, "GPL-2.0-only"]),
                                  ("licenses", "exceptions", [{**scan.CERTS, "version": "*"}]),
                                  ("licenses", "exceptions", [scan.CERTS, {**scan.XXHASH, "version": "*"}]),
                                  ("licenses", "private", {"ignore": True}),
                                  ("advisories", "ignore", ["RUSTSEC-2000-0001"]),
                                  ("sources", "unknown-git", "allow"), ("bans", "wildcards", "warn")):
            altered = copy.deepcopy(policy)
            altered[key][field] = value
            with self.assertRaises(ValueError):
                scan.policy(altered)

    def test_hosted_step(self):
        text = (scan.FILES.parent / ".github/workflows/files-supply.yml").read_text()
        body = workflow(text)
        for change in (text.replace("  pull_request:", "  pull_request:\n    paths: [src/**]"),
                       text.replace("tool: [audit, deny]", "tool: [audit]"),
                       text.replace("  scan:", "  scan:\n    continue-on-error: true")):
            with self.assertRaises(ValueError):
                workflow(change)
        # Run the actual shell block without network, Cargo installation or submitted scripts.
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "scripts").mkdir()
            (root / "scripts/supply_scan.py").write_text(
                "import os,sys\nfrom pathlib import Path\n"
                "assert sys.argv[2] == os.environ['SCAN_RC'] and Path(sys.argv[3]).read_text() == 'report\\n'\n"
                "Path('verified').write_text(sys.argv[1])\n"
                "sys.exit(int(os.environ['GATE_RC']))\n")
            (root / "scripts/supply_licenses.py").write_text(
                "import os,sys\nfrom pathlib import Path\nif sys.stdin.read() != 'metadata\\n': sys.exit(34)\n"
                "Path('licensed').touch()\nsys.exit(int(os.environ['LICENSE_RC']))\n")
            (root / "audit.json").write_text("stale checkout data")
            for tool in ("deny", "audit"):
                script = body.replace("${{ matrix.tool }}", tool)
                expected = ("+1.99.0 deny --locked --workspace --all-features --format json "
                            "check advisories bans licenses sources" if tool == "deny" else "+1.99.0 audit --json")
                cases = [(0, 0, 0, 0), (7, 0, 0, 0), (0, 8, 0, 0)]
                if tool == "deny":
                    cases.extend([(0, 0, 9, 0), (0, 0, 0, 10)])
                for status, gate, metadata, license_rc in cases:
                    licensed = root / "licensed"
                    licensed.unlink(missing_ok=True)
                    verified = root / "verified"
                    verified.unlink(missing_ok=True)
                    prefix = f"""
rustup() {{ :; }}
cargo() {{
    if [[ "$2" == install ]]; then return 0; fi
    if [[ "$*" == "+1.99.0 metadata --locked --all-features --format-version 1" ]]; then
        echo metadata
        return {metadata}
    fi
    [[ "$*" == "{expected}" ]] || return 23
    echo report
    return {status}
}}
"""
                    result = subprocess.run(["bash", "-c", prefix + script], cwd=root,
                                            env={"PATH": "/usr/bin:/bin", "RUNNER_TEMP": tmp,
                                                 "SCAN_RC": str(status), "GATE_RC": str(gate),
                                                 "LICENSE_RC": str(license_rc),
                                                 "GITHUB_OUTPUT": str(root / "output")},
                                            capture_output=True, timeout=10)
                    self.assertEqual(result.returncode, status or gate or metadata or license_rc, result.stderr)
                    self.assertEqual(licensed.exists(), tool == "deny")
                    if not (metadata or license_rc):
                        self.assertEqual(verified.read_text(), tool)
                    self.assertFalse(list(root.glob("deny-*")))
                    self.assertEqual((root / "audit.json").read_text(), "stale checkout data")
                    if tool == "audit":
                        key, value = (root / "output").read_text().splitlines()[-1].split("=", 1)
                        self.assertEqual(key, "audit_path")
                        self.assertEqual(Path(value).read_text(), "report\n")


if __name__ == "__main__":
    unittest.main()
