"""Independent boundary, completeness and gate sensitivity checks for §12.1."""
import hashlib
import json
import os
import re
from decimal import Decimal
import subprocess
import sys
import tempfile
import textwrap
import xml.etree.ElementTree as ET
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] /
                       "crates/hics-fm-backend-local/examples/archive"))
import archive_budgets as bench

# Non-integral ms cp baseline catches rounding in both ratios.
BOUNDARY = dict(
    open_10k_cold=120_000_000, open_10k_warm=40_000_000, open_100k_cold=900_000_000,
    list_root=16_000_000, list_subdir=4_000_000, store=25_000_000,
    deflate=60_000_000, lzma=180_000_000, extract_small=1_200_000_000,
    cp=1_000_000_001, extract_large=3_000_000_003, create=4_000_000_004,
    delete=3_000_000_000, fuse=524_288_000,
)


class ArchiveBudgets(unittest.TestCase):
    def test_mount_partial_line_cannot_hold_startup_open(self):
        reader, writer = os.pipe()
        with os.fdopen(reader, "rb") as stream, os.fdopen(writer, "wb", buffering=0) as peer:
            peer.write(b'"partial')
            with self.assertRaisesRegex(ValueError, "timeout"):
                bench.mount_reply(stream, timeout=0.05)

    def test_mount_protocol(self):
        for raw in (b'"valid"\n', b'"partial', b'', b'x' * 513):
            with self.subTest(raw=raw[:12]), tempfile.TemporaryFile() as stream:
                stream.write(raw)
                stream.seek(0)
                if raw.endswith(b'\n'):
                    self.assertEqual(bench.mount_reply(stream), raw)
                elif not raw:
                    self.assertEqual(bench.mount_reply(stream), b'')
                else:
                    with self.assertRaises(ValueError):
                        bench.mount_reply(stream, limit=512)

    def test_mount_target_is_private_lease(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            lease = root / "hics-fm" / ("0" * 26)
            lease.parent.mkdir()
            self.assertEqual(bench.mount_target(root, json.dumps(str(lease))), lease)
            for wrong in (root, root / ".." / "outside", lease.parent / "other",
                          root / "other" / lease.name, root / "hics-fm" / ".." / lease.name):
                with self.assertRaises(ValueError):
                    bench.mount_target(root, json.dumps(str(wrong)))
            lease.parent.rmdir()
            lease.parent.symlink_to(root)
            with self.assertRaises(ValueError):
                bench.mount_target(root, json.dumps(str(lease)))

    def test_specification_matches_both_gates(self):
        spec = Path(__file__).resolve().parents[1] / "docs/spec/16-archives.md"
        section = spec.read_text().split("### 12.1 Бюджеты", 1)[1].split("### 12.2", 1)[0]
        rows = [line.split("|")[1:4] for line in section.splitlines() if line.startswith("|")][2:]
        expected = [
            ("500 МиБ", "open_10k_cold open_10k_warm"), ("5 ГиБ", "open_100k_cold"),
            ("в корне", "list_root"), ("500 записей", "list_subdir"),
            ("`store`", "store"), ("`deflate`", "deflate"), ("`lzma`", "lzma"),
            ("4 КиБ", "extract_small"), ("распаковка", "extract_large"),
            ("deflate 6", "create"), ("Удаление", "delete"), ("100 МиБ", "fuse"),
        ]
        parsed = {"cp": BOUNDARY["cp"]}
        for (operation, fixture, budget), (label, keys) in zip(rows, expected, strict=True):
            self.assertIn(label, operation + fixture)
            values = re.findall(r"([≤≥]) ([0-9.]+) (мс|с|× `cp`|МБ/с)", budget)
            for key, (sign, number, unit) in zip(keys.split(), values, strict=True):
                if key == "fuse":
                    self.assertEqual((sign, unit), ("≥", "МБ/с"))
                    parsed[key] = 100 * 1024**2 * 1000 // int(number)
                else:
                    self.assertEqual(sign, "≤")
                    factor = {"мс": 10**6, "с": 10**9, "× `cp`": parsed["cp"]}[unit]
                    parsed[key] = Decimal(number) * factor
        self.assertEqual(parsed, BOUNDARY)

    def test_inclusive_and_one_ns_over(self):
        results = bench.evaluate(BOUNDARY)
        self.assertEqual(set(results), set(BOUNDARY) - {"cp"})
        self.assertTrue(all(row["pass"] for row in results.values()))
        for name in results:
            with self.subTest(name=name):
                failed = bench.evaluate(BOUNDARY | {name: BOUNDARY[name] + 1})
                self.assertEqual([k for k, row in failed.items() if not row["pass"]], [name])

    def test_gate_requires_full_reference_run(self):
        def passed(samples, fs="ext4", device="/dev/nvme0n1p2", errors=None):
            return bench.report(fs, device, samples, errors or {})["passed"]

        self.assertTrue(passed(BOUNDARY))
        self.assertFalse(passed(BOUNDARY, device="/dev/nvme-invalid"))
        self.assertFalse(passed(BOUNDARY, fs="btrfs"))
        self.assertFalse(passed(BOUNDARY, device="/dev/sda1"))
        self.assertFalse(passed({}, errors={"fuse": "timeout"}))
        partial = BOUNDARY.copy()
        del partial["fuse"]
        report = bench.report("ext4", "/dev/nvme0n1", partial, {"fuse": "timeout"})
        self.assertFalse(report["passed"])
        self.assertEqual(len(report["results"]), 12)
        for name, value in BOUNDARY.items():
            if name != "cp":
                self.assertFalse(passed(BOUNDARY | {name: value + 1}), name)

    def test_missing_and_invalid(self):
        for name in BOUNDARY:
            with self.subTest(name=name):
                incomplete = BOUNDARY.copy()
                del incomplete[name]
                with self.assertRaises(ValueError):
                    bench.evaluate(incomplete)
                for bad in (0, -1, True, 1.0, "1", None):
                    with self.assertRaises(ValueError):
                        bench.evaluate(BOUNDARY | {name: bad})
        with self.assertRaises(ValueError):
            bench.evaluate(BOUNDARY | {"extra": 1})

    def test_preflight_has_a_failure_report(self):
        with tempfile.TemporaryDirectory() as tmp:
            result = subprocess.run(
                [sys.executable, "-IB", bench.__file__, "unused", "unused"],
                env=dict(os.environ, TMPDIR=str(Path(tmp) / "missing")),
                capture_output=True, timeout=5)
        self.assertEqual(result.returncode, 1)
        report = json.loads(result.stdout)
        self.assertIn("preflight", report["errors"])
        self.assertFalse(report["passed"])

    def run_gate(self, data, expected=1):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "archive.json"
            path.write_text(data if isinstance(data, str) else json.dumps(data))
            result = subprocess.run(
                [sys.executable, "-B", Path(__file__).with_name("check-archive-budgets.py"), path],
                capture_output=True, text=True, timeout=5)
        self.assertEqual(result.returncode, expected, result)
        self.assertNotIn("Traceback", result.stderr)
        return result.stdout

    def test_ci_recomputes_all_limits_even_if_producer_claims_success(self):
        report = bench.report("ext4", "/dev/nvme0n1", BOUNDARY, {})
        self.assertEqual(self.run_gate(report, 0).count("| PASS |"), 13)
        for name, value in BOUNDARY.items():
            if name == "cp":
                continue
            with self.subTest(name=name):
                wrong = report | {"samples_ns": BOUNDARY | {name: value + 1}}
                self.assertIn(f"| {name} | {value + 1} | {value} | FAIL |", self.run_gate(wrong))
        for bad in (None, "sda1", "nvme-foo", "nvme0n1p2/other"):
            self.run_gate(report | {"nvme_node": bad})
        # Check both ratios with a different baseline.
        scaled = BOUNDARY | dict(cp=17, extract_large=51, create=68)
        self.run_gate(bench.report("ext4", "/dev/nvme0n1", scaled, {}), 0)

    def test_workflow_summary_and_failed_junit(self):
        root = Path(__file__).resolve().parents[1]
        workflow = (root.parent / ".github/workflows/files-archive-budgets.yml").read_text()
        self.assertNotIn("continue-on-error", workflow)
        self.assertIn('"$CARGO_TARGET_DIR/release/examples/hics-fm-bench" archive > "$RUNNER_TEMP/archive.json"', workflow)
        gate, = (line.split("run: ")[1] for line in workflow.splitlines()
                 if "run: python3 -B scripts/check-archive-budgets.py" in line)
        junit = textwrap.dedent(workflow.split("id: junit")[1].split("run: |\n")[1]
                                .split("      - name: Publish job verdict")[0])
        samples = BOUNDARY | {"extract_small": 1_200_000_001}
        report = bench.report("ext4", "/dev/nvme0n1", samples, {})
        with tempfile.TemporaryDirectory() as tmp:
            directory = Path(tmp)
            path = directory / "archive.json"
            path.write_text(json.dumps(report))
            env = dict(os.environ, RUNNER_TEMP=tmp, GITHUB_STEP_SUMMARY=str(directory / "summary"),
                       GITHUB_OUTPUT=str(directory / "output"))
            subprocess.run(["bash", "ci/check-artifacts.sh", path], cwd=root, check=True, timeout=5)
            result = subprocess.run(["bash", "-euc", gate], env=env, cwd=root, timeout=5)
            self.assertEqual(result.returncode, 1)
            summary = (directory / "summary").read_text()
            self.assertEqual(summary.count("| PASS |"), 12)
            self.assertIn("| extract_small | 1200000001 | 1200000000 | FAIL |", summary)
            # Simulate Actions' job.status for the checkout-independent finalizer.
            env["VERDICT"] = "failure" if result.returncode else "success"
            subprocess.run(["bash", "-euc", junit], env=env, cwd=tmp, check=True, timeout=5)
            xml, = directory.glob("*/result.xml")
            self.assertEqual(ET.parse(xml).getroot().get("failures"), "1")
            self.assertEqual(json.loads(path.read_bytes()), report)

    def test_downloaded_publication_is_bound_to_attempt_and_original(self):
        root = Path(__file__).resolve().parents[1]
        workflow = (root.parent / ".github/workflows/files-archive-budgets.yml").read_text()
        self.assertIn("name: archive-budgets-${{ github.run_attempt }}", workflow)
        self.assertIn("name: archive-budgets-${{ needs.archive.outputs.attempt }}", workflow)
        self.assertIn("name: files-archive-budgets-archive-${{ needs.archive.outputs.attempt }}"
                      "-0-${{ needs.archive.outputs.junit_dir }}", workflow)
        verify = textwrap.dedent(workflow.split("  publication:\n")[1]
                                 .split("run: |\n")[1].split("      - name: Record job verdict")[0])
        junit = textwrap.dedent(workflow.split("id: junit")[1].split("run: |\n")[1]
                                .split("      - name: Publish job verdict")[0])
        with tempfile.TemporaryDirectory() as tmp:
            directory = Path(tmp)
            data = directory / "measurements/archive.json"
            data.parent.mkdir()
            xml = directory / "verdict/result.xml"
            xml.parent.mkdir()
            raw = json.dumps(bench.report("ext4", "/dev/nvme0n1", BOUNDARY, {})).encode()
            data.write_bytes(raw)
            env = dict(os.environ, RUNNER_TEMP=tmp, GITHUB_STEP_SUMMARY=str(directory / "summary"),
                       GITHUB_OUTPUT=str(directory / "output"), CHECKSUM=hashlib.sha256(raw).hexdigest(),
                       VERDICT="success")
            subprocess.run(["bash", "-euc", junit], env=env, cwd=tmp, check=True, timeout=5)
            original, = directory.glob("junit-*/result.xml")
            good = original.read_bytes()

            def run(expected):
                proc = subprocess.run(["bash", "-euc", verify], env=env, cwd=root,
                                      capture_output=True, timeout=5)
                self.assertEqual(proc.returncode, expected, proc)
                self.assertNotIn(b"Traceback", proc.stderr)

            run(1)  # missing JUnit
            xml.write_bytes(good)
            run(0)
            data.write_bytes(raw + b" ")  # still valid measurements but not the uploaded bytes
            run(1)
            data.write_bytes(raw)
            xml.unlink()
            xml.symlink_to(original)
            run(1)
            xml.unlink()
            for bad in (b"<", good + b" " * 4096,
                        good.replace(b"</testcase>", b"failed</testcase>"), good.replace(b'failures="0"', b'failures="1"'),
                        good.replace(b'name="archive"', b'name="other"'),
                        good.replace(b"</testcase>", b"<skipped/></testcase>")):
                xml.write_bytes(bad)
                run(1)
            xml.write_bytes(good)
            failed = bench.report("ext4", "/dev/nvme0n1", BOUNDARY | {"store": 25_000_001}, {})
            data.write_text(json.dumps(failed))
            env["CHECKSUM"] = hashlib.sha256(data.read_bytes()).hexdigest()
            run(1)

    def test_ci_rejects_bad_reports(self):
        report = bench.report("ext4", "/dev/nvme0n1", BOUNDARY, {})
        for data in ("", json.dumps(report) + " " * 65536, '{"passed":true,' + json.dumps(report)[1:], {},
                     report | {"passed": 1}, report | {"reference": False},
                     report | {"errors": {"fuse": "timeout"}}, report | {"results": {}},
                     report | {"fuse_bytes_per_second": 199_999_999},
                     report | {"samples_ns": BOUNDARY | {"store": True}},
                     report | {"samples_ns": BOUNDARY | {"extra": 1}}):
            self.run_gate(data)
        partial = BOUNDARY.copy()
        del partial["cp"]
        output = self.run_gate(bench.report("ext4", "/dev/nvme0n1", partial, {"cp": "error"}))
        self.assertEqual(output.count("| MISSING |"), 2)


if __name__ == "__main__":
    result = unittest.main(exit=False).result
    if not result.wasSuccessful() or result.skipped or result.testsRun != 12:
        sys.exit(1)
    print("PASS ARCV-076 13 spec budgets, CLI overruns and CI verdict")
