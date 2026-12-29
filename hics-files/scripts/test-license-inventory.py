"""Positive and adversarial checks for the REQ-UX-026 license inventory."""
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

import runpy

import types

licenses = types.SimpleNamespace(**runpy.run_path(
    str(Path(__file__).resolve().with_name("check-licenses.py"))))

ROOT = Path(__file__).resolve().parents[1]


def write(root: Path, relative: str, text: str) -> Path:
    path = root / relative
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding="utf-8")
    return path


def fixture(tmp: Path, packages: list[dict]) -> dict:
    root = tmp / "repo"
    write(root, "LICENSE", "GNU GENERAL PUBLIC LICENSE\nVersion 3, 29 June 2007\n")
    write(root, "Cargo.toml", '[workspace]\n[workspace.package]\nlicense = "GPL-3.0-or-later"\n')
    write(root, "packaging/arch/PKGBUILD",
          "license=('GPL-3.0-or-later')\ndepends=('qt6-base' 'sqlite')\n")
    write(root, "CMakeLists.txt", "\n".join((
        "install(FILES LICENSE DESTINATION share/licenses/hics-files COMPONENT Licenses)",
        "collect-notices.py THIRD_PARTY_NOTICES.md licenses/hics-files",
        "data/fonts/GoogleSansFlex-LICENSE data/fonts/MaterialSymbols-LICENSE",
        *licenses.VENDOR,
    )))
    write(root, "docs/implementation/LICENSE_INVENTORY.md", "| `qt6-base` | LGPL-3.0 |\n| `sqlite` | Public Domain |\n")
    write(root, "data/fonts/GoogleSansFlex-LICENSE", "SIL Open Font License, Version 1.1\n")
    write(root, "data/fonts/MaterialSymbols-LICENSE", "Apache License Version 2.0\n")
    for relative in (*licenses.VENDOR, "vendor/lopdf/UPSTREAM.md",
                     "vendor/suppaftp/HICS.md", "vendor/qt-build-utils/UPSTREAM.md"):
        write(root, relative, "license text\n")
    records = []
    for name, version, expression in packages:
        directory = tmp / f"pkg-{name}-{version}"
        directory.mkdir(exist_ok=True)
        (directory / "LICENSE").write_text(f"text of {name}\n", encoding="utf-8")
        records.append({"name": name, "version": version, "license": expression,
                        "source": "registry+test", "id": f"{name} {version}",
                        "manifest_path": str(directory / "Cargo.toml")})
    return {"packages": records, "workspace_members": []}


class Inventory(unittest.TestCase):
    def test_expression_semantics(self):
        self.assertTrue(licenses.compatible("GPL-3.0-or-later"))
        self.assertTrue(licenses.compatible("MIT OR GPL-3.0-or-later"))
        self.assertTrue(licenses.compatible("Apache-2.0/MIT"))
        self.assertTrue(licenses.compatible("(MIT OR Apache-2.0) AND Unicode-3.0"))
        self.assertTrue(licenses.compatible("CDLA-Permissive-2.0", "webpki-root-certs", "1.0.12"))
        self.assertFalse(licenses.compatible("CDLA-Permissive-2.0", "other", "1.0.0"))
        self.assertTrue(licenses.compatible("BSL-1.0", "xxhash-rust", "0.8.21"))
        self.assertFalse(licenses.compatible("BSL-1.0", "other", "0.8.21"))
        self.assertFalse(licenses.compatible("BSL-1.0", "xxhash-rust", "0.8.22"))
        self.assertFalse(licenses.compatible("BSL-1.0 AND MIT", "xxhash-rust", "0.8.21"))
        self.assertFalse(licenses.compatible("GPL-2.0-only"))
        self.assertFalse(licenses.compatible("MIT AND GPL-2.0-only"))
        self.assertFalse(licenses.compatible("SSPL-1.0"))
        with self.assertRaises(ValueError):
            licenses.compatible("MIT OR")
        with self.assertRaises(ValueError):
            licenses.compatible("Apache-2.0 WITH")

    def test_fixture_and_mutations(self):
        with tempfile.TemporaryDirectory() as name:
            tmp = Path(name)
            meta = fixture(tmp, [("hics-fm-app", "0.1.0", "GPL-3.0-or-later"),
                                 ("demo", "1.0.0", "MIT OR Apache-2.0")])
            root = tmp / "repo"
            result = {name: ok for name, ok, _ in licenses.check(root, meta)}
            self.assertTrue(all(result.values()), result)
            # Prohibited license must fail the dependency check.
            bad_meta = json.loads(json.dumps(meta))
            bad_meta["packages"][1]["license"] = "GPL-2.0-only"
            result = {name: ok for name, ok, _ in licenses.check(root, bad_meta)}
            self.assertFalse(result["dependency licenses"])
            # Missing bundled font license must fail.
            (root / "data/fonts/MaterialSymbols-LICENSE").unlink()
            result = {name: ok for name, ok, _ in licenses.check(root, meta)}
            self.assertFalse(result["bundled notices"])
            fixture(tmp, [("hics-fm-app", "0.1.0", "GPL-3.0-or-later")])
            # Dropping the install rule must fail.
            cmake = root / "CMakeLists.txt"
            cmake.write_text(cmake.read_text().replace("collect-notices.py", ""), encoding="utf-8")
            result = {name: ok for name, ok, _ in licenses.check(root, meta)}
            self.assertFalse(result["install wiring"])
            fixture(tmp, [("hics-fm-app", "0.1.0", "GPL-3.0-or-later")])
            # Undocumented system package must fail.
            (root / "docs/implementation/LICENSE_INVENTORY.md").write_text(
                "| `qt6-base` | LGPL-3.0 |\n", encoding="utf-8")
            result = {name: ok for name, ok, _ in licenses.check(root, meta)}
            self.assertFalse(result["component inventory"])
            # Missing upstream license file is reported, not silently dropped.
            fixture(tmp, [("hics-fm-app", "0.1.0", "GPL-3.0-or-later"),
                          ("bare", "1.0.0", "MIT")])
            (tmp / "pkg-bare-1.0.0/LICENSE").unlink()
            module = runpy.run_path(str(ROOT / "scripts/collect-notices.py"))
            report = module["collect"](meta | {"packages": [
                {"name": "bare", "version": "1.0.0", "license": "MIT", "source": "registry",
                 "id": "bare 1.0.0", "manifest_path": str(tmp / "pkg-bare-1.0.0/Cargo.toml")}]},
                root)
            rendered = module["render"](report)
            self.assertTrue(report["missing"])
            self.assertIn("bare 1.0.0", rendered)
            self.assertIn("without a bundled license file", rendered)

    def test_repository_inventory(self):
        process = subprocess.run([sys.executable, "-B", str(ROOT / "scripts/check-licenses.py")],
                                 cwd=ROOT, text=True, capture_output=True)
        self.assertEqual(process.returncode, 0, process.stdout + process.stderr)
        self.assertIn("SUMMARY REQ-UX-026:", process.stdout)


if __name__ == "__main__":
    unittest.main(verbosity=0)
