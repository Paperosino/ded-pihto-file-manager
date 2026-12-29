"""No Cargo. Optional --xa05 DIR replays archived experiments against 15 singles."""
from pathlib import Path
import re
import sys
import tempfile
import unittest
from unittest.mock import Mock

import acceptance_groups as groups

PACKAGE = "hics-fm-backend-local"
BIN = "/fixture/debug/deps/hics_fm_backend_local-0123456789abcdef"
ENV = {"RUST_TEST_THREADS": "5"}
REV, INPUTS = "a" * 40, "b" * 64
FINISHED = "    Finished `test` profile [unoptimized] target(s) in 0.02s\n"
HEADER = FINISHED + f"     Running unittests src/lib.rs ({BIN})\n"
NAMES = ["tests::alpha", "tests::beta"]
STAGES = tuple(f"rust:{PACKAGE}:{name}" for name in NAMES)
RAW = (HEADER + "\nrunning 2 tests\ntest tests::beta ... ok\ntest tests::alpha ... ok\n\n"
       "test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 0.01s\n\n").encode()


def listing(names):
    return (HEADER + "".join(f"{n}: test\n" for n in names)
            + f"\n{len(names)} tests, 0 benchmarks\n").encode()


def reviewed(**options):
    params = dict(package=PACKAGE, target="lib", features=(), revision=REV, inputs=INPUTS,
                  phase="post-build", env=ENV, executable=BIN,
                  listing=listing(NAMES + ["ignored", "unreviewed"]), ignored=listing(["ignored"]),
                  isolated=NAMES + ["ignored"], listing_code=0, ignored_code=0)
    return groups.review(**{**params, **options})


def commands(stages):
    return {s: ["cargo", "test", "--locked", "--offline", "-p", PACKAGE,
                s.split(":", 2)[2], "--", "--exact"] for s in stages}


def current():
    return REV, INPUTS


class GroupTests(unittest.TestCase):
    def setUp(self):
        self.review = reviewed()
        self.group, = groups.plan(STAGES, commands(STAGES), [self.review])
        self.assertIsInstance(self.group, groups.Group)

    def test_only_approved_exact_commands(self):
        more = [f"rust:{PACKAGE}:{name}" for name in ("ignored", "unreviewed", "unknown")]
        stages = list(STAGES) + more
        self.assertEqual(groups.plan(stages, commands(stages), [self.review]), [self.group] + more)
        self.assertEqual(self.group.argv, ["cargo", "test", "--locked", "--offline", "-p",
                         PACKAGE, "--lib", "--", "--exact", *NAMES, "--test-threads=1"])

    def test_boundaries(self):
        barrier = [STAGES[0], "build", STAGES[1]]
        self.assertEqual(groups.plan(barrier, commands(STAGES), [self.review]), barrier)
        for reviews in ([], [None], [self.review, self.review],
                        [reviewed(features=("unstable",))], [reviewed(target="test:foreign")]):
            self.assertEqual(groups.plan(STAGES, commands(STAGES), reviews), list(STAGES))
        cmd = commands(STAGES)
        cmd[STAGES[1]][2:2] = ["--features", "unstable"]
        self.assertEqual(groups.plan(STAGES, cmd, [self.review]), list(STAGES))
        with self.assertRaises(ValueError):
            groups.plan(STAGES * 2, cmd, [self.review])

    def test_isolation_and_phase_must_be_explicit(self):
        names = ["ancestry::tests::inside_namespace", "trash::fallback_real_second_volume_retains_original"]
        r = reviewed(listing=listing(names), ignored=listing([]), isolated=names)
        self.assertFalse(r.approved)
        first = reviewed(isolated=NAMES[:1], listing=listing(NAMES[:1]), ignored=listing([]))
        second = reviewed(isolated=NAMES[1:], phase="pre-build",
                          listing=listing(NAMES[1:]), ignored=listing([]))
        self.assertEqual(groups.plan(STAGES, commands(STAGES), [first, second]), list(STAGES))

    def test_environment_changes_after_cargo_do_not_publish(self):
        out = self.directory()
        current_inputs = Mock(side_effect=[current(), (REV, "f" * 64)])
        with self.assertRaises(ValueError):
            groups.run_group(self.group, out, ENV, self.stage, current_inputs)
        self.assertFalse(list(out.glob("rust_*.log")))

    def test_integration_target_and_feature(self):
        path = "/fixture/debug/deps/roundtrip-0123456789abcdef"
        def transform(raw):
            return raw.replace(BIN.encode(), path.encode()).replace(b"unittests src/lib.rs", b"tests/roundtrip.rs")
        review = reviewed(target="test:roundtrip", executable=path, features=("unstable",),
                          listing=transform(listing(NAMES)), ignored=transform(listing([])))
        cmd = commands(STAGES)
        for argv in cmd.values():
            argv[2:2] = ["--features", "unstable"]
        group, = groups.plan(STAGES, cmd, [review])
        self.assertEqual(group.argv[2:4], ["--features", "unstable"])
        self.assertEqual(group.argv, ["cargo", "test", "--features", "unstable",
                                      "--locked", "--offline", "-p", PACKAGE,
                                      "--test", "roundtrip", "--", "--exact", *NAMES,
                                      "--test-threads=1"])

    def test_unknown_discovery_is_single(self):
        for r in [reviewed(listing_code=101), reviewed(ignored_code=1),
                  reviewed(package="hics-fm-cli"), reviewed(listing=listing(NAMES * 2)),
                  reviewed(ignored=listing(["other"])), reviewed(ignored=b""), reviewed(revision=""),
                  reviewed(env={"CARGO_BUILD_TARGET": "other"}), reviewed(listing=listing(NAMES) * 2)]:
            self.assertIsNone(r)

    def test_corrupt_or_unexpected_output(self):
        for old, new in [(b"beta", b"alpha"), (b"beta", b"gamma"),
                         (b"running 2", b"running 1"), (b"2 passed", b"1 passed"),
                         (b"2 filtered", b"1 filtered"), (b"0 ignored", b"1 ignored"),
                         (b"... ok", b"... ignored"), (b"... ok", b"... FAILED"),
                         (b"src/lib.rs", b"src/main.rs"), (b"012345", b"abc123"),
                         (b"running", b"SKIPPED\nrunning")]:
            with self.subTest(new=new), self.assertRaises(ValueError):
                groups.audit(RAW.replace(old, new), self.group, 0)
        for raw in [RAW + RAW, RAW[:-12], RAW + b"late error\n", RAW.replace(b"test tests::beta ... ok\n", b"")]:
            with self.assertRaises(ValueError):
                groups.audit(raw, self.group, 0)

    def directory(self):
        return Path(self.enterContext(tempfile.TemporaryDirectory(dir=Path(__file__).resolve().parent)))

    def stage(self, argv, path, env):
        self.assertEqual(argv, self.group.argv)
        self.assertIs(env, ENV)
        path.write_bytes(RAW)
        return 0

    def test_reverify_original_bytes_and_bindings(self):
        out = self.directory()
        steps = groups.run_group(self.group, out, ENV, self.stage, current)
        groups.verify(self.group, out, ENV, current, steps)
        first, second = STAGES
        self.assertGreater(steps[first]["offset"], steps[second]["offset"])
        with self.assertRaises(ValueError):
            groups.verify(self.group, out, ENV, current, {first: steps[second], second: steps[first]})
        for path in list(out.iterdir()):
            data = path.read_bytes()
            path.write_bytes(data + b"!")
            with self.assertRaises(ValueError):
                groups.verify(self.group, out, ENV, current, steps)
            path.write_bytes(data)

    def test_fail_is_final_and_never_partially_accepted(self):
        for status, raw in [(101, RAW), (0, RAW[:-100])]:
            out = self.directory()
            def fail(argv, path, env):
                path.write_bytes(raw)
                return status
            callback = Mock(side_effect=fail)
            with self.assertRaises(ValueError):
                groups.run_group(self.group, out, ENV, callback, current)
            callback.assert_called_once()
            self.assertFalse(list(out.glob("rust_*.log")))
            self.assertEqual(next(out.glob("group-*.log")).read_bytes(), raw)

    def test_no_partial_cache_or_input_drift(self):
        out = self.directory()
        callback = Mock()
        with self.assertRaises(ValueError):
            groups.run_group(self.group, out, {}, callback, current)
        with self.assertRaises(ValueError):
            groups.run_group(self.group, out, ENV, callback, lambda: ("c" * 40, INPUTS))
        (out / (STAGES[0].replace(":", "_") + ".log")).touch()
        with self.assertRaises(ValueError):
            groups.run_group(self.group, out, ENV, callback, current)
        callback.assert_not_called()


def replay(folder):
    # Independent reference from separate invocations, never the candidate log.
    names = []
    for i in range(15):
        single = (folder / str(i)).read_bytes()
        header, = re.findall(rb"^ +(Running unittests src/lib.rs .+\n)", single, re.M)
        name, = re.findall(rb"^test (\S+) \.\.\. ok$", single, re.M)
        total, = re.findall(rb"1 passed; 0 failed; 0 ignored; 0 measured; (\d+) filtered out", single)
        if i and (header != reference or count != int(total) + 1):
            raise ValueError("inconsistent independent reference")
        reference, count = header, int(total) + 1
        names.append(name.decode())
    groups.parse_harness((folder / "grouped").read_bytes(), 0, reference, names, count)
    try:
        groups.parse_harness((folder / "negative").read_bytes(), 0, reference,
                             names + ["no_such_test"], count)
    except ValueError as exc:
        if str(exc) != "running count mismatch":
            raise
        print("PASS xa05: 15 independent names, negative 15/16 rejected")
        return
    raise AssertionError("accepted missing name")


if __name__ == "__main__":
    if len(sys.argv) >= 3 and sys.argv[1] == "--xa05":
        replay(Path(sys.argv[2]))
        del sys.argv[1:3]
    unittest.main()
