"""Private GUI callback for sftp_acceptance's HICS_SFTP_GUI_CASE only."""
import os
from pathlib import Path
import subprocess
import sys


def verify(route, uri, code, output, secret):
    marker = f"verified {route} {uri} read me.txt 81920 286720".encode()
    if not secret or secret.encode() in output:
        raise ValueError("unsafe fixture output")
    if code or [line for line in output.splitlines() if line.startswith(b"verified ")] != [marker]:
        sys.stderr.buffer.write(output[-3000:])
        raise ValueError("missing or ambiguous SFTP result")


def run():
    route = os.environ["ROUTE"]
    port = int(os.environ["HICS_SFTP_PORT"])
    if route not in ("address", "cli") or not 1024 <= port <= 65535:
        raise ValueError("invalid isolated route")
    if sys.argv[1:] != ["--flow", "sftp", "--binary", "/debug/hics-fm-app",
                        "--output", "/work", "--locale", "en"]:
        raise ValueError("unexpected fixture invocation")
    uri = f"sftp://127.0.0.1:{port}/docs/"
    home = Path("/work/home")
    ssh = home / ".ssh"
    ssh.mkdir(mode=0o700)
    public = os.environ["HICS_SFTP_PUBLIC"]
    with (ssh / "known_hosts").open("x") as trust:
        trust.write(f"[127.0.0.1]:{port} {public}\n")
    secret = os.environ["HICS_SFTP_PASSWORD"]
    env = {k: v for k, v in os.environ.items()
           if not k.startswith(("HICS_", "SSH_", "CARGO_"))}
    env.update(HOME=str(home), XDG_DATA_HOME="/work/data", LD_PRELOAD="/probe.so",
               FIXTURE_SECRET=secret, URI=uri)
    result = subprocess.run([sys.argv[4]], env=env, cwd=home, stdout=subprocess.PIPE,
                            stderr=subprocess.STDOUT, timeout=55)
    verify(route, uri, result.returncode, result.stdout, secret)
    if "KBD_BRIDGE" in env:
        marker = b"PASS keyboard FUSE read and release"
        if result.stdout.splitlines().count(marker) != 1:
            raise ValueError("missing bridge evidence")
        print(marker.decode(), flush=True)
    print(f"verified {route} {uri} read me.txt 81920 286720", flush=True)


def self_test():
    from contextlib import redirect_stderr
    uri = "sftp://127.0.0.1:23456/docs/"
    line = f"verified address {uri} read me.txt 81920 286720\n".encode()
    verify("address", uri, 0, line, "dummy")
    with open(os.devnull, "w") as sink, redirect_stderr(sink):
        for code, output in [(1, line), (0, b""), (0, line * 2), (0, line + b"dummy"),
                             (0, line.replace(b"address", b"cli")), (0, line.replace(b"docs", b"other")),
                             (0, line.replace(b"81920", b"0")), (0, line.replace(b"read", b"wrong"))]:
            try:
                verify("address", uri, code, output, "dummy")
            except ValueError:
                continue
            raise RuntimeError("accepted invalid evidence")
    print("PASS SFTP marker self-test")


if __name__ == "__main__":
    if sys.argv[1:] == ["--self-test"]:
        self_test()
    else:
        run()
