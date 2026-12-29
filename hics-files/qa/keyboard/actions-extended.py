"""Audit the private process trace independently of the QML result labels."""
import json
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
    for path in (base / "trace").glob("calls.*"):
        pid = int(path.suffix[1:])
        for line in path.read_text().splitlines():
            match = re.fullmatch(r"(\d+)\.(\d{6}) +(.+)", line)
            if not match:
                check("execve" not in line, "unrecognized execution trace")
                continue
            seconds, fraction, syscall = match.groups()
            stamp = int(seconds) * 1_000_000 + int(fraction)
            if syscall.startswith(("wait4(", "waitid(")):
                waits.append((stamp, syscall))
            if not syscall.startswith(("execve(", "execveat(")):
                continue
            if syscall.startswith('execve("/app", '):
                check(app is None and syscall.endswith("= 0") and stamp < delay, "unexpected app launch")
                app = pid
                continue
            # Only the two approved helpers may run in this isolated app.
            call = re.fullmatch(r'execve\("(/usr/bin/(?:dirname|printf))", (\[.*\]), '
                                r'(?:0x[0-9a-f]+ /\* 0 vars \*/|NULL)\) += 0', syscall)
            check(call, f"unexpected execution or inherited environment: {syscall}")
            program, argv = call.groups()
            check(program not in calls, f"duplicate execution: {program}")
            calls[program] = (pid, stamp, json.loads(argv))
    check(set(calls) == {"/usr/bin/dirname", "/usr/bin/printf"}, "missing execution")
    slow, started, argv = calls["/usr/bin/dirname"]
    check(delay <= started < timeout and argv == ["/usr/bin/dirname", "--", "60"], "wrong delay process")
    fast, printed, argv = calls["/usr/bin/printf"]
    check(app is not None and len({app, fast, slow}) == 3 and inspect <= printed < result,
          "unexpected process identity or early invocation")
    check(argv == ["/usr/bin/printf", "%s\n", "--%s", PATH, "file://" + quote(PATH)],
          "wrong argument boundaries or URI encoding")
    reaped = re.compile(rf'wait4\({slow}, \[\{{WIFSIGNALED\(s\) && WTERMSIG\(s\) == SIGKILL\}}\], .*\) += {slow}$')
    def collected(call):
        if reaped.fullmatch(call):
            return True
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
