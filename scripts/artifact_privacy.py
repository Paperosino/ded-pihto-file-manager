"""Non-root canary tests for the CI artifact scanner. Never echo test inputs."""
import os
from pathlib import Path
import subprocess
import tempfile

CHECK = Path(__file__).resolve().parents[1] / "ci/check-artifacts.sh"


def check(path, blocked):
    before = path.read_bytes()
    proc = subprocess.run([CHECK, path], capture_output=True, timeout=10)
    expected = ((1, b"", b"BLOCK unsafe, unreadable or sensitive artifact\n")
                if blocked else (0, b"PASS artifact privacy\n", b""))
    if (proc.returncode, proc.stdout, proc.stderr) != expected or path.read_bytes() != before:
        raise ValueError(f"privacy verdict or side effects incorrect, expected blocked={blocked}")


def main():
    if os.geteuid() == 0:
        raise SystemExit("unprivileged runner required")
    with tempfile.TemporaryDirectory() as root:
        path = Path(root) / "report"
        for encoding in ("utf-8", "utf-16-le", "utf-16-be"):
            for prefix in ("", " " * 65531):
                for value, blocked in (("status=complete", False),
                                       ("Authorization: Bearer synthetic-canary", True),
                                       ("pass\033[31mword\033[0m=synthetic-canary", True),
                                       ("--password synthetic-canary", True),
                                       ("--passwordless mode", False)):
                    path.write_bytes((prefix + value).encode(encoding))
                    check(path, blocked)
        path.write_bytes(b"pass" + b"\033[0m" * 17000 + b"word=synthetic-canary")
        check(path, True)
        if list(Path(root).iterdir()) != [path]:
            raise ValueError("unexpected files in scanned directory")
    print("PASS private artifact encodings and boundaries")


if __name__ == "__main__":
    main()
