"""Isolated GVfs SFTP, FTP and explicit/implicit FTPS fixtures. Pin exactly the generated loopback host key."""

from fixture_checks import fixture_check, verify_network_picker
import os
import subprocess
import sys
import tempfile


def exercise(env, binary, private, case):
    port = int(env["HICS_SFTP_PORT"])
    known = case / "known_hosts"
    known.write_text(f"[127.0.0.1]:{port} {env['HICS_SFTP_PUBLIC']}\n")
    config = case / "ssh_config"
    config.write_text(
        f"Host 127.0.0.1\n  User fixture\n  UserKnownHostsFile {known}\n"
        "  StrictHostKeyChecking yes\n  IdentityAgent none\n"
        "  PreferredAuthentications password\n  NumberOfPasswordPrompts 1\n"
    )
    helper = case / "ssh"
    helper.write_text('#!/bin/sh\nexec /usr/bin/ssh -F "$HICS_TEST_SSH_CONFIG" "$@"\n')
    helper.chmod(0o700)
    env.update(
        HICS_TEST_SSH_CONFIG=str(config),
        PATH=str(case) + os.pathsep + env["PATH"],
        GIO_USE_VFS="gvfs",
    )
    env.pop("DBUS_SESSION_BUS_ADDRESS", None)
    env.pop("SSH_AUTH_SOCK", None)
    # OpenSSH adds a hashed ControlPath and random suffix under gvfsd-sftp.
    # A nested evidence directory can overflow sockaddr_un after authentication.
    with tempfile.TemporaryDirectory(prefix="g-", dir="/var/tmp/dpfm") as runtime:
        run = subprocess.run(
            ["dbus-run-session", "--", sys.executable, "-B", __file__, binary],
            env=dict(env, XDG_RUNTIME_DIR=runtime),
            capture_output=True,
            timeout=45,
            check=False,
        )
    transcript = run.stdout + run.stderr
    fixture_check(env["HICS_SFTP_PASSWORD"].encode(), 'not in', transcript)
    assert run.returncode == 0 and b"PASS: GVfs challenge and mount" in transcript, (
        transcript[-1600:]
    )
    verify_network_picker(transcript, case)
    fixture_check(b"hics-fm-qml:", 'not in', transcript)
    for folder in ["config", "state", "data"]:
        for file in private[folder].rglob("*"):
            if file.is_file() and not file.is_symlink():
                fixture_check(env["HICS_SFTP_PASSWORD"].encode(), 'not in', file.read_bytes())


def ftp_picker(env, binary, case, port, ca=None, *, implicit=False):
    command = ["dbus-run-session", "--", sys.executable, "-B", __file__, binary]
    env = env.copy()
    env.pop("HICS_GVFS_FTPS", None)
    env.pop("HICS_GVFS_FTPIS", None)
    with tempfile.TemporaryDirectory(prefix="g-", dir="/var/tmp/dpfm") as runtime:
        if ca:
            # Trust only the disposable CA inside the private mount namespace.
            # Both D-Bus sockets and application data stay on disk.
            anchors = case / "anchors"
            anchors.mkdir()
            (anchors / "fixture.crt").write_bytes(ca.read_bytes())
            command = [
                "bwrap", "--die-with-parent", "--ro-bind", "/", "/", "--dev", "/dev",
                "--bind", runtime, runtime, "--bind", runtime, "/tmp",
                "--bind", str(case), str(case),
                "--ro-bind", str(anchors), "/etc/ca-certificates/trust-source/anchors",
                "--ro-bind", str(ca), os.path.realpath("/etc/ssl/certs/ca-certificates.crt"),
                "--", *command,
            ]
            env["HICS_GVFS_FTPS"] = "1"
            if implicit:
                fixture_check(port, "==", 990)
                env["HICS_GVFS_FTPIS"] = "1"
                command = ["setpriv", "--ambient-caps=-all", "--inh-caps=-all", *command]
        run = subprocess.run(
            command,
            env=dict(env, XDG_RUNTIME_DIR=runtime, GIO_USE_VFS="gvfs",
                     HICS_FM_TEST_FLOW="sftp", HICS_GVFS_GUI_CASE="1", HICS_GVFS_FTP_PORT=str(port)),
            capture_output=True, timeout=45, check=False,
        )
    transcript = run.stdout + run.stderr
    marker = b"PASS: GVfs FTPS picker" if ca else b"PASS: GVfs FTP picker"
    fixture_check(run.returncode == 0 and marker in transcript)
    verify_network_picker(transcript, case)
    fixture_check(b"hics-fm-qml:", "not in", transcript)


def session():
    """Stop only this private session's tracker, after the GUI confirms navigation."""
    with subprocess.Popen(["/usr/lib/gvfsd", "--no-fuse"]) as daemon:
        try:
            subprocess.run(
                ["gdbus", "wait", "--session", "--timeout", "4", "org.gtk.vfs.Daemon"],
                check=True,
            )
            if port := os.environ.get("HICS_GVFS_FTP_PORT"):
                scheme = "ftps" if os.environ.get("HICS_GVFS_FTPS") else "ftp"
                if os.environ.get("HICS_GVFS_FTPIS"):
                    scheme = "ftpis"
                subprocess.run(["gio", "mount", f"{scheme}://anonymous@127.0.0.1:{int(port)}/"],
                               stdin=subprocess.DEVNULL, check=True, timeout=8)
            with subprocess.Popen(
                [sys.argv[1], "--smoke-test"], stderr=subprocess.PIPE
            ) as app:
                dropped = False
                for line in app.stderr:
                    if line.strip() == b"GVFS_TRACKER_DROP":
                        daemon.kill()
                        daemon.wait(timeout=4)
                        dropped = True
                    else:
                        sys.stderr.buffer.write(line)
                fixture_check(app.wait() == 0 and dropped)
        finally:
            if daemon.poll() is None:
                daemon.terminate()


if __name__ == "__main__":
    session()
