"""Offline checks. No process, binary, target or lock is created."""
import io
import json
from unittest import TestCase, main
from unittest.mock import patch

from qt_build_plan import DIGESTS, main as cli, plan, unique


def app(name, **changes):
    return {**dict.fromkeys(DIGESTS, "a" * 64), "id": name, "batch": "smoke",
            "clean": True, "revision": "b" * 40, "defaults": True, "features": [],
            "target_dir": "/var/tmp/dpfm/target-example", "profile": "dev",
            "package": "hics-fm-app", "triple": "host", **changes}


class Planning(TestCase):
    def test_interleaving_and_repetitions(self):
        requests = [app("first"), app("lite", defaults=False), app("repeat")]
        result = plan(requests)
        self.assertTrue(result["plan_only"])
        self.assertEqual(result["required_lock"], "/var/tmp/dpfm/qa.lock")
        regular, lite = result["steps"]
        self.assertEqual(regular["consumers"], ["first", "repeat"])
        self.assertEqual(lite["consumers"], ["lite"])
        self.assertEqual(regular["build"], ["cargo", "build", "--locked", "--offline",
                         "-j1", "-p", "hics-fm-app", "--target-dir", "/var/tmp/dpfm/target-example"])
        self.assertEqual(lite["build"], regular["build"] + ["--no-default-features"])

    def test_nine_requests_no_lost_checks(self):
        requests = [app("r" + str(i), profile="release" if i % 3 == 0 else "dev")
                    for i in range(9)]
        requests[4] = {"id": "r4", "barrier": True}
        result = plan(requests)
        self.assertEqual((result["requests"], result["builds"], result["merged"]), (9, 4, 4))
        self.assertEqual([s.get("consumers", s.get("separate")) for s in result["steps"]],
                         [["r0", "r3"], ["r1", "r2"], "r4", ["r5", "r7", "r8"], ["r6"]])

    def test_no_partial_output_or_input_echo(self):
        for raw in (b'[{"id":"private","extra":false}]', b"private", b"x"*1_048_577):
            with patch("sys.stdin") as stream, patch("sys.stdout", new_callable=io.StringIO) as out, \
                    patch("sys.stderr", new_callable=io.StringIO) as err:
                stream.buffer = io.BytesIO(raw)
                self.assertEqual(cli(), 2)
                self.assertEqual(out.getvalue(), "")
                self.assertNotIn("private", err.getvalue())

    def test_features_are_sets_not_unions(self):
        rows = [app("one", features=["gvfs", "archive-rar"]),
                app("two", features=["archive-rar", "gvfs"]), app("three", features=["gvfs"])]
        first, second = plan(rows)["steps"]
        self.assertEqual(first["consumers"], ["one", "two"])
        self.assertEqual(first["build"][-1], "archive-rar,gvfs")
        self.assertEqual(second["build"][-1], "gvfs")

    def test_separate_variants(self):
        for delta in (dict(profile="release"), dict(triple="x86_64-unknown-linux-gnu"),
                      dict(target_dir="/var/tmp/dpfm/target-other"),
                      dict(defaults=False, features=["archive-rar", "gvfs", "native-sftp"])):
            with self.subTest(delta=delta):
                a, b = plan([app("a"), app("b", **delta)])["steps"]
                self.assertNotEqual(a["key"], b["key"])
                self.assertNotEqual(a["build"], b["build"])

    def test_context_switch_cannot_be_crossed(self):
        for delta in [dict(batch="other"), dict(revision="1"*40),
                      *[{k: "3"*64} for k in DIGESTS]]:
            with self.subTest(delta=delta):
                steps = plan([app("a"), app("b", **delta), app("c")])["steps"]
                self.assertEqual([s["consumers"] for s in steps], [["a"], ["b"], ["c"]])

    def test_relink_or_fresh_run_splits_batch(self):
        steps = plan([app("a"), {"id": "test", "barrier": True}, app("b")])["steps"]
        self.assertEqual(steps[1], {"separate": "test"})
        self.assertEqual(steps[2]["consumers"], ["b"])

    def test_invalid_fails_whole_queue(self):
        for delta in (dict(defaults=1), dict(clean=False), dict(features="gvfs"),
                      dict(features=["gvfs"]*2), dict(features=["fuzz"]), dict(features=[{}]),
                      dict(profile="test"), dict(package="hics-fm-qt"), dict(command="build"),
                      dict(revision="abc"), dict(cargo_lock=None), dict(batch=""),
                      dict(target_dir="/var/tmp/dpfm/target-x/../target-y"),
                      dict(target_dir="/dev/shm/target-x"), dict(barrier=True)):
            with self.subTest(delta=delta), self.assertRaises(ValueError):
                plan([app("a"), app("b", **delta)])

    def test_missing_duplicate_or_ambiguous(self):
        for k in app("a"):
            row = app("a")
            del row[k]
            with self.subTest(k=k), self.assertRaises(ValueError):
                plan([row])
        for rows in ([], [app("a"), app("a")], [{"id": "x", "barrier": 1}], {}):
            with self.assertRaises(ValueError):
                plan(rows)
        with self.assertRaises(ValueError):
            json.loads('{"id":"a","id":"b"}', object_pairs_hook=unique)

    @patch("qt_build_plan.Path.is_symlink", return_value=True)
    def test_symlink(self, _):
        with self.assertRaises(ValueError):
            plan([app("a")])


if __name__ == "__main__":
    main()
