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
        with redirect_stdout(io.StringIO()), self.assertRaisesRegex(ValueError, "deny findings"):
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
        with redirect_stdout(io.StringIO()), self.assertRaisesRegex(ValueError, "deny findings"):
            scan.gate("deny", 0, json.dumps(warning) + "\n" + json.dumps(summary()))

    def test_audit(self):
        clean = {"database": {"advisory-count": 1}, "lockfile": {"dependency-count": 3},
                 "settings": {"ignore": [], "target_arch": [], "target_os": [], "severity": None,
                              "informational_warnings": ["unmaintained", "unsound", "notice"]},
                 "vulnerabilities": {"found": False, "count": 0, "list": []}, "warnings": {}}
        scan.audit(clean, 3)
        for key, field, value in (("settings", "ignore", ["RUSTSEC-2000-0001"]),
                                  ("settings", "informational_warnings", []),
                                  ("settings", "target_os", ["linux"]), ("settings", "severity", "high"),
                                  ("vulnerabilities", "list", [{}]), ("vulnerabilities", "found", True),
                                  ("lockfile", "dependency-count", 2), ("database", "advisory-count", 0),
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
        with self.assertRaisesRegex(ValueError, "unknown finding"):
            reconcile(clean, json.dumps(audit), [dict(lock[0], version="0.2.0")])
        audit["vulnerabilities"]["count"] = 0
        with self.assertRaisesRegex(ValueError, "audit counts"):
            reconcile(clean, json.dumps(audit), lock)

    def test_exception_scope(self):
        packages = [
            dict(id="app", name="app", source=None, version="1", license=scan.GPL),
            dict(id="parent", name="rustls-platform-verifier", source="registry", version="1", license="MIT"),
            dict(id="cert", name="webpki-root-certs", source="registry", version="1.0.12",
                 license="CDLA-Permissive-2.0",
                 manifest_path=str(scan.FILES / "vendor/webpki-root-certs/Cargo.toml")),
        ]
        nodes = [dict(id=p["id"], deps=[]) for p in packages]
        nodes[1]["deps"].append(dict(pkg="cert", dep_kinds=[dict(kind=None, target='cfg(target_arch = "wasm32")')]))
        data = dict(workspace_members=["app"], packages=packages, resolve=dict(nodes=nodes))
        self.assertEqual(inventory(data, packages, 1), (3, 0))
        for field, value in (("license", "MIT"), ("license", ""), ("version", "1.0.13")):
            altered = copy.deepcopy(data)
            altered["packages"][2][field] = value
            with self.assertRaises(ValueError):
                inventory(altered, packages, 1)
        with self.assertRaises(ValueError):
            inventory(data, [*packages, dict(name="extra", version="1")], 1)
        nodes[1]["deps"][0]["dep_kinds"][0]["target"] = None
        with self.assertRaisesRegex(ValueError, "outside reviewed target"):
            inventory(data, packages, 1)

    def test_policy(self):
        self.assertGreater(scan.licenses(), 0)
        policy = scan.read_toml(scan.FILES / "deny.toml")
        for key, field, value in (("licenses", "allow", [*scan.ALLOWED, "GPL-2.0-only"]),
                                  ("licenses", "exceptions", [{**scan.CERTS, "version": "*"}]),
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
                "import sys\nfrom pathlib import Path\n"
                "assert sys.argv[1:3] == [sys.argv[1], '0'] and Path(sys.argv[3]).read_text() == 'report\\n'\n"
                "Path('verified').write_text(sys.argv[1])\n")
            (root / "scripts/supply_licenses.py").write_text(
                "import sys\nif sys.stdin.read() != 'metadata\\n': sys.exit(34)\n")
            (root / "audit.json").write_text("stale checkout data")
            for tool in ("deny", "audit"):
                script = body.replace("${{ matrix.tool }}", tool)
                expected = ("+1.99.0 deny --locked --workspace --all-features --format json "
                            "check advisories bans licenses sources" if tool == "deny" else "+1.99.0 audit --json")
                for status in (0, 7):
                    verified = root / "verified"
                    verified.unlink(missing_ok=True)
                    prefix = f"""
rustup() {{ :; }}
cargo() {{
    if [[ "$2" == install ]]; then return 0; fi
    if [[ "$*" == "+1.99.0 metadata --locked --all-features --format-version 1" ]]; then
        echo metadata
        return 0
    fi
    [[ "$*" == "{expected}" ]] || return 23
    echo report
    return {status}
}}
"""
                    result = subprocess.run(["bash", "-c", prefix + script], cwd=root,
                                            env={"PATH": "/usr/bin:/bin", "RUNNER_TEMP": tmp,
                                                 "GITHUB_OUTPUT": str(root / "output")},
                                            capture_output=True, timeout=10)
                    self.assertEqual(result.returncode == 0, status == 0, result.stderr)
                    if status == 0:
                        self.assertEqual(verified.read_text(), tool)
                    self.assertFalse(list(root.glob("deny-*")))
                    self.assertEqual((root / "audit.json").read_text(), "stale checkout data")
                    if tool == "audit":
                        key, value = (root / "output").read_text().splitlines()[-1].split("=", 1)
                        self.assertEqual(key, "audit_path")
                        self.assertEqual(Path(value).read_text(), "report\n")


if __name__ == "__main__":
    unittest.main()
