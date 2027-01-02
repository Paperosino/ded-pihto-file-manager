"""Synthetic trace mutations. No GUI, process tracing or helper execution."""
from pathlib import Path
import re
import runpy
import tempfile
import tomllib
import unittest

SOURCE = Path(__file__).with_name("actions-extended.py")
probe = runpy.run_path(str(SOURCE))
EXEC = "execve(0x556f6748fa60, 0x556f67490030, 0x556f67491980) = 0\n"
DELAY = "10.010000 " + EXEC + "12.002000 +++ killed by SIGKILL +++\n"
PRINT = "12.110000 " + EXEC
WAIT = "12.003000 wait4(21, 0x7fee763ea828, WNOHANG, NULL) = 21\n"
FORMAT = b"/usr/bin/printf\x000\0/usr/bin/printf\0%s\\n\0--%s\0/work/home/report $HOME ; #.txt\0" \
         b"file:///work/home/report%20%24HOME%20%3B%20%23.txt\0"


class Evidence(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        (self.root / "home").mkdir()
        probe["prepare"](self.root)
        trace = self.root / "trace"
        trace.mkdir()
        (trace / "calls.10").write_text('9.400000 execve("/app", ["/app"], 0xff /* 9 vars */) = 0\n')
        (trace / "entry.10").write_bytes(b"/app\x001\0/app\0")
        (trace / "entry.21").write_bytes(b"/usr/bin/dirname\x000\0/usr/bin/dirname\0--\00060\0")
        self.entry = trace / "entry.22"
        self.entry.write_bytes(FORMAT)
        self.delay = trace / "calls.21"
        self.wait = trace / "calls.11"
        self.printed = trace / "calls.22"
        self.delay.write_text(DELAY)
        self.wait.write_text(WAIT)
        self.printed.write_text(PRINT)
        self.log = self.root / "actions.log"
        first, second, third = probe["EVENTS"]
        self.log.write_text(f"{first}\nactions delay 10000000\nactions timeout 12010000\n{second}\n"
                            f"actions inspect 12100000\nactions result 12120000\n{third}\n")

    def verify(self):
        probe["verify"](self.root)

    def test_contract(self):
        self.verify()
        manifest = tomllib.loads((self.root / probe["PLUGIN"]).read_text())
        self.assertEqual([a["program"] for a in manifest["action"]], ["dirname", "printf"])
        cpp = SOURCE.with_suffix(".cpp").read_text()
        self.assertEqual(re.findall(r'fprintf\(stderr, "(PASS [^"]+)\\n"', cpp), probe["EVENTS"])
        self.assertFalse(any(s in cpp for s in ("forceActiveFocus", "mouseClick", "extensionRequest(")))

    def test_argv(self):
        for bad in (FORMAT.replace(b"report $HOME", b"report\0$HOME"), FORMAT.replace(b"%3B", b";"),
                    FORMAT.replace(b"\x000\0", b"\x001\0"), FORMAT.replace(b"\\n", b"\n"),
                    FORMAT.replace(b"printf", b"sh"), FORMAT + b"\0"):
            self.entry.write_bytes(bad)
            with self.assertRaises(ValueError):
                self.verify()
        self.entry.unlink()
        with self.assertRaises(ValueError):
            self.verify()
        self.entry.write_bytes(FORMAT)
        for bad in (PRINT.replace("12.110000", "10.000000"), PRINT + PRINT, ""):
            self.printed.write_text(bad)
            with self.assertRaises(ValueError):
                self.verify()

    def test_extra_child(self):
        trace = self.root / "trace"
        (trace / "calls.24").write_text("9.510000 " + EXEC)
        entry = trace / "entry.24"
        worker = b"/proc/self/exe\x001\0/proc/self/exe\0--hics-index-worker\0"
        entry.write_bytes(worker)
        self.verify()
        for bad in (worker + b"extra\0", FORMAT, worker.replace(b"index", b"other")):
            entry.write_bytes(bad)
            with self.assertRaises(ValueError):
                self.verify()
        (trace / "calls.24").unlink()
        with self.assertRaisesRegex(ValueError, "untraced"):
            self.verify()

    def test_delay_environment_and_argv(self):
        entry = self.root / "trace/entry.21"
        original = entry.read_bytes()
        for bad in (original.replace(b"60", b"1"), original.replace(b"\x000\0", b"\x001\0")):
            entry.write_bytes(bad)
            with self.assertRaises(ValueError):
                self.verify()

    def test_timeout(self):
        for bad in ("", WAIT.replace("21", "22"), WAIT.replace("WNOHANG", "WIFEXITED"),
                    WAIT.replace("= 21", "= 0"), WAIT.replace("12.003000", "12.100000")):
            self.wait.write_text(bad)
            with self.assertRaises(ValueError):
                self.verify()
        self.wait.write_text(WAIT)
        for bad in (DELAY.replace("SIGKILL", "SIGTERM"), DELAY.replace("10.010000", "9.999000"), DELAY * 2):
            self.delay.write_text(bad)
            with self.assertRaises(ValueError):
                self.verify()

    def test_waitid(self):
        record = ("12.003000 waitid(P_PIDFD, 7, {si_signo=SIGCHLD, si_code=CLD_KILLED, "
                  "si_pid=21, si_uid=1000, si_status=SIGKILL}, WEXITED, NULL) = 0\n")
        self.wait.write_text(record)
        self.verify()
        self.wait.write_text(record.replace("WEXITED", "WEXITED|WNOWAIT"))
        with self.assertRaisesRegex(ValueError, "completed wait"):
            self.verify()

    def test_observations(self):
        original = self.log.read_text()
        for bad in (original + original, original.replace("12010000", "10020000"),
                    original + "Ambiguous shortcut", original.split("\n", 1)[1]):
            self.log.write_text(bad)
            with self.assertRaises(ValueError):
                self.verify()
        self.log.write_text(original)
        (self.root / "home" / probe["NAME"]).write_bytes(b"changed")
        with self.assertRaisesRegex(ValueError, "selection"):
            self.verify()


if __name__ == "__main__":
    unittest.main()
