"""Regression tests for the process guard, independent of production receipts."""
import json
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import Mock, patch

import work_guard as guard


class GuardTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory(dir=os.getenv("TMPDIR", "/var/tmp"))
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.history = guard.History(self.root)
        self.ids = [f"REQ-OPS-{n:03d}" for n in range(20)]
        self.plan = "План — " + ", ".join(self.ids)

    def test_scope_and_explicit_exception(self):
        self.assertEqual(guard.cohort(self.plan,self.ids),self.ids)
        for plan in (self.plan+", REQ-OPS-001",self.plan+", REQ-FOO-001","План — REQ-OPS-001"):
            with self.assertRaises(ValueError):
                guard.cohort(plan,self.ids)
        small = "План — REQ-OPS-001\nПричина малого блока — срочное устранение риска потери данных"
        self.assertEqual(guard.cohort(small,self.ids),self.ids[1:2])
        base = Mock(rows=self.ids)
        base.matrices.return_value = {"20261218T000000Z.md"}
        base.read.return_value = self.plan
        current = Mock(rows=self.ids)
        current.matrices.return_value = base.matrices.return_value
        current.read.return_value = small
        with self.assertRaisesRegex(ValueError,"reduced"):
            guard.check_sessions(current,base)

    def pulse(self, n, focus=0, artifact=None):
        path = self.root/"proof"
        path.write_text(str(n if artifact is None else artifact))
        self.history.checkpoint("session",self.ids,self.ids[focus],path,
                                f"measured specific result {n}", self.ids[:2])

    def test_repeat_and_switch(self):
        self.pulse(1)
        with self.assertRaisesRegex(ValueError,"SWITCH"):
            self.pulse(2,artifact=1)
        self.pulse(3,focus=1)
        self.pulse(4)

    def test_third_round_and_duplicate_finding(self):
        self.pulse(1)
        self.pulse(2)
        with self.assertRaisesRegex(ValueError,"SWITCH"):
            self.pulse(3)
        self.pulse(4,focus=1)
        with self.assertRaisesRegex(ValueError,"SWITCH"):
            self.pulse(4,focus=1,artifact=5)

    def test_repeat_failure_and_context(self):
        (self.root/"steps.json").write_text(json.dumps({"build":{"status":"FAIL"}}))
        for _ in range(2):
            self.history.before("same")
            self.history.report("same",self.root,"fail",self.ids,self.ids[:2])
        with self.assertRaisesRegex(ValueError,"REPLAN"):
            self.history.before("same")
        self.history.before("different")
        with patch.object(guard.time,"time",return_value=0):
            self.history.before("same")

    def test_diagnostic_repetition_and_receipt_counts(self):
        for _ in range(2):
            self.history.before("same")
            self.history.report("same",self.root,"diagnostic",self.ids,self.ids[2:])
        report = json.loads((self.root/"work-summary.json").read_text())
        self.assertEqual(report["reused_receipts"], self.ids[:2])
        with self.assertRaisesRegex(ValueError,"REPLAN"):
            self.history.before("same")

    def test_pending_review_and_ci_isolation(self):
        for name in ("result.json","review.json"):
            (self.root/name).write_text("{}")
        self.history.report("first",self.root,"review",self.ids,self.ids[:2])
        with self.assertRaisesRegex(ValueError,"--finish"):
            self.history.before("first")
        (self.root/"result.json").unlink()
        self.history.before("first")
        self.history.report(None,self.root,"ci",self.ids,self.ids)
        self.assertEqual(len(self.history.events()),1)


if __name__ == "__main__":
    unittest.main()
