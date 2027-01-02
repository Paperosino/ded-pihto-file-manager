"""Negative controls use no storage fixtures or benchmark results."""
import unittest
import json
import os
import tempfile
from vfs_budget_contract import NAMES, SPEC, WORKFLOW, parse, workflow
import vfs_budgets as runner
from pathlib import Path
from unittest.mock import patch

from vfs_budgets import BUDGET, disk, trace_calls, verify


class Budgets(unittest.TestCase):
    def test_spec_and_workflow(self):
        spec = SPEC.read_text()
        self.assertEqual(parse(spec), BUDGET)
        for name in NAMES:
            with self.subTest(name=name), self.assertRaises(ValueError):
                parse(spec.replace("| "+name+" | ≤ ", "| "+name+" | > "))
        job = WORKFLOW.read_text()
        workflow(job)
        for broken in (job.replace("--report", "--ignore"), job.replace("VFS_XFS:", "VFS_EXT4:"),
                       job.replace("--features vfs-budget", ""), job + "continue-on-error: true"):
            with self.assertRaises(ValueError):
                workflow(broken)

    @patch.object(runner, "revision", return_value={"sha": "a"*40, "dirty": False})
    def test_ci_exit_and_artifact(self, revision):
        # Drive main(), not just the arithmetic helper. No measurements are invented in CI.
        runner.disk(Path(os.environ["TMPDIR"]))
        with tempfile.TemporaryDirectory() as tmp:
            out = Path(tmp)/"report.json"
            with patch("sys.argv", ["vfs_budgets.py", "--report", str(out)]):
                with patch.object(runner, "collect", return_value=(BUDGET, [])):
                    runner.main()
                self.assertEqual({r["verdict"] for r in json.loads(out.read_text())["results"].values()}, {"pass"})
                runner.verify_candidate(json.loads(out.read_text()), "a"*40)
                self.assertEqual(revision.call_count, 2)
                for key in BUDGET:
                    for missing in (False, True):
                        out.unlink()
                        data = dict(BUDGET)
                        if missing:
                            del data[key]
                        else:
                            data[key] = data[key]*115//100 + 1
                        with patch.object(runner, "collect", return_value=(data, [])), self.assertRaises(ValueError):
                            runner.main()
                        rows = json.loads(out.read_text())["results"]
                        self.assertEqual(len(rows), 13)
                        self.assertEqual(rows[key]["verdict"], "missing" if missing else "fail")
                        self.assertEqual(sum(r["verdict"] == "pass" for r in rows.values()), 12)

    def test_candidate_rejects_stale_incomplete_or_forged_evidence(self):
        sha = "a"*40
        profile = dict(sha=sha, dirty=False)
        data = dict(runner.report(BUDGET, []), profile=profile)
        runner.verify_candidate(data, sha)
        for candidate in (None, sha[:-1], "x"*40, "b"*40):
            with self.subTest(candidate=candidate), self.assertRaises(ValueError):
                runner.verify_candidate(data, candidate)
        for name, value in (("cache", 5.5), ("watch", 2.5), ("ext4-100000", 10000000)):
            impossible = dict(runner.report(BUDGET | {name: value}, []), profile=profile)
            with self.assertRaises(ValueError):
                runner.verify_candidate(impossible, sha)
        rows = data["results"]
        for change in (dict(profile=None), dict(profile=dict(profile, dirty=True)),
                       dict(profile=dict(profile, dirty=0)), dict(errors=["watch failed"]),
                       dict(tolerance_percent=16), dict(results={}), dict(results=dict(rows, extra={}))):
            with self.subTest(change=change), self.assertRaises(ValueError):
                runner.verify_candidate(dict(data, **change), sha)
        for fields in (dict(sample=True), dict(sample=None), dict(verdict="fail"),
                       dict(sample=BUDGET["first"]*2), dict(budget=1)):
            with patch.dict(rows["first"], fields), self.assertRaises(ValueError):
                runner.verify_candidate(data, sha)

    def test_verify_candidate_reads_only_existing_report(self):
        sha = "a"*40
        data = dict(runner.report(BUDGET, []), profile=dict(sha=sha, dirty=False))
        with tempfile.TemporaryDirectory(dir=os.environ["TMPDIR"]) as tmp:
            out = Path(tmp)/"candidate.json"
            args = ["vfs_budgets.py", "--verify-candidate", sha, "--report", str(out)]
            with patch("sys.argv", args), patch.object(runner, "collect") as collect:
                with self.assertRaises(ValueError):
                    runner.main()
                out.write_text(json.dumps(data))
                with patch("builtins.print"):
                    runner.main()
                self.assertEqual(out.read_text(), json.dumps(data))
                out.write_text('{"errors":["failed"],' + json.dumps(data)[1:])
                with self.assertRaisesRegex(ValueError, "duplicate"):
                    runner.main()
                collect.assert_not_called()

    def test_revision_requires_a_clean_checkout_for_credit(self):
        for status, dirty in (("", False), (" M file", True), ("?? new", True)):
            with patch.object(runner.sp, "check_output", side_effect=["a"*40+"\n", status]):
                self.assertEqual(runner.revision(), dict(sha="a"*40, dirty=dirty))
        with patch.object(runner.sp, "check_output", side_effect=OSError):
            self.assertIsNone(runner.revision())

    def test_changed_checkout_keeps_diagnostics_without_candidate_credit(self):
        with tempfile.TemporaryDirectory(dir=os.environ["TMPDIR"]) as tmp:
            out = Path(tmp)/"report.json"
            revisions = [dict(sha=char*40, dirty=False) for char in "ab"]
            with (patch("sys.argv", ["vfs_budgets.py", "--report", str(out)]),
                  patch.object(runner, "collect", return_value=(BUDGET, [])),
                  patch.object(runner, "revision", side_effect=revisions)):
                runner.main()
            data = json.loads(out.read_text())
            self.assertIsNone(data["profile"])
            with self.assertRaises(ValueError):
                runner.verify_candidate(data, "a"*40)

    def test_workload_routing(self):
        # Distinct sentinels detect swapped modes even with similar limits.
        directory = Path(os.environ["TMPDIR"])
        runner.disk(directory)
        with tempfile.TemporaryDirectory(dir=directory) as tmp:
            parents = {fs: Path(tmp)/fs for fs in ("ext4", "xfs", "tmpfs")}
            for path in parents.values():
                path.mkdir()
            env = {"VFS_"+k.upper(): str(v) for k,v in parents.items()}
            env["CARGO_TARGET_DIR"] = tmp
            def sample(binary, mode, root, *args):
                self.assertEqual(binary.name, "vfs_budget")
                if mode == "list":
                    fs = root.name if root == parents["tmpfs"] else root.parent.name
                    key = fs + "-" + args[0]
                    return (BUDGET["first"] if key == "ext4-100000" else 1, BUDGET[key])
                if mode == "micro":
                    return {k:BUDGET[k] for k in ("stat", "read")}
                return BUDGET[mode]
            def filesystem(path):
                return path.name if path in parents.values() else "btrfs"
            with (patch.dict(os.environ, env), patch.object(runner, "filesystem", filesystem),
                  patch.object(runner, "populate") as fill, patch.object(runner, "run", sample), patch("builtins.print")):
                samples, errors = runner.collect()
                self.assertEqual(errors, [])
                self.assertEqual(samples, BUDGET)
                self.assertEqual([c.args[1:] for c in fill.call_args_list],
                                 [(0, 10000), (10000, 100000), (0, 100000)])
                self.assertFalse(any(c.args[0] == parents["tmpfs"] for c in fill.call_args_list))

    def test_exact_limit_and_next_unit(self):
        # Independently calculated inclusive limits, down to one byte/ns/call.
        values = {
            "ext4-10000": 69_000_000, "ext4-100000": 517_500_000,
            "xfs-100000": 460_000_000, "tmpfs-10000": 28_750_000,
            "ring": 402_500_000, "fallback": 805_000_000, "stat": 4600,
            "first": 28_750_000, "memory": 14_470_348, "cache": 77_175_193,
            "watch": 138, "read": 23000, "mount": 5_750_000,
        }
        self.assertEqual(BUDGET.keys(), values.keys())
        verify(values)
        for key in values:
            with self.subTest(key=key):
                for invalid in (values[key]+1, 0, -1, float("nan"), True, "1"):
                    with self.assertRaises(ValueError):
                        verify({**values, key: invalid})
                with self.assertRaises(ValueError):
                    verify({k: v for k, v in values.items() if k != key})
        with self.assertRaises(ValueError):
            verify({**values, "unknown": 1})

    def test_no_filesystem_substitution(self):
        for fs in ("xfs", "ramfs", "tmpfs", "btrfs"):
            with patch("vfs_budgets.filesystem", return_value=fs), self.assertRaises(ValueError):
                disk(Path("/unused"), "ext4")

    def test_measurement_contract(self):
        from vfs_budgets import run
        root = Path("/unused")
        for bad in ("list 8 7", "list 0 1", "list 1", "list 1 2 3", "other 1 2"):
            with patch("vfs_budgets.sp.check_output", return_value=bad), self.assertRaises(ValueError):
                run("unused", "list", root, "10000")
        with patch("vfs_budgets.sp.check_output", return_value="fallback 8"), self.assertRaises(ValueError):
            run("unused", "ring", root)

    def test_trace(self):
        lines = ['1 read()', '1 write(1, "WATCH_BEGIN', '1 poll( <unfinished ...>',
                 '2 write()', '1 <... poll resumed>', '1 write(1, "WATCH_END', '1 close()']
        self.assertEqual(trace_calls(lines), 2)
        for bad in (lines[2:], lines[:-2], lines+lines, lines[::-1], lines[:2]+["?"]+lines[2:]):
            with self.assertRaises(ValueError):
                trace_calls(bad)


if __name__ == "__main__":
    outcome = unittest.main(exit=False)
    if not outcome.result.wasSuccessful() or outcome.result.skipped or outcome.result.testsRun < 7:
        raise SystemExit(1)
    print("PASS VFS 13 spec budgets and 26 CLI rejection cases")
