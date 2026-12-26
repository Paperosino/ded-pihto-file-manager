"""Isolated protocol acceptance. No configured shares, secrets or system mounts."""

from fixture_checks import verify_network_picker
from fixture_checks import fixture_check
import json
import os
import re
import secrets
import socket
import socketserver
import subprocess
import threading
import time


def launch(env, binary, case, port, secret, unlock=None, swap=None):
    env.update(
        HICS_PROTOCOL_PORT=str(port), HICS_PROTOCOL_FIXTURE=secret, HICS_FM_NET_TRACE="1"
    )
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
                fixture_check(not (case / "home/test.txt").exists())
                unlock()
                (case / "frame.released").touch()
                while (
                    not (case / "frame.delete.png").exists() and client.poll() is None
                ):
                    if time.monotonic() > deadline:
                        raise TimeoutError("SMB confirmation")
                    time.sleep(0.025)
                if client.poll() is None:
                    swap()
                    (case / "frame.swapped").touch()
            output, _ = client.communicate(timeout=40)
        finally:
            if client.poll() is None:
                client.kill()
                client.wait()
    fixture_check(secret.encode(), 'not in', output)
    events = [
        json.loads(line) for line in output.splitlines() if line.startswith(b'{"connection":')
    ]
    fixture_check(events)
    from net_metrics import acceptance, samples

    metrics = list(samples(output.splitlines()))
    (case / "metrics.json").write_text(json.dumps(acceptance(metrics), sort_keys=True))
    complete = [v for v in metrics if "net_op_duration_us" in v]
    fixture_check(complete and max(v["net_inflight"] for v in metrics) <= 1)
    assert max(v["net_poll_max_us"] for v in complete) <= 10000, complete
    fixture_check(all(0 <= v["net_list_batches"] <= 10000 for v in complete if "net_list_batches" in v))
    if env.get("HICS_TEST_REFUSAL"):
        fixture_check(any(v.get("net_errors") for v in complete))
        fixture_check(not any("net_list_batches" in v for v in complete))
    else:
        fixture_check(any(v.get("net_list_batches", 0) for v in complete))
        if not env.get("HICS_SMB_RESTART"):
            verify_network_picker(output, case)
            fixture_check(any(v.get("dir") == "in" and v.get("net_bytes", 0) > 0 for v in complete))
    fixture_check(all(v["net_inflight"] == 0 and 0 <= v["net_op_duration_us"] <= 300_000_000
               for v in complete))
    opened = set()
    closed = set()
    for event in events:
        fixture_check(set(event) == {
            "connection", "scheme", "event", "net_connection_active", "lifetime_ms"
        })
        key = event["connection"]
        fixture_check(re.fullmatch("[0-7][0-9A-HJKMNP-TV-Z]{25}", key))
        fixture_check(event["scheme"], 'in', {"smb", "ftp", "ftps"})
        fixture_check(event["lifetime_ms"], '>=', 0)
        if event["event"] == "open":
            fixture_check(key not in opened and event["net_connection_active"] == 1)
            opened.add(key)
        else:
            fixture_check(event["event"] == "close" and event["net_connection_active"] == 0)
            fixture_check(key in opened and key not in closed)
            closed.add(key)
    fixture_check(closed)
    (case / "protocol.log").write_bytes(output)
    assert client.returncode == 0 and b"PASS: protocol transfer" in output, output[
        -1000:
    ]
    fixture_check(b"hics-fm-qml:", 'not in', output)


def docker(*args):
    return subprocess.check_output(["docker", *args], text=True).strip()


def samba(env, binary, case, legacy=False):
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
chown nobody /share
echo "hello" >/share/test.txt
touch -t 202401011200 /share/test.txt
cat >/etc/samba/smb.conf <<'CONF'
[global]
server signing = mandatory
server min protocol = SMB2_02
map to guest = Never
disable netbios = yes
[IPC$]
invalid users = nobody
[files]
path = /share
read only = no
CONF
printf '%s\\n' "$FIXTURE_SECRET" "$FIXTURE_SECRET" | smbpasswd -s -a nobody
exec smbd --foreground --no-process-group""".replace(
            "server min protocol = SMB2_02",
            "server min protocol = NT1\nserver max protocol = NT1"
            if legacy
            else "server min protocol = SMB2_02",
        ),
    )
    try:
        port = int(docker("port", cid, "445").split(":")[-1])

        if legacy:
            deadline = time.monotonic() + 15
            while not docker("exec", cid, "sh", "-c", "pidof smbd || true"):
                if time.monotonic() > deadline:
                    raise TimeoutError("NT1 server")
                time.sleep(0.1)
            fixture_check("server max protocol = NT1" in docker(
                "exec", cid, "cat", "/etc/samba/smb.conf"
            ))
            launch(dict(env, HICS_TEST_REFUSAL="1"), binary, case, port, secret)
            return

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
        enumeration = subprocess.run(
            ["smbclient", "-L", "127.0.0.1", "-p", str(port), "-U", "nobody"],
            input=(secret + "\n").encode(),
            capture_output=True,
            timeout=10,
            check=False,
        )
        fixture_check(enumeration.returncode, '!=', 0)
        fixture_check(b"NT_STATUS_ACCESS_DENIED", 'in', enumeration.stdout + enumeration.stderr)
        # Check the same worker with a stale listing and interrupted input.
        import json
        from pathlib import Path

        worker = (
            Path(__file__).parents[1]
            / "crates/hics-fm-storage/src/native/smb_worker.py"
        )

        import runpy

        policy = param.get_context()
        policy.load_default()
        runpy.run_path(str(worker))["configure"](policy, port)
        fixture_check(policy.get("client min protocol"), '==', "SMB2_02")
        fixture_check(policy.get("client NTLMv2 auth") and not policy.get("client lanman auth"))
        fixture_check(policy.get("client signing"), 'in', {"required", "mandatory"})

        def send(name, size, content, mode=None):
            header = json.dumps(
                ["127.0.0.1", port, "nobody", secret, "files", name, size]
            )
            completed = subprocess.run(
                [
                    os.environ.get("HICS_SMB_PYTHON", "/usr/bin/python3"),
                    "-I",
                    "-B",
                    *(
                        [Path(__file__).with_name("smb-interrupt.py"), mode]
                        if mode
                        else []
                    ),
                    worker,
                ],
                env=dict(os.environ, XDG_STATE_HOME=env["XDG_STATE_HOME"]),
                check=False,
                input=header.encode() + b"\n" + content,
                capture_output=True,
                timeout=55,
            )
            fixture_check(secret.encode(), 'not in', completed.stdout + completed.stderr)
            return completed

        def crash(name, mode):
            token = json.loads(send(name, "inspect", b"").stdout)
            result = send(name, {"replace": token, "length": 4}, b"data!", mode)
            assert result.returncode == 73, result.stderr[-300:]
            records = list(Path(env["XDG_STATE_HOME"]).glob("hics-files-smb-*/*.json"))
            fixture_check(len(records) == 1 and secret.encode() not in records[0].read_bytes())
            fixture_check(records[0].stat().st_mode & 0o077, '==', 0)
            return records[0]

        # A full app launch must recover the operation of an already dead worker.
        record = crash("test.txt", "crash-before")
        launch(dict(env, HICS_SMB_RESTART="1"), binary, case, port, secret)
        fixture_check((case / "frame.restart.png").exists())
        fixture_check(conn.loadfile("test.txt") == b"hello\n" and not record.exists())
        fixture_check(json.loads(send("", "list", b"").stdout)[1], '==', "")

        payload = bytes(range(256)) * 8193 + b"tail"
        sent = send("credit-window", len(payload), payload + b"!")
        assert sent.returncode == 0, sent.stderr[-300:]
        fixture_check(conn.loadfile("credit-window"), '==', payload)
        received = send("credit-window", "download", b"")
        assert received.returncode == 0, received.stderr[-300:]
        fixture_check(received.stdout, '==', len(payload).to_bytes(8, "big") + payload)
        conn.unlink("credit-window")

        conn.savefile("restart", b"first")
        record = crash("restart", "crash-after")
        fixture_check(json.loads(send("", "list", b"").stdout)[1], '==', "reconciled")
        fixture_check(conn.loadfile("restart") == b"data" and not record.exists())
        record = crash("restart", "crash-before")
        saved = record.read_bytes()
        record.write_bytes(saved[:-2])
        fixture_check(json.loads(send("", "list", b"").stdout)[1], '==', "pending")
        fixture_check(record.exists())
        record.write_bytes(saved)
        conn.savefile("restart", b"other")
        fixture_check(json.loads(send("", "list", b"").stdout)[1], '==', "pending")
        fixture_check(conn.loadfile("restart") == b"other" and record.exists())
        conn.unlink("restart")
        fixture_check(json.loads(send("", "list", b"").stdout)[1], '==', "reconciled")
        fixture_check(conn.loadfile("restart") == b"data" and not record.exists())
        conn.unlink("restart")
        fixture_check([e["name"] for e in conn.list("")], '==', ["test.txt"])

        handle = conn.create(
            "test.txt",
            DesiredAccess=security.SEC_FILE_READ_DATA,
            ShareAccess=0,
            CreateDisposition=smb.FILE_OPEN,
        )
        try:
            connect().loadfile("test.txt")
        except NTSTATUSError as err:
            fixture_check(err.args[0], '==', ntstatus.NT_STATUS_SHARING_VIOLATION)
        else:
            raise AssertionError("server did not enforce the exclusive open")

        def swap():
            fixture_check(conn.loadfile("test.txt"), '==', b"a.txt\x00\xff")
            conn.rename("test.txt", "folder\\previous")
            conn.savefile("test.txt", b"changed")

        if env["LANGUAGE"] == "en":
            from pathlib import Path

            python = os.environ.get("HICS_SMB_PYTHON", "/usr/bin/python3")
            launcher = case / "smb-probe"
            launcher.write_text(
                f"#!{python} -I\n"
                + Path(__file__).with_name("smb-interrupt.py").read_text()
            )
            launcher.chmod(0o700)
            env.update(
                HICS_SMB_WORKER_SOURCE=str(
                    Path(__file__).resolve().parents[1]
                    / "crates/hics-fm-storage/src/native/smb_worker.py"
                ),
                HICS_SMB_PYTHON=str(launcher),
                HICS_SMB_INTERRUPT=str(case / "cut"),
            )
        launch(env, binary, case, port, secret, lambda: conn.close(handle), swap)
        if env["LANGUAGE"] == "en":
            fixture_check((case / "cut").exists() and (case / "frame.restored.png").exists())
        fixture_check((case / "frame.stale.png").exists())
        fixture_check({entry["name"] for entry in conn.list("")} == {
            "a.txt",
            "folder",
        })
        fixture_check(conn.loadfile("a.txt"), '==', b"a.txt\x00\xff")
        fixture_check(conn.chkpath("folder"))
        for mode, result in (
            ("normal", "published"),
            ("empty", "published"),
            ("short", "changed"),
            ("flush", "connection"),
            ("before", "restored"),
            ("after", "published"),
        ):
            name = "check-" + mode
            conn.savefile(name, b"initial")
            token = json.loads(send(name, "inspect", b"").stdout)
            body = b"" if mode == "empty" else bytes(range(256)) * 600
            outcome = send(
                name,
                {"replace": token, "length": len(body)},
                body[:-1] if mode == "short" else body + b"!",
                mode,
            )
            fixture_check(secret.encode(), 'not in', outcome.stdout + outcome.stderr)
            assert (
                outcome.returncode == 0 and outcome.stdout.strip() == result.encode()
            ), (mode, outcome.stdout, outcome.stderr[-400:])
            fixture_check(conn.loadfile(name) == (
                body if result == "published" else b"initial"
            ))
            conn.unlink(name)
            fixture_check({e["name"] for e in conn.list("")}, '==', {"folder", "a.txt"})
        conn.savefile("modified", b"original")
        previous = json.loads(send("modified", "inspect", b"").stdout)
        edited = send(
            "modified", {"replace": previous, "length": 4}, b"data!", "edited"
        )
        assert edited.returncode == 0 and edited.stdout.strip() == b"recovery", (
            edited.stderr[-500:]
        )
        fixture_check(conn.loadfile("modified"), '==', b"Zata")
        backups = [
            entry["name"]
            for entry in conn.list("")
            if entry["name"].startswith("hics-backup-")
        ]
        fixture_check(len(backups) == 1 and conn.loadfile(backups[0]) == b"original")
        conn.unlink(backups[0])
        conn.unlink("modified")
        version = json.loads(send("a.txt", "inspect", b"").stdout)
        attempt = {"replace": version, "length": 4}
        fixture_check(send("a.txt", attempt, b"bad").stderr.strip().endswith(b"changed"))
        fixture_check(send("a.txt", attempt, b"data").stderr.strip().endswith(b"changed"))
        fixture_check(conn.loadfile("a.txt"), '==', b"a.txt\x00\xff")
        held = conn.create(
            "a.txt",
            DesiredAccess=security.SEC_FILE_READ_DATA,
            ShareAccess=0,
            CreateDisposition=smb.FILE_OPEN,
        )
        try:
            fixture_check(send("a.txt", attempt, b"data!").stderr.strip().endswith(b"locked"))
            fixture_check((
                send("a.txt", {"delete": version}, b"")
                .stderr.strip()
                .endswith(b"locked")
            ))
        finally:
            conn.close(held)
        fixture_check({entry["name"] for entry in conn.list("")} == {
            "a.txt",
            "folder",
        })
        fixture_check(send("folder", "inspect", b"").returncode, '!=', 0)
        nested = "folder\\nested"
        conn.savefile(nested, b"initial")
        token = json.loads(send(nested, "inspect", b"").stdout)
        handle = conn.create(
            nested,
            DesiredAccess=security.SEC_FILE_WRITE_DATA,
            CreateDisposition=smb.FILE_OPEN,
            ShareAccess=0,
        )
        try:
            fixture_check(conn.write(handle, b"changed", 0), '==', 7)
        finally:
            conn.close(handle)
        fresh = json.loads(send(nested, "inspect", b"").stdout)
        fixture_check(fresh[0] == token[0] and fresh[-1] == token[-1] and fresh != token)
        fixture_check((
            send(nested, {"replace": token, "length": 4}, b"data!")
            .stderr.strip()
            .endswith(b"changed")
        ))
        fixture_check(send(nested, {"delete": token}, b"").stderr.strip().endswith(b"changed"))
        fixture_check(conn.loadfile(nested), '==', b"changed")
        fixture_check(send(nested, {"replace": fresh, "length": 0}, b"!").returncode, '==', 0)
        fixture_check(conn.loadfile(nested), '==', b"")
        fresh = json.loads(send(nested, "inspect", b"").stdout)
        fixture_check(send(nested, {"delete": fresh}, b"").returncode, '==', 0)
        fixture_check({e["name"] for e in conn.list("folder")}, '==', {"previous"})
        fixture_check(send("a.txt", 3, b"bad!").stderr.strip().endswith(b"exists"))
        fixture_check(send("A.txt", 3, b"bad!").stderr.strip().endswith(b"exists"))
        fixture_check(conn.loadfile("a.txt"), '==', b"a.txt\x00\xff")
        fixture_check(send("partial", 4096, b"short").stderr.strip().endswith(b"changed"))
        fixture_check(all(entry["name"] != "partial" for entry in conn.list("")))
        content = bytes(range(256)) * 1025
        fixture_check(send("large", len(content), content + b"!", "normal").returncode, '==', 0)
        fixture_check(conn.loadfile("large"), '==', content)
        fixture_check(send("empty", 0, b"!", "empty").returncode, '==', 0)
        fixture_check(conn.loadfile("empty"), '==', b"")
        fixture_check(conn.loadfile("folder\\previous"), '==', b"a.txt\x00\xff")
        check_publication(
            conn, connect, send, runpy.run_path(str(worker)), security, smb
        )
        if os.getenv("HICS_NET_BENCH") == "1":
            conn.mkdir("budget")
            for i in range(1000):
                conn.savefile(f"budget\\file-{i:04}.txt", b"x" * (65536 if not i else 1))
            budget = binary.parent / "examples/network_budget"
            if os.getenv("HICS_BENCH_RELEASE") == "1":
                budget = binary.parent.parent / "release/examples/network_budget"
            subprocess.run(
                [budget, "smb"],
                env=dict(env, HICS_BENCH_PORT=str(port), HICS_BENCH_SECRET=secret),
                check=True,
                timeout=120,
            )
    finally:
        docker("rm", "-fv", cid)
        os.environ.pop("FIXTURE_SECRET", None)


def check_publication(conn, connect, send, worker, security, smb):
    """Interpose only the second rename. All file operations use the real share."""
    import json

    for race in (False, True):
        path = "folder\\target" if not race else "folder\\collision"
        conn.savefile(path, b"original")
        token = json.loads(send(path, "inspect", b"").stdout)
        stage = conn.create(
            "folder\\stage",
            DesiredAccess=security.SEC_FILE_WRITE_DATA | security.SEC_STD_DELETE,
            ShareAccess=0,
            CreateDisposition=smb.FILE_CREATE,
            CreateOptions=smb.FILE_NON_DIRECTORY_FILE,
        )
        conn.write(stage, b"new", 0)
        conn.delete_on_close(stage, True)

        class Interpose:
            count = 0

            def __getattr__(self, key):
                return getattr(conn, key)

            def sfileinfo(self, *args, race=race, path=path):
                self.count += 1
                if self.count == 2:
                    if race:
                        connect().savefile(path, b"other")
                    else:
                        raise OSError("publication interrupted")
                return conn.sfileinfo(*args)

        try:
            try:
                result = worker["change"](
                    Interpose(), path, {"replace": token}, security, smb, stage
                )
            except OSError as exc:
                fixture_check(not race and str(exc) == "publication interrupted")
            else:
                fixture_check(race and result == "recovery")
        finally:
            conn.close(stage)
        names = [e["name"] for e in conn.list("folder")]
        backups = [n for n in names if n.startswith("hics-backup-")]
        if race:
            fixture_check(len(backups), '==', 1)
            fixture_check(conn.loadfile("folder\\" + backups[0]), '==', b"original")
            fixture_check(conn.loadfile(path), '==', b"other")
        else:
            fixture_check(conn.loadfile(path), '==', b"original")
            fixture_check(not backups and "stage" not in names)


def self_signed(case, env, tls, ip="127.0.0.1"):
    import hashlib
    import ssl

    key = case / "self.key"
    cert = case / "self.crt"
    subprocess.run(
        [
            "openssl",
            "req",
            "-x509",
            "-newkey",
            "rsa:2048",
            "-noenc",
            "-days",
            "1",
            "-subj",
            "/CN=localhost",
            "-addext",
            f"subjectAltName=IP:{ip}",
            "-addext",
            "basicConstraints=critical,CA:FALSE",
            "-addext",
            "extendedKeyUsage=serverAuth",
            "-keyout",
            key,
            "-out",
            cert,
        ],
        env=env,
        check=True,
        capture_output=True,
        timeout=12,
    )
    tls.load_cert_chain(cert, key)
    key.unlink()
    der = ssl.PEM_cert_to_DER_cert(cert.read_text())
    env["HICS_TEST_DIGEST"] = hashlib.sha256(der).hexdigest().upper()


def exercise(env, binary, case, protocol, *, benchmark=False):
    if protocol == "smb":
        samba(env.copy(), binary, case, legacy=True)
        return samba(env, binary, case)
    tls = None
    if protocol in ("ftps", "gvfs-ftps", "gvfs-ftpis"):
        import ssl

        from dav_fixture import check_tls, test_tls

        tls, ca = test_tls(env, case)
        env.update(HICS_TEST_FTPS="1", HICS_FM_TEST_FLOW="ftp")
    gvfs = protocol in ("gvfs-ftp", "gvfs-ftps", "gvfs-ftpis")
    protected_lists = []
    uploads = []
    partial = {}
    files = {"test.txt": b"hello\n"}
    if benchmark:
        fixture_check(protocol, '==', "ftp")
        files = {f"file-{i:04}.txt": b"x" * (65536 if not i else 1) for i in range(1000)}
    commands = []
    legacy = env["LANGUAGE"] == "en"

    implicit = protocol == "gvfs-ftpis" or (tls and legacy and not gvfs)
    if implicit:
        env["HICS_TEST_IMPLICIT"] = "1"

    class Peer(socketserver.StreamRequestHandler):
        def reply(self, text):
            self.wfile.write((text + "\r\n").encode())

        def handle(self):
            if implicit:
                try:
                    self.connection = tls.wrap_socket(self.connection, server_side=True)
                except ssl.SSLError:
                    return
                self.rfile = self.connection.makefile("rb")
                self.wfile = self.connection.makefile("wb", buffering=0)
            self.reply("220 Ready")
            self.commands()

        def commands(self):
            passive = None
            binary_mode = False
            cwd = "/"
            try:
                for line in self.rfile:
                    op, _, arg = line.decode().rstrip("\r\n").partition(" ")
                    commands.append(op)
                    if tls and op == "AUTH":
                        fixture_check(arg, '==', "TLS")
                        self.reply("234 Ready")
                        try:
                            self.connection = tls.wrap_socket(
                                self.connection, server_side=True
                            )
                        except ssl.SSLError:
                            return
                        self.rfile = self.connection.makefile("rb")
                        self.wfile = self.connection.makefile("wb", buffering=0)
                        return self.commands()
                    if tls:
                        fixture_check(isinstance(self.connection, ssl.SSLSocket))
                        check_tls(self.connection, env)
                    if op in ("PBSZ", "PROT"):
                        fixture_check(arg, '==', "0" if op == "PBSZ" else "P")
                        self.reply("200 OK")
                    elif op == "USER":
                        self.reply("331 Password")
                    elif op == "PASS":
                        self.reply("230 OK")
                    elif gvfs and op == "PWD":
                        self.reply(f'257 "{cwd}"')
                    elif gvfs and op == "SYST":
                        self.reply("215 UNIX Type: L8")
                    elif op == "CWD":
                        cwd = arg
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
                        fixture_check(binary_mode)
                        self.reply(f"213 {len(files[arg])}")
                    elif op in ("LIST", "MLSD", "STOR", "RETR"):
                        self.reply("150 Start")
                        stream = passive.accept()[0]
                        with (
                            tls.wrap_socket(stream, server_side=True) if tls else stream
                        ) as data:
                            if tls:
                                check_tls(data, env)
                            if gvfs and op == "LIST":
                                if tls:
                                    protected_lists.append(data.version())
                                record = ("-rw-r--r-- 1 ftp ftp 6 Jan 01 2025 read me.txt"
                                          if "docs" in (cwd.strip("/"), arg.strip("/"))
                                          else "drwxr-xr-x 1 ftp ftp 0 Jan 01 2025 docs")
                                data.sendall((record + "\r\n").encode())
                            elif op in ("LIST", "MLSD"):
                                data.sendall(b"unknown record\r\n")
                                for name, value in files.items():
                                    record = (
                                        f"type=file;size={len(value)}; {name}"
                                        if op == "MLSD"
                                        else f"-rw-r--r-- 1 ftp ftp {len(value)} Jan 01 2025 {name}"
                                    )
                                    data.sendall((record + "\r\n").encode())
                            elif op == "RETR":
                                fixture_check(binary_mode)
                                data.sendall(files[arg])
                            else:
                                fixture_check((
                                    binary_mode
                                    and arg not in files
                                    and arg not in partial
                                ))
                                uploads.append(arg)
                                if len(uploads) == 1 and not benchmark:
                                    partial[arg] = data.makefile("rb").read(2)
                                    return
                                files[arg] = data.makefile("rb").read(100000001)
                            if tls:
                                try:
                                    data.unwrap().close()
                                except OSError:
                                    pass
                        passive.close()
                        self.reply("226 Done")
                    else:
                        self.reply("502 Unsupported")
            finally:
                if passive:
                    passive.close()

    errors = []

    class Server(socketserver.ThreadingTCPServer):
        def handle_error(self, request, client_address):
            if gvfs:
                errors.append("GVfs transport handler failed")
            else:
                super().handle_error(request, client_address)

    with Server(("127.0.0.1", 990 if gvfs and implicit else 0), Peer) as server:
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            if gvfs:
                from gvfs_fixture import ftp_picker
                ftp_picker(env, binary, case, server.server_address[1], ca if tls else None, implicit=implicit)
                fixture_check(commands.count("LIST") >= 2)
                fixture_check(not set(commands).intersection({"STOR", "DELE", "PORT", "EPRT"}))
                if tls:
                    if implicit:
                        fixture_check("AUTH", "not in", commands)
                        fixture_check("USER", "in", commands)
                        print("PASS implicit TLS before greeting on 990")
                    else:
                        fixture_check(commands.index("AUTH") < commands.index("USER"))
                    fixture_check(commands.index("PROT") < commands.index("LIST"))
                    fixture_check(len(protected_lists), "==", commands.count("LIST"))
                    print("PASS encrypted GVfs listings", protected_lists)
                return
            if benchmark:
                subprocess.run(
                    [binary, "ftp"],
                    env=dict(env, HICS_BENCH_PORT=str(server.server_address[1])),
                    check=True,
                    timeout=120,
                )
                fixture_check(len(uploads) == 1 and len(files[uploads[0]]) == 100000000)
                return
            if tls:
                launch(
                    dict(env, HICS_TEST_REFUSAL="1"),
                    binary,
                    case,
                    server.server_address[1],
                    secrets.token_hex(10),
                )
                fixture_check(commands, '==', [] if implicit else ["AUTH"])
                if legacy:
                    self_signed(case, env.copy(), tls, "127.0.0.2")
                    launch(
                        dict(env, HICS_TEST_REFUSAL="1"),
                        binary,
                        case,
                        server.server_address[1],
                        secrets.token_hex(10),
                    )
                    fixture_check(not commands)
                    self_signed(case, env, tls)
                else:
                    env["SSL_CERT_FILE"] = str(ca)
                    # Same trusted server, but only a non-AEAD TLS 1.2 suite.
                    tls.set_ciphers("ECDHE-RSA-AES128-SHA256")
                    launch(
                        dict(env, HICS_TEST_REFUSAL="1"),
                        binary,
                        case,
                        server.server_address[1],
                        secrets.token_hex(10),
                    )
                    fixture_check(commands, '==', ["AUTH", "AUTH"])
                    tls.set_ciphers("ECDHE-RSA-AES128-GCM-SHA256")
            launch(env, binary, case, server.server_address[1], secrets.token_hex(10))
        finally:
            server.shutdown()
            thread.join()
            # Joining the accept loop is not enough. A client handler may
            # still report a failed transport assertion after a retry.
            if gvfs:
                server.server_close()
            (case / "commands.log").write_text(" ".join(commands))
            if gvfs and errors:
                raise AssertionError(f"{len(errors)} GVfs transport handler failures")
    if tls:
        fixture_check(commands.count("AUTH"), '==', 0 if implicit else commands.count("USER") + 2)
        for i, command in enumerate(commands):
            if command == "USER":
                fixture_check(commands[i - 2 : i], '==', ["PBSZ", "PROT"])
    fixture_check(len(uploads) == 2 and uploads[0] != uploads[1])
    fixture_check(partial[uploads[0]] == b"a." and files[uploads[1]] == b"a.txt\x00\xff")
    fixture_check(not set(commands).intersection({"REST", "APPE", "PORT", "EPRT"}))
    fixture_check("LIST" if legacy else "MLSD", 'in', commands)
    fixture_check("EPSV" in commands and ("PASV" in commands) == legacy)
