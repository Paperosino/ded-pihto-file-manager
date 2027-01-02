"""No external calls. Use the existing guest receipt fixture."""
from contextlib import redirect_stdout
from io import StringIO
import os
from pathlib import Path
import unittest
from unittest.mock import Mock, patch
import xml.etree.ElementTree as ET

from check_reports import compatibility, load_report, nightly, pr
from test_nightly import receipt


class Reports(unittest.TestCase):
    def test_duplicate_keys(self):
        path = Mock(spec=Path)
        path.is_symlink.return_value = False
        path.is_file.return_value = True
        path.read_text.return_value = '{"jobs":[{"run_attempt":2,"run_attempt":1}]}'
        with self.assertRaisesRegex(ValueError, "duplicate"):
            load_report(path)

    def test_attempt(self):
        jobs = [dict(name=name, run_id=42, run_attempt=1, status="completed",
                     conclusion="success", started_at="2026-01-01T00:00:00Z",
                     completed_at="2026-01-01T00:00:12Z")
                for name in ("revisions", "workspace", "budgets")]
        payload = dict(jobs=jobs, total_count=3)
        self.assertEqual(pr(payload, 42, 1), (12, 12))
        for change in ({"run_id": 42.0}, {"run_attempt": True}, {"run_attempt": 1.0}):
            with patch.dict(jobs[0], change), self.assertRaises(ValueError):
                pr(payload, 42, 1)
        with self.assertRaises(ValueError):
            pr({"jobs": [job | {"run_attempt": 0} for job in jobs], "total_count": 3}, 42, 0)
        del jobs[0]["run_attempt"]
        with self.assertRaises(ValueError):
            pr(payload, 42, 1)

    def test_compatibility(self):
        suites = []
        for agent in range(1, 5):
            report = Mock(spec=Path)
            with patch.dict(os.environ, RUNNER_NAME=str(agent), GITHUB_RUN_ID="12",
                            GITHUB_RUN_ATTEMPT="1", GITHUB_SHA="a"*40), redirect_stdout(StringIO()):
                self.assertEqual(nightly.execute(agent, report, receipt), 0)
            suites.append(ET.fromstring(report.write_bytes.call_args.args[0]))

        def check(sha="a"*40):
            compatibility(map(ET.tostring, suites), 12, 1, sha)

        check()
        with self.assertRaisesRegex(ValueError, "full nightly revision"):
            check("candidate")
        for change in ({"errors": "1"}, {"hostname": " "}, {"hostname": "2 "},
                       {"revision": "old"}, {"attempt": "2"}):
            with patch.dict(suites[0].attrib, change), self.assertRaises(ValueError):
                check()


if __name__ == "__main__":
    unittest.main()
