"""Replay archived readings and CI decisions without running workloads."""
import io
from contextlib import redirect_stderr
import json
import os
import subprocess
import sys
import tempfile
import textwrap
import unittest
from pathlib import Path
from unittest.mock import patch

import chapter_ci
from chapter_fixture import chapter_fixture
import perf_gate
import vfs_budgets
import supply_bench_qa as qa
from supply_bench_pr import coverage, hosted
from ci_reports import FOLDER, MARKER, render
from major_gate import run, verify, verify_t7


class Admission(unittest.TestCase):
    def setUp(self):
        self.report = chapter_fixture()
        self.sha = self.report["profile"]["sha"]

    def green(self):
        for row in self.report["samples"]:
            if row["exceeded"]:
                row.update(value=row["limit"], exceeded=False)
                if row["name"] in (hosted.bench.LARGE, hosted.bench.TINY):
                    row.update(vfs_ns=int(row["limit"] * 100), cp_ns=100)
                for key in ("missed", "cpu_percent", "wakeups"):
                    if key in row:
                        row[key] = 0
        verify(self.report, self.sha)

    def test_readings(self):
        if any(row["exceeded"] for row in self.report["samples"]):
            with self.assertRaisesRegex(ValueError, "budget violations"):
                verify(self.report, self.sha)
        self.green()
        row = next(r for r in self.report["samples"] if r["name"] == chapter_ci.bench.NVME)
        row.update(value=row["limit"] - 1, exceeded=True, vfs_ns=100, cp_ns=84)
        with self.assertRaisesRegex(ValueError, "1 budget violations"):
            verify(self.report, self.sha)
        row["exceeded"] = False
        with self.assertRaisesRegex(ValueError, "threshold verdict"):
            verify(self.report, self.sha)

    def test_major_checks_interaction_and_relative_batch_limit(self):
        self.green()
        rows = {r["name"]: r for r in self.report["samples"]}
        bench = chapter_ci.bench
        cp = rows[bench.BATCH]["batch"]["cp"]
        cp["samples_ns"] = [80_000_000]
        verify(self.report, self.sha)
        cp["samples_ns"] = [79_999_999]
        with self.assertRaisesRegex(ValueError, "REQ-PERF-171"):
            verify(self.report, self.sha)
        cp["samples_ns"] = [80_000_000]
        rows[bench.START]["startup"].update(input_ms=371, response_ms=401)
        with self.assertRaisesRegex(ValueError, "REQ-PERF-176"):
            verify(self.report, self.sha)

    def test_window_tab_and_response_evidence(self):
        self.green()
        rows = {r["name"]: r for r in self.report["samples"]}
        bench = chapter_ci.bench
        for name, field, invalid in (
                ("Новое окно", "ready_ns", {"0": 120000000}),
                ("Новое окно", "ready_ns", {"0": 120000001, "10000": 119000000}),
                (bench.TAB, "tab_ms", {"0": 30, "1000": 120}),
                (bench.TAB, "tab_ms", {"0": 31, "1000": 40, "10000": 120}),
                (bench.START, "startup", dict(rows[bench.START]["startup"], response_ms=390))):
            with self.subTest(name=name), patch.dict(rows[name], {field: invalid}):
                with self.assertRaises(ValueError):
                    verify(self.report, self.sha)
        self.report["samples"].reverse()
        verify(self.report, self.sha)

    def test_major_rejects_missing_sort_series(self):
        self.green()
        row = next(r for r in self.report["samples"] if r["route"] == "sort")
        self.assertEqual((row["value"], row["exceeded"]), (120, False))
        del row["series"]
        with self.assertRaisesRegex(ValueError, "sorting series"):
            verify(self.report, self.sha)

    def test_major_recalculates_copy_and_listing(self):
        self.green()
        rows = {r["name"]: r for r in self.report["samples"]}
        bench = chapter_ci.bench
        for name, field in ((bench.LARGE, "vfs_ns"), (bench.TINY, "cp_ns"),
                            (bench.NVME, "cp_ns"), (bench.BATCH, "batch"), (bench.F5, "samples"),
                            (bench.listing_cost.COST, "samples_ns"), (bench.listing_cost.CALLS, "per_syscall")):
            row = rows[name]
            with self.subTest(name=name), patch.dict(row):
                row["value"] = row["value"] * (2 if name == bench.NVME else 0.5)
                with self.assertRaises(ValueError):
                    verify(self.report, self.sha)
            with self.subTest(field=field), patch.dict(row):
                del row[field]
                with self.assertRaises(ValueError):
                    verify(self.report, self.sha)
        rows[bench.BATCH]["batch"]["vfs_batches"][0].update(items=4999, fallback=1)
        with self.assertRaisesRegex(ValueError, "fallback"):
            verify(self.report, self.sha)

    def test_binding(self):
        self.green()
        for bad in (dict(pending=["sort"]), dict(failures=["view"]), dict(listing_fs="tmpfs"),
                    dict(samples=self.report["samples"][:-1]),
                    dict(profile=dict(self.report["profile"], dirty=True)),
                    dict(profile=dict(self.report["profile"], sha="stale"))):
            with self.assertRaises(ValueError):
                verify(self.report | bad, self.sha)

    def git(self, *args):
        return self.sha if args == ("rev-parse", "HEAD") else ""

    def cpu_fixture(self):
        return dict(environment=dict(sha=self.sha, dirty=False),
                    results={key: perf_gate.summarize([10]*20) for key in perf_gate.NAMES})

    def test_cpu_binding(self):
        data = self.cpu_fixture()
        verify_t7(data, self.sha)
        for key, value in (("sha", "foreign"), ("dirty", True)):
            with self.assertRaisesRegex(ValueError, "revision"):
                verify_t7(data | {"environment": data["environment"] | {key: value}}, self.sha)
        with self.assertRaisesRegex(ValueError, "incomplete"):
            verify_t7(data | {"results": {}}, self.sha)
        next(iter(data["results"].values()))["median_ns"] += 1
        with self.assertRaisesRegex(ValueError, "invalid"):
            verify_t7(data, self.sha)

    def test_sequence(self):
        self.green()
        with tempfile.TemporaryDirectory() as tmp, patch("chapter_ci.git", side_effect=self.git):
            path = Path(tmp) / "report.json"
            calls = []
            vfs_sha = self.sha
            def replay(command, *, cwd, check):
                self.assertTrue(check)
                calls.append(command)
                if len(calls) == failing:
                    raise subprocess.CalledProcessError(1, command)
                if "scripts/run-chapter-ci.sh" in command:
                    path.write_text(json.dumps(self.report))
                if "scripts/major-vfs.sh" in command:
                    data = vfs_budgets.report(vfs_budgets.BUDGET, [])
                    data["profile"] = dict(sha=vfs_sha, dirty=False)
                    path.with_name("report-vfs.json").write_text(json.dumps(data))
                if "scripts/major-budgets.sh" in command:
                    path.with_name("report-t7.json").write_text(json.dumps(self.cpu_fixture()))
                    path.with_name("report-archive.json").write_text('{"passed":true}')
            with patch("subprocess.run", side_effect=replay), patch("builtins.print"):
                for failing in range(1, 8):
                    with self.subTest(failing=failing), self.assertRaises((ValueError, subprocess.CalledProcessError)):
                        calls.clear()
                        path.unlink(missing_ok=True)
                        run(path, self.sha)
                    self.assertEqual(len(calls), failing if failing <= 4 else 7)
                failing = None
                calls.clear()
                path.unlink()
                run(path, self.sha)
                self.assertEqual(len(calls), 7)
                self.assertIn("scripts/supply_bench_qa.py", calls[3])
                self.assertNotIn("--all-features", calls[1])
                self.assertIn("--all-features", calls[2])
                for cmd in calls[1:3]:
                    for flag in ("--workspace", "--locked", "--offline"):
                        self.assertIn(flag, cmd)
                self.assertIn("scripts/major-budgets.sh", calls[-2])
                self.assertIn("scripts/major-vfs.sh", calls[-1])
                vfs_sha = "b" * 40 if self.sha != "b" * 40 else "a" * 40
                path.unlink()
                with self.assertRaisesRegex(ValueError, "vfs"):
                    run(path, self.sha)
                with self.assertRaisesRegex(ValueError, "fresh output"):
                    run(path, self.sha)

    def test_dirty_after_test_is_rejected(self):
        with tempfile.TemporaryDirectory() as tmp, patch("subprocess.run") as call, \
                patch("chapter_ci.git", side_effect=[self.sha, "", self.sha, " M Cargo.lock"]):
            with self.assertRaisesRegex(ValueError, "clean"):
                run(Path(tmp)/"candidate.json", self.sha)
            self.assertEqual(call.call_count, 1)

    def test_forged_evidence(self):
        self.green()
        row = next(r for r in self.report["samples"] if r["name"] == chapter_ci.bench.SCROLL)
        for value in (False, -1, 0.1):
            row["missed"] = value
            with self.assertRaisesRegex(ValueError, "missed frame"):
                verify(self.report, self.sha)
        with tempfile.TemporaryDirectory() as tmp, patch("chapter_ci.git", side_effect=self.git):
            out = Path(tmp)/"report.json"
            target = Path(tmp)/"foreign"
            target.write_text("{}")
            def replay(command, *, cwd, check):
                if "scripts/run-chapter-ci.sh" in command:
                    if link:
                        out.symlink_to(target)
                    else:
                        out.write_text('{"status":"fail","status":"pass"}')
            for link, marker in ((True, "regular"), (False, "duplicate")):
                out.unlink(missing_ok=True)
                with patch("subprocess.run", side_effect=replay), redirect_stderr(io.StringIO()) as err:
                    with self.assertRaisesRegex(ValueError, "chapter"):
                        run(out, self.sha)
                    self.assertIn(marker, err.getvalue())

    def test_supplementary_commands(self):
        # Only the external build, CLI and CPU collector are simulated. The
        # actual archive checker verifies all 13 time limits and the device.
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root/"scripts").mkdir()
            (root/"scripts/check-archive-budgets.py").symlink_to(
                Path(__file__).resolve().with_name("check-archive-budgets.py"))
            (root/"scripts/perf_gate.py").write_text(
                'import sys,os\n'
                'assert sys.argv[1:] == ["--check","--baseline",os.environ["HICS_PERF_BASELINE"]]\n'
                'print("{}")\nsys.exit(int(os.environ["CPU_STATUS"]))\n')
            cargo = root/"cargo"
            cargo.write_text("#!/bin/sh\nexit 0\n")
            cargo.chmod(0o700)
            binary = root/"release/examples/hics-fm-bench"
            binary.parent.mkdir(parents=True)
            binary.write_text('#!/bin/sh\nset -eu\ntest "$1" = archive\n'
                              'test "$TMPDIR" = "$HICS_CHAPTER_EXT4"\ncat payload.json\n'
                              'exit "$ARCHIVE_STATUS"\n')
            binary.chmod(0o700)
            source = chapter_ci.ROOT/"docs/qa/archive-076-grouped-ext4-sata.json"
            payload = json.loads(source.read_text())
            # Simulated reference hardware; no suite claims these as live results.
            payload.update(reference=True, nvme_node="nvme0n1", passed=True)
            for i, (cpu, archive, missing) in enumerate(((0,0,False), (1,0,False), (0,1,False), (0,0,True))):
                if missing:
                    del payload["samples_ns"]["fuse"]
                (root/"payload.json").write_text(json.dumps(payload))
                output = root/f"result{i}.json"
                env = dict(PATH=f"{root}:{os.defpath}", TMPDIR=tmp, HICS_CHAPTER_EXT4=str(root/"fixture"),
                           HICS_PERF_BASELINE=str(root/"baseline"), CARGO_TARGET_DIR=tmp,
                           CPU_STATUS=str(cpu), ARCHIVE_STATUS=str(archive))
                command = ["bash", Path(__file__).resolve().with_name("major-budgets.sh"), output]
                proc = subprocess.run(command, env=env, cwd=root, capture_output=True, timeout=10)
                self.assertEqual(proc.returncode, int(bool(cpu or archive or missing)), proc)
                self.assertTrue((root/f"result{i}-t7.json").stat().st_size)
                self.assertTrue((root/f"result{i}-archive.json").stat().st_size)
                self.assertNotEqual(subprocess.run(command, env=env, cwd=root, timeout=10).returncode, 0)

    def test_fuzz_source_coverage(self):
        with tempfile.TemporaryDirectory() as work:
            folder = Path(work) / "fuzz_targets"
            folder.mkdir()
            manifest = folder.parent / "Cargo.toml"
            def check(right):
                manifest.write_text(f'[[bin]]\nname="a"\npath="fuzz_targets/a.rs"\n'
                                    f'[[bin]]\nname="b"\npath="fuzz_targets/{right}.rs"\n')
                return qa.fuzz_targets(manifest, {"a", "b"})
            (folder / "a.rs").touch()
            (folder / "b.rs").touch()
            self.assertEqual(check("b"), ["a", "b"])
            with self.assertRaises(ValueError):
                check("a")
            (folder / "b.rs").unlink()
            (folder / "b.rs").hardlink_to(folder / "a.rs")
            with self.assertRaises(ValueError):
                check("b")
            (folder / "b.rs").unlink()
            (folder / "b.rs").symlink_to("a.rs")
            with self.assertRaises(ValueError):
                check("b")
            (folder / "b.rs").unlink()
            (folder / "b.rs").touch()
            (folder / "extra.rs").touch()
            with self.assertRaises(ValueError):
                check("b")

    def test_qa_commands(self):
        base = "d" * 40
        with tempfile.TemporaryDirectory() as work, patch.dict(os.environ, HICS_PR_BASE=base,
                CARGO_TARGET_DIR=work), patch("os.geteuid", return_value=1000), \
                patch("subprocess.run") as call, patch.object(qa.isolated_contracts, "models") as models, \
                patch.object(qa.isolated_contracts, "archives") as archives:
            qa.run()
            models.assert_called_once_with()
            archives.assert_called_once_with()
            commands = [c.args[0] for c in call.call_args_list]
            self.assertTrue(all(c.kwargs["check"] for c in call.call_args_list))
            self.assertEqual(commands[0][-3:], ["scripts/check-domain.py", "--base", base])
            self.assertEqual(commands[1][-2:], ["scripts/rust_contracts.py", Path(work)/"debug/hics-fm-app"])
            builds = [cmd for cmd in commands if cmd[0] == "cargo"]
            self.assertEqual(len(builds), 2)
            for cmd in builds:
                for flag in ("+nightly-2026-12-23", "--offline", "--locked", "--bins", "--release"):
                    self.assertIn(flag, cmd)
            targets = [cmd[0].name for cmd in commands if cmd[-1] == "-max_total_time=60"]
            self.assertCountEqual(targets, set.union(*qa.TARGETS.values()))
            self.assertEqual(len(targets), 12)
            call.reset_mock()
            call.side_effect = subprocess.CalledProcessError(1, ["fixture"])
            with self.assertRaises(subprocess.CalledProcessError):
                qa.run()
            call.assert_called_once()
            for uid, revision in ((0, base), (1000, "HEAD")):
                with patch("os.geteuid", return_value=uid), patch.dict(os.environ, HICS_PR_BASE=revision):
                    with self.assertRaises(ValueError):
                        qa.run()

    def test_pr_reports(self):
        catalog = hosted.bench.catalog(hosted.bench.SPEC.read_text())
        parts = []
        for part in hosted.PARTS:
            scope = hosted.plan(catalog, part)
            rows = [dict(r) for r in self.report["samples"] if r["name"] in scope]
            parts.append(dict(part=part, sha=self.sha, reference=False, profile="hosted-pr",
                              samples=rows, failures=[], pending=[], expected=list(scope),
                              dedicated=[k for k,v in catalog.items() if v["route"] in hosted.DEDICATED]))
        with patch("builtins.print") as log:
            coverage(self.sha, self.report, reversed(parts))
            self.assertEqual([c.args[:3] for c in log.call_args_list],
                             [("dedicated", "measured", 59), ("hosted", "measured", 51)])
        with tempfile.TemporaryDirectory() as work:
            folder = Path(work)
            command = [sys.executable, "-B", str(Path(__file__).with_name("supply_bench_pr.py"))]
            paths = []
            for part in [self.report, *parts]:
                job = part.get("part", "dedicated")
                path = folder / f"{job}.json"
                path.write_text(json.dumps(part))
                paths.append(path)
                result = subprocess.run([*command, "--job", job, self.sha, path],
                                        capture_output=True, timeout=10)
                self.assertEqual(result.returncode, 0, result.stderr)
            for args in ([self.sha, *paths], [self.sha, *paths[:-1]],
                         ["--job", "services", self.sha, paths[1]],
                         ["--job", "dedicated", "0" * 40, paths[0]]):
                result = subprocess.run([*command, *args], capture_output=True, timeout=10)
                self.assertEqual(result.returncode == 0, args == [self.sha, *paths], result.stderr)
        self.assertIn('supply_bench_pr.py --job dedicated "$GITHUB_SHA"',
                      (FOLDER / "chapter-pr.yml").read_text())
        self.assertIn('supply_bench_pr.py --job "$PART" "$GITHUB_SHA" "$report"',
                      (FOLDER / "chapter-portable.yml").read_text())
        for bad in (parts[:-1], [*parts, parts[0]]):
            with self.assertRaises(ValueError):
                coverage(self.sha, self.report, bad)
        for key, value in (("sha", "stale"), ("reference", True), ("profile", "reference"),
                           ("pending", ["view"]), ("failures", ["setup"]), ("samples", []),
                           ("dedicated", []), ("expected", [])):
            with self.subTest(key=key), self.assertRaises(ValueError):
                coverage(self.sha, self.report, [parts[0] | {key:value}, *parts[1:]])
        for report in (self.report, next(r for r in parts if r["part"] == "files")):
            row = next(r for r in report["samples"] if r["route"] == "sort")
            with patch.dict(row), self.subTest(job=report.get("part", "dedicated")):
                del row["series"]
                with self.assertRaisesRegex(ValueError, "sorting series"):
                    coverage(self.sha, self.report, parts)
        progress = next(r for r in parts if r["part"] == "progress")
        progress["samples"][0]["samples"].pop()
        with self.assertRaisesRegex(ValueError, "three F5"):
            coverage(self.sha, self.report, parts)

    def test_dependency_inputs(self):
        text = (FOLDER/"major-updates.yml").read_text()
        diff = text.split("      - id: diff")[1].split(MARKER)[0]
        for element in ("**/Cargo.lock", "**/Cargo.toml", "**/CMakeLists.txt", "**/build.rs",
                        "vendor", ".cargo", "rust-toolchain.toml", "packaging/arch/PKGBUILD",
                        "**/.cargo/**", "**/*.cmake", "rust-toolchain "):
            self.assertIn("hics-files/"+element, diff)
        self.assertIn('test "$(git rev-parse HEAD)" = "$GITHUB_SHA"', diff)
        self.assertIn("if: always() && steps.privacy.outcome == 'success'", text)
        self.assertIn('bash ci/check-artifacts.sh "$file"', text)

    def test_report_privacy_step(self):
        text = (FOLDER/"major-updates.yml").read_text()
        command = textwrap.dedent(text.split("        id: privacy\n")[1]
                                  .split("        run: |\n")[1].split("      - name:")[0])
        with tempfile.TemporaryDirectory() as tmp:
            stem = Path(tmp)/"major-17-2"
            env = dict(PATH=os.defpath, RUNNER_TEMP=tmp, GITHUB_RUN_ID="17", GITHUB_RUN_ATTEMPT="2")
            def scan():
                return subprocess.run(["bash", "-ec", command], env=env, cwd=chapter_ci.ROOT,
                                      capture_output=True, timeout=5).returncode
            stem.with_suffix(".json").write_text("{}")
            self.assertEqual(scan(), 0)
            for suffix in (".json", "-archive.json", "-t7.json", "-vfs.json"):
                file = Path(str(stem)+suffix)
                file.unlink(missing_ok=True)
                file.symlink_to(stem.parent)
                self.assertNotEqual(scan(), 0)
                file.unlink()
                file.write_text('{"private_token":"synthetic-failure"}')
                self.assertNotEqual(scan(), 0)
                file.write_text("{}")
                self.assertEqual(scan(), 0)

    def test_workflow(self):
        path = FOLDER / "major-updates.yml"
        text = path.read_text()
        self.assertEqual(render(path, text), (text, 3))
        self.assertIn("HICS_PR_BASE: ${{ github.event.pull_request.base.sha }}", text)
        self.assertIn('CARGO_NET_OFFLINE: "true"', text)
        self.assertIn("group: hics-pr-isolated", text)
        self.assertIn("labels: hics-chapter-pr-ephemeral", text)
        self.assertNotRegex(text, "self-hosted|pull_request_target|contents: write|continue-on-error")
        job = text.split("  dependency-admission:\n")[1].split(MARKER)[0]
        script = textwrap.dedent(job.split("run: |\n")[1])
        for require, result, ok in (("false", "skipped", True), ("true", "success", True),
                                    ("true", "skipped", False), ("true", "failure", False),
                                    ("true", "cancelled", False), ("", "success", False)):
            code = subprocess.run(["bash", "-ec", script], capture_output=True, timeout=5,
                                  env=dict(PATH=os.defpath, REQUIRED=require, BENCH=result,
                                           CHANGES="success")).returncode
            self.assertEqual(code, 0 if ok else 1)


if __name__ == "__main__":
    unittest.main()
