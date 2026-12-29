"""Probe the real Qt model in a private smoke fixture, including its calling thread."""
import os
import re
from pathlib import Path
import subprocess
import sys
import tempfile

from presentation_contracts import require, rejects


def empty_interval(lines):
    start = [i for i,line in enumerate(lines) if line.startswith('write(-32101,')]
    end = [i for i,line in enumerate(lines) if line.startswith('write(-32102,')]
    require(len(start)==len(end)==1, "expected one complete interval over 5 x 20 roles")
    require(end[0]==start[0]+1, "I/O detected while reading model roles")


def probe(binary, output):
    output.mkdir(parents=True,exist_ok=True)
    env = dict(os.environ, QT_QPA_PLATFORM="offscreen", QT_QUICK_BACKEND="software")
    def run(name, extra, prefix=()):
        command = [*prefix, sys.executable, "-B", "scripts/gui-smoke.py", "--binary",binary,
                   "--output", output/(name+".png")]
        result = subprocess.run(command, env={**env, **extra}, stdout=subprocess.PIPE,
                                stderr=subprocess.STDOUT, text=True, timeout=90)
        (output/(name+".log")).write_text(result.stdout)
        require(result.returncode==0, name+" failed: "+result.stdout[-720:])
        require("PASS attached Fatal model tester" in result.stdout, name+" missing model tester")
        return result.stdout
    with tempfile.TemporaryDirectory(dir=output) as temp:
        path=Path(temp)/"events"
        log=run("roles",dict(HICS_FM_SMOKE_HIDDEN="1", HICS_FM_TEST_DATA_IO="1"),
            ("strace","-qq","-ff","-s","72","-e","trace=%file,%desc,%network,io_uring_enter","-o",path))
        require("PASS model syscall guard with injected read" in log,"missing model guard")
        print("PASS model syscall guard with injected read")
        require("HICS_ROLE_END 100" in log,"role inventory changed")
        intervals=[]
        for trace in path.parent.glob("events.*"):
            with trace.open(errors="replace") as stream:
                lines=stream.readlines()
            if any(line.startswith('write(-32101,') for line in lines):
                intervals.append(lines)
        require(len(intervals)==1,"missing or duplicate GUI trace")
        empty_interval(intervals[0])
        rejects(empty_interval,['write(-32101,','read(5, ...)',
                                'write(-32102,'])
        print("PASS model data 100 reads without I/O")
    log=run("cancel",dict(HICS_FM_SMOKE_PATTERN="1", HICS_FM_TEST_CANCEL_PUBLICATION="1"))
    require("PASS cancelled publication silent, live control emitted dataChanged" in log,
            "missing positive control")
    print("PASS no dataChanged after cancellation")
    for mode in ("button", "escape"):
        log = run("pattern-" + mode, dict(HICS_FM_SMOKE_PATTERN="1",
                                         HICS_FM_TEST_PATTERN_PROGRESS=mode))
        frames = re.findall(r"PASS pattern progress frame_ns (\d+)", log)
        require(len(frames) == 1 and 0 < int(frames[0]) <= 200_000_000
                and log.count("ACK pattern stop before delivery") == 1, mode+" pattern progress")
        print("PASS pattern progress "+mode)
    print("PASS fatal Qt model tester")


if __name__ == "__main__":
    probe(Path(sys.argv[1]), Path(sys.argv[2]))
