#!/usr/bin/env python3
"""Exercise the real registry validator against an in-memory copy of its entries."""
import json
from pathlib import Path
import runpy
import subprocess
import sys
import tempfile
import unittest

root = Path(__file__).resolve().parents[1]
script = root / "scripts/check-requirements.py"
gate = runpy.run_path(str(script))


class Anchors(unittest.TestCase):
    def test_exact_row(self):
        check = gate["check_anchor"]
        row = dict(id="REQ-ARC-024", source="arch", line=1)
        self.assertIsNone(check(row, {"arch": ["| REQ-ARC-024 |"]}))
        for invalid in [0, -1, 2, None, "1", True]:
            self.assertTrue(check(dict(row, line=invalid), {"arch": ["REQ-ARC-024"]}), invalid)
        for text in ["REQ-ARC-023", "REQ-ARC-0240", "no id"]:
            self.assertTrue(check(row, {"arch": [text]}), text)

    def test_cannot_drop_claim_or_promote_an_orphan(self):
        original = (root / "docs/implementation/requirements.json").read_text()
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "registry.json"
            for rid in ["REQ-OPS-944", "REQ-OPS-130", "REQ-ENG-162", "REQ-OPS-132"]:
                doc = json.loads(original)
                rows = doc["requirements"]
                item = next(r for r in rows if r["id"] == rid)
                if rid == "REQ-OPS-944":
                    rows.remove(item)
                elif rid == "REQ-ENG-162":
                    item.pop("decision")
                elif rid == "REQ-OPS-132":
                    item.update(status="excluded")
                else:
                    item.update(status="met", implementation_evidence=["fixture"],
                                verification_evidence=["fixture"])
                path.write_text(json.dumps(doc))
                result = subprocess.run([sys.executable, "-B", script, path], cwd=root,
                                        capture_output=True, text=True, timeout=30)
                self.assertEqual(result.returncode, 1, (rid, result.stdout, result.stderr))
                self.assertIn(rid, result.stdout)


if __name__ == "__main__":
    unittest.main()
