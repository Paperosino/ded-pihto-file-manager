"""Private Qt fixtures at full network worker and connection capacity."""
import os
from pathlib import Path
import subprocess
import sys
import time


def main(binary, root):
    root.mkdir(mode=0o700, parents=True, exist_ok=False)
    env = {k: v for k, v in os.environ.items() if not k.startswith("HICS_FM_")}
    env.update(HICS_FM_TEST_NETWORK_PRESSURE="1", HICS_FM_POOL_BLOCKING="8",
               QT_QPA_PLATFORM="offscreen", QT_QUICK_BACKEND="software")
    marker = "PASS network saturation: 8 reads, queued sentinel, 2 connection permits, drained"
    for case, flags, expected in (
        ("home", {}, ["PASS: actual QML root, 3 directory rows", marker]),
        ("copy", {"HICS_FM_SMOKE_COPY_JOB": "1"},
         ["PASS: actual copy files, source/conflict preservation and durable copy terminals", marker]),
        ("storage", {}, ["PASS storage under network saturation", "PASS: private storage lifecycle"]),
    ):
        args = (["scripts/batch-rename-smoke.py", "--flow", "storage", "--output", root/case]
                if case == "storage" else ["scripts/gui-smoke.py", "--output", root/(case+".png")])
        start = time.monotonic()
        result = subprocess.run([sys.executable, "-B", *args, "--binary", binary],
                                env=env | flags, text=True, timeout=60, stdout=subprocess.PIPE,
                                stderr=subprocess.STDOUT)
        (root/(case+".log")).write_text(result.stdout)
        if result.returncode or any(text not in result.stdout for text in expected):
            raise SystemExit(f"FAIL {case}: see {root}/{case}.log")
        print(f"PASS saturated network / {case} ({time.monotonic()-start:.2f}s including startup)")


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve())
