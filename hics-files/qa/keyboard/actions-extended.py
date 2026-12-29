"""Audit the private process trace independently of the QML result labels."""
from pathlib import Path
import re
import sys
from urllib.parse import quote

NAME = "report $HOME ; #.txt"
PATH = "/work/home/" + NAME
CONTENT = b"selected file\n"
PLUGIN = "data/hics-fm/plugins/keyboard.fixture/plugin.toml"
MANIFEST = '''[plugin]
id="keyboard.fixture"
name="Keyboard fixture"
abi=1
api_version="1.0"
permissions=["spawn:dirname","spawn:printf","read:path","read:uri"]
[[action]]
id="delay"
title="Check timeout"
mime=["text/plain"]
schemes=["file"]
program="dirname"
argv=[{literal="60"}]
[[action]]
id="inspect"
title="Inspect selection"
mime=["text/plain"]
schemes=["file"]
program="printf"
argv=[{literal="--%s"},{selection="path"},{selection="uri"}]
'''
EVENTS = [
    "PASS extensions cancel before consent and return focus",
    "PASS extensions responsive during timeout",
    "PASS extensions typed argv after timeout and return to files",
]


def prepare(base):
    plugin = base / PLUGIN
    plugin.parent.mkdir(parents=True)
    with plugin.open("x") as stream:
        stream.write(MANIFEST)
    with (base / "home" / NAME).open("xb") as stream:
        stream.write(CONTENT)


def check(condition, message):
    if not condition:
        raise ValueError(message)


def verify(base):
    log = (base / "actions.log").read_text().splitlines()
    check(not any("hics-fm-qml:" in line or "Ambiguous shortcut" in line for line in log),
          "QML diagnostic or conflicting shortcut")
    check([line for line in log if line.startswith("PASS ")] == EVENTS, "missing or repeated keyboard steps")
    marks = [line.split() for line in log if line.startswith("actions ")]
    check([mark[1] for mark in marks] == ["delay", "timeout", "inspect", "result"], "consent order")
    delay, timeout, inspect, result = [int(mark[2]) for mark in marks]
    check(delay < timeout <= inspect < result and 1_800_000 <= timeout - delay < 6_000_000,
          "invalid timeout timeline")
    calls = {}
    app = None
    waits = []
    killed = {}
    entries = {int(p.suffix[1:]): p for p in (base / "trace").glob("entry.*")}
    for path in (base / "trace").glob("calls.*"):
        pid = int(path.suffix[1:])
        for line in path.read_text().splitlines():
            match = re.fullmatch(r"(\d+)\.(\d{6}) +(.+)", line)
            if not match:
                check("execve" not in line, "unrecognized execution trace")
                continue
            seconds, fraction, syscall = match.groups()
            stamp = int(seconds) * 1_000_000 + int(fraction)
            if syscall == "+++ killed by SIGKILL +++":
                killed[pid] = stamp
            if syscall.startswith(("wait4(", "waitid(")):
                waits.append((stamp, syscall))
            if not syscall.startswith(("execve(", "execveat(")):
                continue
            check(syscall.startswith("execve(") and syscall.endswith("= 0") and pid in entries,
                  f"unexpected execution or missing entry for {pid}: {syscall}")
            program, env, *argv, end = entries.pop(pid).read_bytes().decode().split("\0")
            check(not end and argv and argv[0] == program, f"invalid process entry for {pid}")
            if program == "/app":
                check(app is None and argv == ["/app"] and env == "1" and stamp < delay,
                      "unexpected app launch")
                app = pid
                continue
            if program == "/proc/self/exe" and argv == [program, "--hics-index-worker"]:
                check(env == "1" and stamp < delay, "unexpected index worker")
                continue
            check(program in ("/usr/bin/dirname", "/usr/bin/printf") and env == "0",
                  f"unexpected execution or inherited environment: {program} pid={pid}")
            check(program not in calls, f"duplicate execution: {program}")
            calls[program] = (pid, stamp, argv)
    check(not entries, "untraced process entry")
    check(set(calls) == {"/usr/bin/dirname", "/usr/bin/printf"}, "missing execution")
    slow, started, argv = calls["/usr/bin/dirname"]
    check(delay <= started < timeout and argv == ["/usr/bin/dirname", "--", "60"], "wrong delay process")
    fast, printed, argv = calls["/usr/bin/printf"]
    check(app is not None and len({app, fast, slow}) == 3 and inspect <= printed < result,
          "unexpected process identity or early invocation")
    check(argv == ["/usr/bin/printf", "%s\\n", "--%s", PATH, "file://" + quote(PATH)],
          "wrong argument boundaries or URI encoding")
    # NotDumpable hides the status pointer. Require the independent death
    # event in the child's trace AND a completed wait returning that PID.
    reaped = re.compile(rf"wait4\({slow}, .*, .*\) += {slow}$")
    check(started < killed.get(slow, 0) <= timeout, "missing SIGKILL for delay process")

    def collected(call):
        if reaped.fullmatch(call):
            return "WIF" not in call or "WTERMSIG(s) == SIGKILL" in call
        return (call.startswith("waitid(") and "si_code=CLD_KILLED," in call
                and f"si_pid={slow}," in call and "si_status=SIGKILL" in call
                and "WEXITED" in call and "WNOWAIT" not in call and call.endswith("= 0"))

    check(any(started < stamp <= timeout and collected(call) for stamp, call in waits),
          "no completed wait for the killed helper")
    selected = base / "home" / NAME
    check(list((base / "home").iterdir()) == [selected] and not selected.is_symlink()
          and selected.read_bytes() == CONTENT, "changed selection")
    check((base / PLUGIN).read_bytes() == MANIFEST.encode(), "modified manifest")


if __name__ == "__main__":
    mode, directory = sys.argv[1:]
    if mode == "prepare":
        prepare(Path(directory))
    elif mode == "verify":
        verify(Path(directory))
        print(*EVENTS, sep="\n")
        print("PASS actions trace exact argv and reaped timeout before recovery")
    else:
        sys.exit("expected prepare or verify")
