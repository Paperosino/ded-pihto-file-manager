"""Three private unprivileged sshd instances. No external destinations or user configuration."""
from fixture_checks import fixture_check
import contextlib
import json
import os
import pwd
import socket
import subprocess
import tempfile
import time
from pathlib import Path


@contextlib.contextmanager
def daemon(args, env):
    proc = subprocess.Popen(args, env=env, stdout=subprocess.DEVNULL)
    try:
        yield proc
    finally:
        proc.terminate()
        proc.wait(timeout=5)


def ready(proc, marker):
    deadline = time.monotonic() + 4
    while not marker.exists():
        if proc.poll() is not None or time.monotonic() >= deadline:
            raise RuntimeError("fixture startup failed")
        time.sleep(0.02)


def run(home):
    if os.getuid() == 0:
        raise RuntimeError("run unprivileged")
    bench = os.environ.get("HICS_NET_BENCH") == "1"
    user = pwd.getpwuid(os.getuid()).pw_name
    (home / ".jump-test").touch()
    (home / ".ssh").mkdir(mode=0o700)
    (home / "files").mkdir()
    (home / "files/proof.txt").write_text("jump fixture")
    config = home / "config/dpfm-storage"
    config.mkdir(parents=True)
    env = {"PATH": "/usr/bin", "HOME": str(home), "USER": user, "XDG_CONFIG_HOME": str(home / "config"),
               "XDG_DATA_HOME": str(home / "data"), "SSH_AUTH_SOCK": str(home / "agent"),
               "TMPDIR": str(home)}
    binary = Path(os.environ["CARGO_TARGET_DIR"]) / "debug/examples/jump_acceptance"
    with contextlib.ExitStack() as stack:
        agent = stack.enter_context(daemon(["ssh-agent", "-D", "-a", env["SSH_AUTH_SOCK"]], env))
        ready(agent, home / "agent")
        for name in ("user", "first", "second", "target"):
            subprocess.run(["ssh-keygen", "-q", "-t", "ed25519", "-N", "", "-f", home / name],
                           env=env, check=True)
        subprocess.run(["ssh-add", "-q", home / "user"], env=env, check=True)
        # sshd StrictModes checks every parent up to the real account home.
        # Only the disposable public key is copied outside the fixture.
        auth = Path(stack.enter_context(tempfile.TemporaryDirectory(dir=Path.home())))
        (auth / "user.pub").write_bytes((home / "user.pub").read_bytes())
        hosts = {"target": "127.0.0.1", "second": "127.0.0.2", "first": "127.0.0.3"}
        servers = []
        for name in ("target", "second", "first"):
            with socket.socket() as sock:
                sock.bind((hosts[name], 0))
                port = sock.getsockname()[1]
            route = f"PermitOpen {hosts[servers[-1][0]]}:{servers[-1][1]}" if servers else "PermitOpen none"
            profile = home / f"{name}.conf"
            profile.write_text(f"""ListenAddress {hosts[name]}
Port {port}
HostKey {home}/{name}
PidFile {home}/{name}.pid
AuthorizedKeysFile {auth}/user.pub
AllowUsers {user}
AuthenticationMethods publickey
PasswordAuthentication no
KbdInteractiveAuthentication no
PermitTTY no
AllowAgentForwarding no
X11Forwarding no
AllowStreamLocalForwarding no
AllowTcpForwarding local
{route}
ForceCommand internal-sftp {"" if bench and name == "target" else "-R"}
Subsystem sftp internal-sftp -R
""")
            proc = stack.enter_context(daemon(["/usr/bin/sshd", "-D", "-e", "-f", profile], env))
            ready(proc, home / f"{name}.pid")
            servers.append((name, port))
        env["HICS_JUMP_TARGET"] = str(servers[0][1])

        def check(count, wrong=None):
            known = home / ".ssh/known_hosts"
            lines = []
            for name, port in servers:
                key = "user" if name == wrong else name
                public = (home / f"{key}.pub").read_text()
                lines.append(f"[{hosts[name]}]:{port} {public}")
            known.write_text("".join(lines))
            profile = config / "sftp-jumps.toml"
            target = f"sftp://127.0.0.1:{servers[0][1]}/"
            hops = [f'{{server="sftp://{hosts[name]}:{port}/",user="{user}"}}'
                    for name, port in reversed(servers[1:count+1])]
            if count > 2:
                hops.append(hops[0])
            profile.write_text(f'[[route]]\ntarget="{target}"\nuser="{user}"\nvia=[{",".join(hops)}]\n')
            profile.chmod(0o600)
            expected = ["jumpProfile"] if count > 2 else ["hostKey"] if wrong else []
            subprocess.run([binary, *expected], env=env, timeout=15, check=True)

        if bench:
            check(1)
            (config / "sftp-jumps.toml").unlink()
            directory = home / "budget"
            directory.mkdir()
            for i in range(1000):
                (directory / f"file-{i:04}.txt").write_bytes(b"x" * (65536 if not i else 1))
            env["HICS_BENCH_PROFILE"] = os.getenv("HICS_BENCH_PROFILE", "loopback")
            env["HICS_BENCH_PORT"] = env["HICS_JUMP_TARGET"]
            if os.getenv("HICS_NET_ENFORCE"):
                env["HICS_NET_ENFORCE"] = "1"
            budget = binary.with_name("network_budget")
            if os.getenv("HICS_BENCH_RELEASE") == "1":
                budget = Path(os.environ["CARGO_TARGET_DIR"]) / "release/examples/network_budget"
            result = subprocess.run([budget, "sftp"], env=env, timeout=180, check=True,
                                    stdout=subprocess.PIPE, text=True)
            print(result.stdout, end="")
            profile = env["HICS_BENCH_PROFILE"]
            if profile in ("lan", "wan"):
                from net_metrics import within_latency_budget
                row, = [json.loads(line.removeprefix("NET_BUDGET="))
                        for line in result.stdout.splitlines() if line.startswith("NET_BUDGET=")]
                stat, rename = row["operations_us"]
                measurements = {"stat_median": stat, "rename": rename,
                                "sftp_first_batch": row["first_batch_ms"] * 1000,
                                "sftp_1000": row["list_ms"] * 1000,
                                "first_byte": row["preview_ms"] * 1000}
                fixture_check(row["profile"], '==', profile)
                for op, micros in measurements.items():
                    assert within_latency_budget(op, profile, micros), (profile, op, micros)
            return
        check(1)
        check(2)
        check(3)
        for name, _ in servers:
            check(2, name)
        print("PASS: one and two SSH hops, third refused, three independent key checks")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(dir="/var/tmp/dpfm") as root:
        run(Path(root))
