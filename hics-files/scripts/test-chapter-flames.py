"""Synthetic SVG fixtures exercise attachment checks without profiling workloads."""
from pathlib import Path
import tempfile
import unittest

import chapter_ci
from chapter_fixture import chapter_fixture
import chapter_profiles
import json
from unittest.mock import patch
from chapter_flames import plan, verify


def graph(title):
    return f"""<svg xmlns="http://www.w3.org/2000/svg">
    <text id="title">{title}</text><g id="frames">
    <g><title>chapter_ops (15 samples, 75.00%)</title><rect width="100.0"/></g>
    <g><title>hics_fm_ops::run (15 samples, 75.00%)</title><rect width="100.0"/></g>
    </g></svg>"""


class Attachments(unittest.TestCase):
    def setUp(self):
        self.report = chapter_fixture()
        self.entries = plan(self.report)["graphs"]
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.directory = Path(temp.name)
        for entry in self.entries:
            (self.directory / entry["file"]).write_text(graph(entry["title"]))

    @patch.object(chapter_profiles.subprocess, "run")
    @patch.object(chapter_profiles.subprocess, "check_output")
    def test_replay_needs_requested_measurements_before_rendering(self, capture, run):
        row = next(r for r in self.report["samples"] if r["route"] == "sort")
        names = [row["name"]]
        for rows in ([], [row, row], [dict(row, route="listing")],
                     [{k: v for k, v in row.items() if k != "series"}]):
            capture.return_value = b"\n".join(json.dumps(r).encode() for r in rows)
            with self.assertRaises(ValueError):
                chapter_profiles.record(names, self.directory)
            run.assert_not_called()
        routes = {}
        for sample in self.report["samples"]:
            routes.setdefault(sample["route"], []).append(sample)
        payload = b"python3;wrapper 9\nchapter_ops;hics_fm_ops::run 1\n"
        run.side_effect = lambda *args, **kwargs: kwargs["stdout"].write(payload)
        for route, rows in routes.items():
            with self.subTest(route=route), tempfile.TemporaryDirectory(dir=self.directory) as work:
                capture.return_value = b"\n".join(json.dumps(r).encode() for r in rows)
                folded = chapter_profiles.record([r["name"] for r in rows], Path(work))
                command = capture.call_args.args[0]
                self.assertIn("--user-callchains", command)
                self.assertIn("--fields=-period", run.call_args_list[-2].args[0])
                self.assertEqual(command[command.index("--call-graph") + 1], "dwarf,8192")
                if route in {"undo", "cancel", "memory"}:
                    self.assertEqual(command[command.index("-c") + 1], "50000")
                    self.assertEqual(folded.read_bytes(), b"chapter_ops;hics_fm_ops::run 1\n" * (5 if route == "undo" else 3))
                else:
                    self.assertEqual(command[command.index("-F") + 1], "99")
                    self.assertEqual(folded.read_bytes(), payload)

    def test_short_capture_must_include_product_stacks(self):
        names = [e["name"] for e in self.entries if e["route"] == "undo"]
        self.assertTrue(names)
        for payload in (b"python3;hics_fm_ops::run 3\n", b"chapter_ops;ld-linux 3\n"):
            with tempfile.TemporaryDirectory(dir=self.directory) as tmp:
                def wrapper(names, work, catalog, *, short):
                    self.assertTrue(short)
                    folded = work / "folded"
                    folded.write_bytes(payload)
                    return folded

                with patch.object(chapter_profiles, "capture", wrapper):
                    with self.assertRaisesRegex(ValueError, "missing sampled chapter_ops"):
                        chapter_profiles.record(names, Path(tmp))

    def test_short_profile_rejects_wrapper_or_loader_only(self):
        for entry in self.entries:
            if entry["route"] in {"undo", "cancel", "memory"}:
                path = self.directory / entry["file"]
                valid = graph(entry["title"])
                for bad in (valid.replace("chapter_ops", "python3"),
                            valid.replace("hics_fm_ops::run", "ld-linux")):
                    path.write_text(bad)
                    with self.assertRaisesRegex(ValueError, "missing sampled chapter_ops"):
                        verify(self.report, self.directory)
                path.write_text(valid)

    def test_complete(self):
        rows = verify(self.report, self.directory)["graphs"]
        self.assertEqual(len({row["sha256"] for row in rows}), 59)
        self.assertEqual({row["name"] for row in rows},
                         {row["name"] for row in self.report["samples"]})

    def test_missing_swapped_empty_symlink(self):
        entry = self.entries[0]
        path = self.directory / entry["file"]
        path.write_text(graph(self.entries[1]["title"]))
        with self.assertRaisesRegex(ValueError, "wrong flame graph"):
            verify(self.report, self.directory)
        path.write_text(graph(entry["title"]).replace("15 samples", "0 samples"))
        with self.assertRaisesRegex(ValueError, "no sampled"):
            verify(self.report, self.directory)
        path.unlink()
        with self.assertRaisesRegex(ValueError, "regular SVG"):
            verify(self.report, self.directory)
        path.symlink_to(self.entries[1]["file"])
        with self.assertRaisesRegex(ValueError, "regular SVG"):
            verify(self.report, self.directory)

    @patch("chapter_ci.listing_storage", return_value="ext4")
    def test_replay_publish_and_cleanup(self, storage):
        routes = {}
        for entry in self.entries:
            routes.setdefault(entry["route"], []).append(entry["name"])
        seen = []

        def capture(names, work):
            seen.append(names)
            path = work / "stacks"
            path.write_text("test;work 15")
            return path

        def draw(path, entry, folder):
            self.assertTrue(path.is_file())
            (folder / entry["file"]).write_text(graph(entry["title"]))

        target = self.directory / "result"
        with patch.object(chapter_ci, "environment", return_value=self.report["profile"]), \
                patch.object(chapter_profiles, "record", capture), \
                patch.object(chapter_profiles, "render", draw):
            chapter_profiles.collect(self.report, target, self.directory)
            storage.assert_called_once_with(self.report["profile"])
            manifest = json.loads((target / "manifest.json").read_text())
            self.assertEqual(list(routes.values()), seen)
            self.assertEqual(len(manifest["graphs"]), 59)
            self.assertEqual(set(manifest["routes"]), set(routes))
            self.assertEqual(chapter_profiles.check_bundle(self.report, target),
                             manifest["report_sha256"])
            extra = target / "perf.data"
            extra.touch()
            with self.assertRaisesRegex(ValueError, "contents"):
                chapter_profiles.check_bundle(self.report, target)
            extra.unlink()
            (target / "manifest.json").write_text(json.dumps(manifest | {"mode": "unknown"}))
            with self.assertRaisesRegex(ValueError, "mode"):
                chapter_profiles.check_bundle(self.report, target)
            manifest["routes"].popitem()
            (target / "manifest.json").write_text(json.dumps(manifest))
            with self.assertRaisesRegex(ValueError, "coverage"):
                chapter_profiles.check_bundle(self.report, target)
            with self.assertRaisesRegex(ValueError, "new profile"):
                chapter_profiles.collect(self.report, target, self.directory)

        failed = self.directory / "failure"
        before = set(self.directory.iterdir())
        with patch.object(chapter_ci, "environment", return_value=self.report["profile"]), \
                patch.object(chapter_profiles, "record", capture), \
                patch.object(chapter_profiles, "render", side_effect=ValueError("broken renderer")):
            with self.assertRaisesRegex(ValueError, "broken renderer"):
                chapter_profiles.collect(self.report, failed, self.directory)
        self.assertEqual(set(self.directory.iterdir()), before)

    def test_stale_machine(self):
        with patch.object(chapter_ci, "environment", return_value={}):
            with self.assertRaisesRegex(ValueError, "machine changed"):
                chapter_profiles.collect(self.report, self.directory / "out", self.directory)

    def test_profile_plan_rejects_interrupted_collection(self):
        for state in ({"pending": ["environment"]}, {"failures": ["environment"]}):
            with self.assertRaisesRegex(ValueError, "incomplete"):
                plan(self.report | state)

    def test_profile_plan_requires_sort_samples(self):
        row = next(r for r in self.report["samples"] if r["route"] == "sort")
        del row["series"]
        self.report["archived"] = True
        with self.assertRaisesRegex(ValueError, "sorting series"):
            plan(self.report)

    def test_revision_and_coverage(self):
        self.report["profile"]["sha"] = "1" * 40
        with self.assertRaisesRegex(ValueError, "regular SVG"):
            verify(self.report, self.directory)
        self.report["samples"].pop()
        with self.assertRaisesRegex(ValueError, "exactly one"):
            plan(self.report)


if __name__ == "__main__":
    unittest.main()
