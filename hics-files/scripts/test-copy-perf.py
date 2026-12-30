#!/usr/bin/env python3
"""Exercise F5 evidence and exact median regression boundary."""
import copy
import os
import socket
import subprocess
import sys
import unittest
import json
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch
import copy_perf
from copy_perf import CASE, compare, parse, table
from copy_profile import profile, markdown

LOG = """MEASURE copy windows=79 items=5000
MEASURE copy 5000 files wall_ms=100 snapshots=7
MEASURE snapshot_ns 1 2 3 4 5 6 99000000
PASS 5000 × 4096 bytes verified
"""


class Gate(unittest.TestCase):
    def test_incomplete_recovery(self):
        from check_copy_durability import RECOVERY, verify_recovery
        for mode, events in RECOVERY.items():
            log = "\n".join(events)
            verify_recovery(mode, log)
            for event in events:
                for replacement in ("", event + "\n" + event, event + " altered"):
                    with self.assertRaises(ValueError):
                        verify_recovery(mode, log.replace(event, replacement))
            with self.assertRaises(ValueError):
                verify_recovery(mode, "\n".join(reversed(events)))

    def setUp(self):
        env = dict(cpu="cpu", disk="disk", fs="fs", qt="qt", kernel="kernel",
                   rust="rust", sha="a"*40, dirty=False)
        self.old = dict(case=CASE, environment=env, samples=[parse(LOG) for _ in range(3)])
        self.new = copy.deepcopy(self.old)

    def test_exact_threshold_and_failed_budget(self):
        self.new["samples"][0]["wall_ms"] = 1500
        self.new["samples"][1]["wall_ms"] = 110
        self.assertFalse(compare(self.old, self.new))
        self.new["samples"][1]["wall_ms"] = 111
        self.assertTrue(compare(self.old, self.new))
        self.new["samples"][2]["wall_ms"] = 400
        self.assertIn("400 | FAIL", table([self.new]))

    def test_incomplete_or_incomparable(self):
        for log in (LOG*2, LOG.split("PASS")[0], LOG.replace("79", "0"),
                    LOG.replace("snapshots=7", "snapshots=0")):
            with self.assertRaises(ValueError):
                parse(log)
        for key, value in (("disk","other"), ("dirty",True), ("sha","")):
            report = copy.deepcopy(self.old)
            report["environment"][key] = value
            with self.assertRaises(ValueError):
                compare(self.old, report)
        self.new["samples"].pop()
        with self.assertRaises(ValueError):
            compare(self.old, self.new)

    def test_profile(self):
        full = LOG + "".join(f"SYNC {name} calls=1 ns=123 errors=0\n"
                             for name in ("directory", "journal", "other"))
        self.assertEqual(profile(full)["fsync"]["journal"]["ns"], 123)
        for log in (LOG, full.replace("errors=0", "errors=1"), full.replace("other","journal")):
            with self.assertRaises(ValueError):
                profile(log)

    def test_cli_writes_both_artifacts_before_regression_exit(self):
        def simulate(args, **kwargs):
            self.assertEqual(args[-1], "bench")
            kwargs["stdout"].write(LOG.replace("wall_ms=100", "wall_ms=111"))

        with TemporaryDirectory() as tmp:
            baseline = Path(tmp) / "base.json"
            baseline.write_text(json.dumps(self.old))
            out = Path(tmp) / "current"
            argv = ["copy_perf.py", "test-binary", str(out), "--baseline", str(baseline)]
            with (patch("sys.argv", argv),
                  patch.object(copy_perf, "environment", return_value=self.new["environment"]),
                  patch.object(copy_perf.subprocess, "run", side_effect=simulate) as run,
                  self.assertRaisesRegex(SystemExit, "regression >10%")):
                copy_perf.main()
            self.assertEqual(run.call_count, 3)
            self.assertIn("111 | PASS", (out / "f01.md").read_text())
            self.assertEqual(json.loads((out / "f01.json").read_text())["samples"][2]["wall_ms"], 111)

    def test_baseline_preflight_skips_expensive_samples(self):
        with TemporaryDirectory() as tmp:
            baseline = Path(tmp) / "base.json"
            out = Path(tmp) / "current"
            argv = ["copy_perf.py", "test-binary", str(out), "--baseline", str(baseline)]
            for raw in ('{"environment":{"dirty":true,"dirty":false}}',
                        json.dumps(dict(self.old, samples=[])), json.dumps(self.old)):
                baseline.write_text(raw)
                runner = dict(self.new["environment"], cpu="different-cpu")
                with (patch("sys.argv", argv), patch.object(copy_perf, "environment", return_value=runner),
                      patch.object(copy_perf, "measure_samples") as measure, self.assertRaises(ValueError)):
                    copy_perf.main()
                measure.assert_not_called()
                self.assertFalse(out.exists())

    def test_delivery_gap_boundaries(self):
        def gap(*times):
            return copy_perf.delivery_gap(dict(snapshot_ns=list(times), snapshots=len(times), wall_ms=1))

        self.assertEqual(gap(0, 0), 0)
        self.assertEqual(gap(0, 1, 1_999_998, 1_999_999), 1_999_997)
        for times in ((0, 1, 9, 8), (0, True), (False, 1), (-1, 0), (0, 2_000_000)):
            with self.subTest(times=times), self.assertRaises(ValueError):
                gap(*times)

    def test_trace_and_batch(self):
        from view_budgets import batch_result
        self.assertEqual(copy_perf.delivery_gap(parse(LOG)), 98999994)
        for trace in ("", "1", "1 2 4 3 5 6 7", "1 2 3 4 5 6 101000000"):
            with self.assertRaises(ValueError):
                parse(LOG.replace("1 2 3 4 5 6 99000000", trace))
        def measure(ns, cp, **change):
            batch = dict(ns=ns[0] if ns else 0, windows=79, items=5000, fallback=0)
            return batch_result(dict(seed=87, files=5000, bytes=20480000,
                                mode="verify", name="many-small", vfs_batches=[batch | change],
                                vfs=dict(runs=1, samples_ns=ns), cp=dict(runs=1, samples_ns=[cp])))
        self.assertFalse(measure([120000000],80000000)["absolute_miss"])
        self.assertTrue(measure([120000001],90000000)["absolute_miss"])
        self.assertTrue(measure([120000000],79999999)["relative_miss"])
        self.assertFalse(measure([120000000],80000000)["relative_miss"])
        for change in (dict(windows=78), dict(items=4999), dict(fallback=1), dict(fallback=False)):
            with self.assertRaises(ValueError):
                measure([1], 1, **change)
        for bad in ([], [1,2], [True], [0], [-1]):
            with self.assertRaises(ValueError):
                measure(bad, 1)

    def test_dedicated_batch_requires_every_window_and_exact_medians(self):
        from check_copy_series import validate
        def series(ns):
            return dict(runs=30, samples_ns=[ns]*30, median_ns=ns, p95_ns=ns)
        sample = dict(mode="bench", unstable=False, name="many-small", seed=3841,
                      files=5000, bytes=20480000, vfs=series(120000000),
                      cp=series(80000000), rsync=series(150000000),
                      vfs_batches=[dict(ns=120000000, items=5000, windows=79, fallback=0)
                                   for _ in range(30)])
        self.assertEqual(validate(sample, "bench"), (120, 80, False, False))
        from check_copy_series import collect, pair, storage
        sha = "a" * 40
        with TemporaryDirectory() as tmp, patch.dict("os.environ", {
            "TMPDIR": "/btrfs", "HICS_CHAPTER_EXT4": "/ext4", "CARGO_TARGET_DIR": "/target"
        }):
            root = Path(tmp)
            with self.assertRaises(FileNotFoundError):
                pair(root, "bench", sha)
            for device in ("ext4 /dev/sda1", "btrfs /dev/nvme0n1p2"):
                with patch("check_copy_series.subprocess.check_output", return_value=device):
                    with self.assertRaises(ValueError):
                        storage(tmp, "ext4")

            def command(args, **kw):
                if args[0] == "findmnt":
                    return ("ext4 /dev/nvme0n1p1" if args[-1] == "/ext4"
                            else "btrfs /dev/nvme0n1p2[/@tmp]")
                fs = kw["env"]["TMPDIR"].lstrip("/")
                return json.dumps(sample | dict(environment=dict(sha=sha, dirty=False, fs=fs)))

            with patch("check_copy_series.subprocess.check_output", side_effect=command):
                collect(root, "bench")
            self.assertEqual(pair(root, "bench", sha),
                             dict.fromkeys(("ext4", "btrfs"), (120, 80, False, False)))
            with self.assertRaises(ValueError):
                pair(root, "bench", "b" * 40)
            path = root / "btrfs.json"
            original = json.loads(path.read_text())
            for key, value in (("fs", "ext4"), ("dirty", True)):
                changed = copy.deepcopy(original)
                changed["report"]["environment"][key] = value
                path.write_text(json.dumps(changed))
                with self.assertRaises(ValueError):
                    pair(root, "bench", sha)
            path.write_text(json.dumps(original))
            cli = [sys.executable, "-B", str(Path(__file__).with_name("check_copy_series.py")),
                   "--pair", tmp, "bench", sha]
            subprocess.run(cli, check=True, capture_output=True, timeout=15)
            original["report"]["cp"] = series(79000000)
            path.write_text(json.dumps(original))
            self.assertEqual(pair(root, "bench", sha)["btrfs"][2:], (False, True))
            proc = subprocess.run(cli, capture_output=True, timeout=15)
            self.assertEqual(proc.returncode, 1)
            self.assertIn(b"ext4", proc.stdout)
            self.assertIn(b"btrfs", proc.stdout)
            self.assertIn(b"warm copy budget exceeded", proc.stderr)
        for update in (dict(fallback=1), dict(items=4999), dict(windows=78), dict(ns=1)):
            changed = copy.deepcopy(sample)
            changed["vfs_batches"][-1].update(update)
            with self.assertRaises(ValueError):
                validate(changed, "bench")
        for field in ("runs", "median_ns", "p95_ns"):
            with self.assertRaises(ValueError):
                validate(sample | dict(cp=sample["cp"] | {field: 1}), "bench")
        for i in range(15, 30):
            sample["vfs"]["samples_ns"][i] += 1
            sample["vfs_batches"][i]["ns"] += 1
        sample["vfs"]["p95_ns"] += 1
        self.assertEqual(validate(sample, "bench")[2:], (True, True))
        with self.assertRaises(ValueError):
            validate(sample, "cold")

    def test_rotated_normal_history(self):
        from check_copy_durability import verify_normal_history
        rows = []
        for start, stop in ((4500, 4608), (4608, 4864), (4864, 5000)):
            for op in range(start, stop):
                rows.append(dict(k="op.begin", op=str(op), kind="copy", target=str(op),
                                 copy=dict(strict_durability=False)))
            for op in range(start, stop):
                rows.append(dict(k="step.done", op=str(op), created=str(op), observed={"inode": op}))
                rows.append(dict(k="op.commit", op=str(op), items=1, bytes=4096))
        entries = [dict(target=str(op), identity={"object": {"inode": op}}) for op in range(5000)]
        rows.extend(dict(k="copy.part", op="undo", index=i, count=10,
                         entries=entries[i*500:(i+1)*500]) for i in range(10))
        verify_normal_history(rows)
        for index, change in ((107, dict(k="step.done")), (324, dict(op="4500")),
                              (580, dict(unsafe_direct=True)), (581, dict(bytes=4095)),
                              (1498, dict(observed={"inode": 1})),
                              (1499, dict(op="wrong")), (-1, dict(index=0))):
            broken = rows.copy()
            broken[index] = rows[index] | change
            with self.assertRaises(ValueError):
                verify_normal_history(broken)
        with self.assertRaises(ValueError):
            verify_normal_history(rows[:-1])

    def test_f5_progress_evidence(self):
        from check_copy_durability import progress_samples
        short = "MEASURE progress 0:0:0 0:5000:5000"
        self.assertEqual(len(progress_samples(short, [0, 90_000_000])), 2)
        with self.assertRaises(ValueError):
            progress_samples(short, [0, 200_000_000])
        line = "MEASURE progress 0:0:0 1:5000:64 2:5000:320 0:5000:5000"
        times = [0, 100_000_000, 200_000_000, 210_000_000]
        self.assertEqual(progress_samples(line, times)[2], (2, 5000, 320))
        for bad in ("", short, line + "\n" + line, line.replace("320", "63"),
                    line.replace("2:5000", "3:5000"), line.replace("1:5000", "1:60"),
                    line.replace("5000:5000", "5000:4999"), line + " bad"):
            with self.assertRaises(ValueError):
                progress_samples(bad, times)

    def test_wayland_series_evidence(self):
        from f5_journal_series import display, summarize
        probe = "MEASURE display wayland opengl qt=6.9.0 dpr_milli=1250 mhz=60000 logical=1536x864"
        observed = display(probe, "1.25", "6.9.0", "1920x1080")
        self.assertEqual(observed["logical_size"], [1536, 864])
        fractional = probe.replace("1250", "1500").replace("1536x864", "1707x960")
        self.assertEqual(display(fractional, "1.5", "6.9.0", "2560x1440")["dpr_milli"], 1500)
        with self.assertRaises(ValueError):
            display(probe, "1.25", "6.9.0", "2560x1440")
        for bad in ("", probe+"\n"+probe, probe+"\nMEASURE f5_stages_ns start:1:1",
                    probe.replace("wayland", "offscreen"),
                    probe.replace("opengl", "software"), probe.replace("1250", "1500"),
                    probe.replace("60000", "0"), probe.replace("60000", "120000"),
                    probe.replace("6.9.0", "6.12.0")):
            with self.assertRaises(ValueError):
                display(bad, "1.25", "6.9.0", "1920x1080")
        env = dict(sha="a"*40, binary_sha256="b"*64)
        rows = [dict(parse(LOG), display=observed, case="F5/5000x4096/normal/wayland/opengl/v1", wall_ms=ms) for ms in (450, 249, 250)]
        with self.assertRaises(ValueError):
            summarize(env, env, [rows[0] | {"case": CASE}, *rows[1:]])
        result = summarize(env, env, rows)
        self.assertEqual((result["median_ms"], result["p95_ms"]), (250, 450))
        self.assertTrue(result["within_budget"])
        rows[2]["wall_ms"] = 251
        self.assertFalse(summarize(env, env, rows)["within_budget"])
        for bad in (env | {"sha": "c"*40}, env | {"binary_sha256": "d"*64}):
            with self.assertRaises(ValueError):
                summarize(env, bad, rows)
        with self.assertRaises(ValueError):
            summarize(env, env, rows[:2])
        rows[2]["display"] = observed | {"refresh_millihertz": 120000}
        with self.assertRaises(ValueError):
            summarize(env, env, rows)

    def test_f5_version_follows_wayland_listener(self):
        from f5_journal_series import compositor
        with TemporaryDirectory() as tmp, socket.socket(socket.AF_UNIX) as server:
            path = Path(tmp) / "wl"
            server.bind(str(path))
            server.listen(4)
            nested = dict(instance="nested", pid=os.getpid())
            host = dict(instance="host", pid=os.getpid()+1)
            with patch("f5_journal_series.output", side_effect=[
                json.dumps([host, nested]), "Hyprland 0.56.2 built from branch v0.56.2"
            ]) as query:
                self.assertEqual(compositor(path), dict(hyprland="0.56.2",
                                 compositor_pid=os.getpid(), socket_inode=path.stat().st_ino))
                query.assert_called_with("hyprctl", "-i", "nested", "version")
            for rows in ([host], [nested, nested]):
                with patch("f5_journal_series.output", return_value=json.dumps(rows)):
                    with self.assertRaises(ValueError):
                        compositor(path)

    def test_durability_profile(self):
        from check_copy_durability import summary, verify
        def log(journal, files):
            progress = "MEASURE progress 0:0:0 1:0:0 2:64:0 3:5000:0 4:5000:64 5:5000:320 0:5000:5000\n"
            return LOG + progress + "".join(f"SYNC {kind} calls={calls} ns=100 errors=0\n"
                                 for kind, calls in (("journal",journal),("other",files),("directory",files)))
        from f5_journal_series import wayland_sample
        probe = "MEASURE display wayland opengl qt=6.9.0 dpr_milli=1250 mhz=60000 logical=1536x864"
        row = wayland_sample(log(34, 19) + probe, "1.25", "6.9.0", "1920x1080")
        self.assertEqual(row["case"], "F5/5000x4096/normal/wayland/opengl/v1")
        with self.assertRaises(ValueError):
            wayland_sample(log(34, 19), "1.25", "6.9.0", "1920x1080")
        for files in (0,2500,5000):
            calls = 34 if files == 0 else 5080
            rotations = 19 if not files else 72
            verify(log(calls, files+rotations), files)
            with self.assertRaises(ValueError):
                verify(log(calls, files+rotations-1), files)
            for wrong in (calls-1, calls+1, 87, 159, 5080 if not files else 34):
                with self.assertRaises(ValueError):
                    verify(log(wrong, files+85), files)
            with self.assertRaises(ValueError):
                verify(log(calls, files+1000), files)

        rows = {"profile-normal": verify(log(34, 85), 0),
                "profile": verify(log(5080, 5085), 5000)}
        with self.assertRaises(ValueError):
            summary(rows)
        rows["profile-mixed"] = verify(log(5080, 2585), 2500)
        rows["profile-normal"]["wall_ms"] = 250
        rows["profile"]["wall_ms"] = 251
        text = summary(rows)
        self.assertIn("5 000 × 4 КиБ, полный пайплайн с прогрессом", text)
        self.assertIn("| profile-normal | 34 | within budget |", text)
        self.assertIn("| profile | 5080 | exceeded |", text)

    def test_window_fences(self):
        data = Path(__file__).resolve().parents[1] / "docs/implementation/benchmarks/f01"
        reports = {"window": profile((data / "window.log").read_text())}
        self.assertEqual(reports, json.loads((data / "window.json").read_text()))
        self.assertEqual(markdown(reports), (data / "window.md").read_text())
        self.assertEqual(reports["window"]["fsync"]["journal"]["calls"], 5000+79+1)

    def test_published_profiles(self):
        data = Path(__file__).resolve().parents[1] / "docs/implementation/benchmarks/f01"
        reports = json.loads((data / "profile.json").read_text())
        self.assertEqual(list(reports), ["before", "after"])
        for name in reports:
            self.assertEqual(reports[name], profile((data / f"{name}.log").read_text()))
        self.assertEqual(markdown(reports), (data / "profile.md").read_text())

if __name__ == "__main__":
    if not unittest.main(exit=False).result.wasSuccessful():
        raise SystemExit(1)
    print("PASS F01 median threshold and verified profiles")
