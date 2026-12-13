"""Isolated protocol acceptance. No configured shares, secrets or system mounts."""

import os
import secrets
import socket
import socketserver
import subprocess
import threading
import time


def launch(env, binary, case, port, secret, unlock=None):
    env.update(HICS_PROTOCOL_PORT=str(port), HICS_PROTOCOL_FIXTURE=secret)
    with subprocess.Popen(
        [binary, "--smoke-test"],
        env=env,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
    ) as client:
        try:
            if unlock:
                deadline = time.monotonic() + 25
                while (
                    not (case / "frame.locked.png").is_file() and client.poll() is None
                ):
                    if time.monotonic() > deadline:
                        raise TimeoutError("missing sharing violation")
                    time.sleep(0.025)
                assert not (case / "home/test.txt").exists()
                unlock()
                (case / "frame.released").touch()
            output, _ = client.communicate(timeout=40)
        finally:
            if client.poll() is None:
                client.kill()
                client.wait()
    assert secret.encode() not in output
    (case / "protocol.log").write_bytes(output)
    assert client.returncode == 0 and b"PASS: protocol transfer" in output, output[
        -1000:
    ]
    assert b"hics-fm-qml:" not in output


def docker(*args):
    return subprocess.check_output(["docker", *args], text=True).strip()


def samba(env, binary, case):
    from samba import NTSTATUSError, credentials, ntstatus
    from samba.dcerpc import security
    from samba.samba3 import libsmb_samba_internal as smb
    from samba.samba3 import param

    secret = secrets.token_urlsafe(24)
    os.environ["FIXTURE_SECRET"] = secret
    cid = docker(
        "run",
        "-d",
        "--pull=never",
        "-p",
        "127.0.0.1::445",
        "-e",
        "FIXTURE_SECRET",
        "--entrypoint",
        "sh",
        "dperson/samba:latest",
        "-ec",
        """mkdir /share
echo "hello" >/share/test.txt
cat >/etc/samba/smb.conf <<'CONF'
[global]
server signing = mandatory
server min protocol = SMB2_02
map to guest = Never
disable netbios = yes
[files]
path = /share
read only = yes
CONF
printf '%s\\n' "$FIXTURE_SECRET" "$FIXTURE_SECRET" | smbpasswd -s -a nobody
exec smbd --foreground --no-process-group""",
    )
    try:
        port = int(docker("port", cid, "445").split(":")[-1])

        def connect():
            lp = param.get_context()
            lp.load_default()
            lp.set("client smb transports", f"tcp:{port}")
            lp.set("client min protocol", "SMB2_02")
            lp.set("client signing", "mandatory")
            cred = credentials.Credentials()
            cred.set_workstation("HICSTEST")
            cred.set_username("nobody")
            cred.set_password(secret)
            cred.set_domain("WORKGROUP")
            cred.set_kerberos_state(credentials.DONT_USE_KERBEROS)
            return smb.Conn("127.0.0.1", "files", lp=lp, creds=cred)

        deadline = time.monotonic() + 20
        while True:
            try:
                conn = connect()
                break
            except NTSTATUSError:
                if time.monotonic() >= deadline:
                    raise
                time.sleep(0.2)
        handle = conn.create(
            "test.txt",
            DesiredAccess=security.SEC_FILE_READ_DATA,
            ShareAccess=0,
            CreateDisposition=smb.FILE_OPEN,
        )
        try:
            connect().loadfile("test.txt")
        except NTSTATUSError as err:
            assert err.args[0] == ntstatus.NT_STATUS_SHARING_VIOLATION
        else:
            raise AssertionError("server did not enforce the exclusive open")
        launch(env, binary, case, port, secret, lambda: conn.close(handle))
    finally:
        docker("rm", "-fv", cid)
        os.environ.pop("FIXTURE_SECRET", None)


def exercise(env, binary, case, protocol):
    if protocol == "smb":
        return samba(env, binary, case)
    uploads = []
    partial = {}
    files = {"test.txt": b"hello\n"}
    commands = []
    legacy = env["LANGUAGE"] == "en"

    class Peer(socketserver.StreamRequestHandler):
        def reply(self, text):
            self.wfile.write((text + "\r\n").encode())

        def handle(self):
            self.reply("220 Ready")
            passive = None
            binary_mode = False
            try:
                for line in self.rfile:
                    op, _, arg = line.decode().rstrip("\r\n").partition(" ")
                    commands.append(op)
                    if op == "USER":
                        self.reply("331 Password")
                    elif op == "PASS":
                        self.reply("230 OK")
                    elif op == "CWD":
                        self.reply("250 OK")
                    elif op == "TYPE":
                        binary_mode = arg == "I"
                        self.reply("200 OK")
                    elif op == "FEAT":
                        self.reply(
                            "500 Unsupported"
                            if legacy
                            else "211-Features\r\n MLST type*;size*;\r\n211 End"
                        )
                    elif op == "EPSV" and legacy:
                        self.reply("502 Unsupported")
                    elif op in ("EPSV", "PASV"):
                        passive = socket.create_server(("127.0.0.1", 0))
                        passive.settimeout(10)
                        port = passive.getsockname()[1]
                        if op == "EPSV":
                            self.reply(
                                f"229 Entering Extended Passive Mode (|||{port}|)"
                            )
                        else:
                            self.reply(
                                f"227 Entering Passive Mode (127,0,0,1,{port // 256},{port % 256})"
                            )
                    elif op == "SIZE":
                        assert binary_mode
                        self.reply(f"213 {len(files[arg])}")
                    elif op in ("LIST", "MLSD", "STOR", "RETR"):
                        self.reply("150 Start")
                        with passive.accept()[0] as data:
                            if op in ("LIST", "MLSD"):
                                data.sendall(b"unknown record\r\n")
                                for name, value in files.items():
                                    record = (
                                        f"type=file;size={len(value)}; {name}"
                                        if op == "MLSD"
                                        else f"-rw-r--r-- 1 ftp ftp {len(value)} Jan 01 2025 {name}"
                                    )
                                    data.sendall((record + "\r\n").encode())
                            elif op == "RETR":
                                assert binary_mode
                                data.sendall(files[arg])
                            else:
                                assert (
                                    binary_mode
                                    and arg not in files
                                    and arg not in partial
                                )
                                uploads.append(arg)
                                if len(uploads) == 1:
                                    partial[arg] = data.makefile("rb").read(2)
                                    return
                                files[arg] = data.makefile("rb").read()
                        passive.close()
                        self.reply("226 Done")
                    else:
                        self.reply("502 Unsupported")
            finally:
                if passive:
                    passive.close()

    with socketserver.ThreadingTCPServer(("127.0.0.1", 0), Peer) as server:
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            launch(env, binary, case, server.server_address[1], secrets.token_hex(10))
        finally:
            server.shutdown()
            thread.join()
            (case / "commands.log").write_text(" ".join(commands))
    assert len(uploads) == 2 and uploads[0] != uploads[1]
    assert partial[uploads[0]] == b"a." and files[uploads[1]] == b"a.txt\x00\xff"
    assert not set(commands).intersection({"REST", "APPE", "PORT", "EPRT"})
    assert ("LIST" if legacy else "MLSD") in commands
    assert "EPSV" in commands and ("PASV" in commands) == legacy
