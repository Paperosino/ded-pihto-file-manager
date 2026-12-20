"""One request per process. Only standard input carries credentials."""

import fcntl
import hashlib
import json
import os
import re
import secrets
import socket
import stat
import struct
import sys
import time
import uuid
from contextlib import contextmanager
from pathlib import Path


def version(conn, handle, info, smb):
    if info["file_attributes"] & (
        smb.FILE_ATTRIBUTE_REPARSE_POINT | smb.FILE_ATTRIBUTE_DIRECTORY
    ):
        return None
    file_id = conn.qfileinfo(handle, smb.FSCC_FILE_INTERNAL_INFORMATION)
    if len(file_id) != 8 or not any(file_id):
        return None
    return [
        file_id.hex(),
        info["creation_time"],
        info["last_write_time"],
        info["change_time"],
        info["end_of_file"],
    ]


def rename_handle(conn, handle, destination, smb):
    # FILE_RENAME_INFORMATION. ReplaceIfExists is deliberately false.
    name = destination.encode("utf-16-le")
    blob = struct.pack("<B7xQI", 0, 0, len(name)) + name
    conn.sfileinfo(handle, smb.SMB2_0_INFO_FILE, smb.FSCC_FILE_RENAME_INFORMATION, blob)


def sibling(path, prefix):
    folder, separator, _ = path.rpartition("\\")
    return folder + separator + prefix + secrets.token_hex(16)


def file_digest(conn, handle, length):
    digest = hashlib.sha256()
    offset = 0
    while offset < length:
        block = conn.read(handle, offset, min(16384, length - offset))
        if not block:
            raise OSError("short SMB read")
        digest.update(block)
        offset += len(block)
    return digest.hexdigest()


@contextmanager
def journal(scope, folder, create=True):
    """One exclusive lock per remote folder. Never store login material."""
    root = Path(os.environ.get("XDG_STATE_HOME", ""))
    if not root.is_absolute() or ".." in root.parts:
        raise ValueError("explicit state directory required")
    key = hashlib.sha256(json.dumps([*scope, folder]).encode()).hexdigest()
    directory = root / ("hics-files-smb-" + key)
    if create:
        root.mkdir(parents=True, exist_ok=True)
        directory.mkdir(mode=0o700, exist_ok=True)
        parent = os.open(root, os.O_DIRECTORY)
        try:
            os.fsync(parent)
        finally:
            os.close(parent)
    try:
        fd = os.open(directory, os.O_DIRECTORY | os.O_NOFOLLOW)
    except FileNotFoundError:
        if create:
            raise
        yield None
        return
    try:
        st = os.fstat(fd)
        if st.st_uid != os.getuid() or st.st_mode & 0o077:
            raise PermissionError("private journal required")
        fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
        yield fd
    finally:
        os.close(fd)


def record_name(path):
    return hashlib.sha256(path.casefold().encode()).hexdigest() + ".json"


def persist(fd, path, action, receipt):
    # Commit before moving the original. A partial temp file cannot trigger replay.
    data = json.dumps([1, path, action, receipt], sort_keys=True).encode()
    if len(data) > 65536:
        raise ValueError("oversize journal")
    name = record_name(path)
    temp = name + ".tmp"
    try:
        os.unlink(temp, dir_fd=fd)
    except FileNotFoundError:
        pass
    with os.fdopen(
        os.open(temp, os.O_WRONLY | os.O_EXCL | os.O_CREAT, 0o600, dir_fd=fd), "wb"
    ) as stream:
        stream.write(hashlib.sha256(data).hexdigest().encode() + b"\n" + data)
        stream.flush()
        os.fsync(stream.fileno())
    os.link(temp, name, src_dir_fd=fd, dst_dir_fd=fd)
    os.unlink(temp, dir_fd=fd)
    os.fsync(fd)


def forget(fd, name):
    os.unlink(name, dir_fd=fd)
    os.fsync(fd)


def read_record(fd, name, folder):
    with os.fdopen(
        os.open(name, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK, dir_fd=fd), "rb"
    ) as stream:
        st = os.fstat(stream.fileno())
        if (
            not stat.S_ISREG(st.st_mode)
            or st.st_uid != os.getuid()
            or st.st_mode & 0o077
            or st.st_size > 65601
        ):
            raise ValueError("bad journal file")
        checksum, _, data = stream.read(65602).partition(b"\n")
    if hashlib.sha256(data).hexdigest().encode() != checksum:
        raise ValueError("bad checksum")
    schema, path, action, receipt = json.loads(data)
    parent, _, leaf = path.rpartition("\\")
    if (
        schema != 1
        or parent != folder
        or not leaf
        or leaf in (".", "..")
        or record_name(path) != name
    ):
        raise ValueError("wrong journal scope")
    for field, prefix in (("backup", "hics-backup-"), ("stage", "hics-part-")):
        parent, _, leaf = receipt[field].rpartition("\\")
        if parent != folder or not re.fullmatch(prefix + "[0-9a-f]{32}", leaf):
            raise ValueError("wrong recovery path")
    if not all(
        re.fullmatch("[0-9a-f]{64}", receipt[k]) for k in ("digest", "original")
    ):
        raise ValueError("invalid digest")
    if (
        not 0 <= action["length"] < 2**63
        or len(action["replace"]) != 5
        or len(receipt["new"]) != 2
    ):
        raise ValueError("bad receipt")
    return path, action, receipt


def replay(fd, folder, conn, security, smb):
    from samba import NTSTATUSError

    status = ""
    for name in sorted(os.listdir(fd)):
        if not name.endswith(".json"):
            continue
        try:
            path, action, receipt = read_record(fd, name, folder)
            result = recover(conn, path, action, receipt, security, smb)
            if result == "recovery":
                status = "pending"
                continue
            forget(fd, name)
            if status != "pending":
                status = "reconciled"
        except (
            NTSTATUSError,
            OSError,
            RuntimeError,
            ValueError,
            KeyError,
            TypeError,
            AttributeError,
            IndexError,
        ):
            status = "pending"
    return status


def change(
    conn,
    path,
    action,
    security,
    smb,
    staged=None,
    writer=None,
    receipt=None,
    journal_fd=None,
):
    from samba import NTSTATUSError

    failures = (NTSTATUSError, OSError, RuntimeError, ValueError, TypeError)
    handle, info, _ = conn.create_ex(
        path,
        DesiredAccess=security.SEC_FILE_READ_ATTRIBUTE
        | security.SEC_STD_DELETE
        | (security.SEC_FILE_READ_DATA if receipt is not None else 0),
        ShareAccess=0,
        CreateDisposition=smb.FILE_OPEN,
        CreateOptions=smb.FILE_NON_DIRECTORY_FILE | smb.FILE_OPEN_REPARSE_POINT,
    )
    try:
        current = version(conn, handle, info, smb)
        if current is None:
            return "changed"
        if action == "inspect":
            print(json.dumps(current))
            return None
        if staged is None:
            if action.get("delete") != current:
                return "changed"
            conn.delete_on_close(handle, True)
            return None
        if action.get("replace") != current:
            return "changed"
        # Keep the original open under a unique recovery name until publication.
        backup = sibling(path, "hics-backup-")
        if receipt is not None:
            receipt["original"] = file_digest(conn, handle, current[4])
            persist(journal_fd, path, action, dict(receipt, backup=backup))
            receipt["backup"] = backup
        rename_handle(conn, handle, backup, smb)
        stage_conn = writer or conn
        try:
            stage_conn.delete_on_close(staged, False)
            rename_handle(stage_conn, staged, path, smb)
        except failures:
            # Never delete an object whose publication may have succeeded.
            try:
                rename_handle(conn, handle, path, smb)
            except failures:
                return "recovery"
            stage_conn.delete_on_close(staged, True)
            raise
        try:
            conn.delete_on_close(handle, True)
        except failures:
            return "recovery"
        return None
    finally:
        conn.close(handle)


def slow_socket(sock, handshake):
    # Linux tcp_info.tcpi_rtt, in microseconds. smbprotocol negotiates
    # immediately after TCP. Only use its two-exchange estimate as fallback.
    try:
        info = sock.getsockopt(socket.IPPROTO_TCP, socket.TCP_INFO, 72)
        micros, = struct.unpack_from("=I", info, 68)
        if micros:
            return micros > 300000
    except (AttributeError, OSError, struct.error):
        pass
    return handshake > 0.6


def transfer_window(connection, remaining, maximum):
    """smbprotocol debits on send and replenishes on reply, under this lock."""
    with connection.sequence_lock:
        window = connection.sequence_window
        available = window["high"] - window["low"]
    if available <= 0:
        # This worker waits for each acknowledgement. With no pending reply
        # there is no way to earn more credits without exceeding the grant.
        raise ConnectionError("SMB credit window exhausted")
    credits = available if connection.supports_multi_credit else 1
    if maximum <= 0 or remaining <= 0:
        raise ConnectionError("invalid SMB transfer size")
    limit = 16384 if getattr(connection, "hics_slow", False) else 1024 * 1024
    return min(remaining, maximum, credits * 65536, limit)


def write_window(connection, remaining):
    return transfer_window(connection, remaining, connection.max_write_size)


def read_window(connection, remaining):
    return transfer_window(connection, remaining, connection.max_read_size)


def download(login, path, security, smb):
    from samba import ntstatus
    from smbprotocol.exceptions import SMBException, SMBResponseException
    from smbprotocol.open import ImpersonationLevel, Open

    try:
        client = Writer(*login)
        try:
            handle = Open(client.tree, path)
            handle.create(
                ImpersonationLevel.Impersonation,
                security.SEC_FILE_READ_DATA,
                smb.FILE_ATTRIBUTE_NORMAL,
                1,
                smb.FILE_OPEN,
                smb.FILE_NON_DIRECTORY_FILE,
            )
            try:
                length = handle.end_of_file
                sys.stdout.buffer.write(length.to_bytes(8, "big"))
                offset = 0
                while offset < length:
                    limit = read_window(client.connection, length - offset)
                    block = handle.read(offset, limit)
                    if not block or len(block) > limit:
                        return "changed"
                    sys.stdout.buffer.write(block)
                    offset += len(block)
            finally:
                handle.close()
        finally:
            client.connection.disconnect(close=False)
    except SMBResponseException as exc:
        print(f"NTSTATUS={int(exc.status) & 0xffffffff}", file=sys.stderr)
        return {
            ntstatus.NT_STATUS_SHARING_VIOLATION: "locked",
            ntstatus.NT_STATUS_FILE_LOCK_CONFLICT: "locked",
            ntstatus.NT_STATUS_BAD_NETWORK_NAME: "missingFolder",
            ntstatus.NT_STATUS_ACCESS_DENIED: "denied",
            ntstatus.NT_STATUS_LOGON_FAILURE: "signIn",
            ntstatus.NT_STATUS_OBJECT_NAME_NOT_FOUND: "changed",
            ntstatus.NT_STATUS_OBJECT_PATH_NOT_FOUND: "changed",
            ntstatus.NT_STATUS_FILE_IS_A_DIRECTORY: "changed",
            ntstatus.NT_STATUS_END_OF_FILE: "changed",
            ntstatus.NT_STATUS_NOT_SUPPORTED: "unsupported",
        }.get(exc.status, "connection")
    except SMBException:
        return "connection"
    return None


class Writer:
    """A signed SMB2+ session with explicit flush on the writing handle."""

    def __init__(self, host, port, user, password, share):
        from smbprotocol.connection import Connection
        from smbprotocol.session import Session
        from smbprotocol.tree import TreeConnect

        os.environ["LM_COMPAT_LEVEL"] = "5"
        self.connection = Connection(uuid.uuid4(), host, port, require_signing=True)
        started = time.monotonic()
        self.connection.connect(timeout=10)
        self.connection.hics_slow = slow_socket(
            getattr(self.connection.transport, "_sock", None), time.monotonic() - started
        )
        session = Session(
            self.connection,
            user,
            password,
            require_encryption=False,
            auth_protocol="ntlm",
        )
        session.connect()
        self.tree = TreeConnect(session, f"\\\\{host}\\{share}")
        self.tree.connect()

    def exchange(self, handle, request):
        request["file_id"] = handle.file_id
        sent = self.connection.send(
            request, self.tree.session.session_id, self.tree.tree_connect_id
        )
        return self.connection.receive(sent, timeout=24 if self.connection.hics_slow else 12)["data"].get_value()

    def sfileinfo(self, handle, kind, level, blob):
        from smbprotocol.open import SMB2SetInfoRequest, SMB2SetInfoResponse

        request = SMB2SetInfoRequest()
        request["info_type"] = kind
        request["file_info_class"] = level
        request["buffer"] = blob
        SMB2SetInfoResponse().unpack(self.exchange(handle, request))

    def delete_on_close(self, handle, enabled):
        from smbprotocol.file_info import FileDispositionInformation as Disposition

        self.sfileinfo(
            handle, Disposition.INFO_TYPE, Disposition.INFO_CLASS, bytes([enabled])
        )

    def identity(self, handle):
        from smbprotocol.file_info import FileInternalInformation as Internal
        from smbprotocol.open import SMB2QueryInfoRequest, SMB2QueryInfoResponse

        request = SMB2QueryInfoRequest()
        request["info_type"] = Internal.INFO_TYPE
        request["file_info_class"] = Internal.INFO_CLASS
        request["output_buffer_length"] = 8
        response = SMB2QueryInfoResponse()
        response.unpack(self.exchange(handle, request))
        raw = response["buffer"].get_value()
        if len(raw) != 8 or not any(raw):
            raise ValueError("invalid file id")
        from smbprotocol.file_info import FileBasicInformation

        request = SMB2QueryInfoRequest()
        request["info_type"] = FileBasicInformation.INFO_TYPE
        request["file_info_class"] = FileBasicInformation.INFO_CLASS
        request["output_buffer_length"] = 40
        response.unpack(self.exchange(handle, request))
        return [raw.hex(), struct.unpack_from("<Q", response["buffer"].get_value())[0]]


def upload(conn, path, length, security, smb, action, writer, receipt, journal_fd):
    from smbprotocol.open import ImpersonationLevel, Open

    stage = sibling(path, "hics-part-") if action else path
    handle = Open(writer.tree, stage)
    handle.create(
        ImpersonationLevel.Impersonation,
        security.SEC_FILE_WRITE_DATA
        | security.SEC_FILE_READ_ATTRIBUTE
        | security.SEC_STD_DELETE,
        smb.FILE_ATTRIBUTE_NORMAL,
        0,
        smb.FILE_CREATE,
        smb.FILE_NON_DIRECTORY_FILE | smb.FILE_WRITE_THROUGH,
    )
    try:
        digest = hashlib.sha256() if action else None
        try:
            writer.delete_on_close(handle, True)
            offset = 0
            while offset < length:
                chunk = sys.stdin.buffer.read(
                    write_window(writer.connection, length - offset)
                )
                if not chunk or handle.write(chunk, offset) != len(chunk):
                    return "changed"
                if digest is not None:
                    digest.update(chunk)
                offset += len(chunk)
            if sys.stdin.buffer.read(1) != b"!":
                return "changed"
        finally:
            # Even a short input stream is flushed before close. Never publish on error.
            handle.flush()
        if action:
            receipt.update(
                stage=stage, new=writer.identity(handle), digest=digest.hexdigest()
            )
            return change(
                conn, path, action, security, smb, handle, writer, receipt, journal_fd
            )
        writer.delete_on_close(handle, False)
    finally:
        handle.close()
    return None


def recover(conn, path, action, receipt, security, smb):
    """Reconcile only this attempt, without replaying writes or overwriting names."""
    from contextlib import ExitStack

    from samba import NTSTATUSError, ntstatus

    with ExitStack() as stack:

        def inspect(name):
            try:
                h, info, _ = conn.create_ex(
                    name,
                    DesiredAccess=security.SEC_FILE_READ_ATTRIBUTE
                    | security.SEC_FILE_READ_DATA
                    | security.SEC_STD_DELETE,
                    ShareAccess=0,
                    CreateDisposition=smb.FILE_OPEN,
                    CreateOptions=smb.FILE_NON_DIRECTORY_FILE
                    | smb.FILE_OPEN_REPARSE_POINT,
                )
            except NTSTATUSError as err:
                if err.args[0] == ntstatus.NT_STATUS_OBJECT_NAME_NOT_FOUND:
                    return None, None
                raise
            stack.callback(conn.close, h)
            return h, version(conn, h, info, smb)

        def original(v):
            expected = action["replace"]
            # On Unix-origin files Samba can synthesize birth time from mtime
            # after rename. Only allow this exact normalization with the
            # original file ID, write time, length and a full content match.
            return (
                v
                and v[0] == expected[0]
                and v[1] in (expected[1], expected[2])
                and v[2] == expected[2]
                and v[4] == expected[4]
            )

        def matches_payload(handle):
            return file_digest(conn, handle, action["length"]) == receipt["digest"]

        dest, current = inspect(path)
        backup, saved = inspect(receipt["backup"])
        part, partial = inspect(receipt["stage"])
        if backup is not None and (
            not original(saved)
            or file_digest(conn, backup, saved[4]) != receipt["original"]
        ):
            return "recovery"
        if (
            dest is not None
            and current
            and current[:2] == receipt["new"]
            and current[4] == action["length"]
        ):
            if part is not None or not matches_payload(dest):
                return "recovery"
            if backup is not None:
                conn.delete_on_close(backup, True)
            return None
        if dest is None and original(saved):
            rename_handle(conn, backup, path, smb)
        elif (
            not original(current)
            or backup is not None
            or file_digest(conn, dest, current[4]) != receipt["original"]
        ):
            return "recovery"
        if part is not None:
            if (
                not partial
                or partial[:2] != receipt["new"]
                or partial[4] != action["length"]
                or not matches_payload(part)
            ):
                return "recovery"
            conn.delete_on_close(part, True)
        return "restored"


def write_request(conn, path, action, security, smb, login, reconnect, journal_fd=None):
    from samba import NTSTATUSError, ntstatus

    try:
        from smbprotocol.exceptions import SMBException, SMBResponseException
    except ImportError:
        return "writerUnavailable"

    receipt = {}
    replace = isinstance(action, dict)
    length = action["length"] if replace else action
    try:
        client = Writer(*login)
        try:
            result = upload(
                conn,
                path,
                length,
                security,
                smb,
                action if replace else None,
                client,
                receipt,
                journal_fd,
            )
        finally:
            client.connection.disconnect(close=False)
        if result != "recovery":
            return result
    except (SMBException, NTSTATUSError, OSError, RuntimeError, ValueError) as exc:
        if "backup" not in receipt:
            if isinstance(exc, SMBResponseException):
                if exc.status == ntstatus.NT_STATUS_OBJECT_NAME_COLLISION:
                    return "exists"
                if exc.status == ntstatus.NT_STATUS_ACCESS_DENIED:
                    return "denied"
            if isinstance(exc, NTSTATUSError):
                raise
            return "connection"
    for delay in (1, 2, 4, 8, 16):
        time.sleep(delay * (800 + secrets.randbelow(401)) / 1000)
        try:
            return recover(reconnect(), path, action, receipt, security, smb)
        except (NTSTATUSError, OSError, RuntimeError, ValueError):
            continue
    return "recovery"


def configure(lp, port):
    lp.set("client smb transports", f"tcp:{port}")
    lp.set("client min protocol", "SMB2_02")
    lp.set("client signing", "mandatory")
    lp.set("client NTLMv2 auth", "yes")
    lp.set("client lanman auth", "no")
    if not lp.get("client NTLMv2 auth") or lp.get("client lanman auth"):
        raise RuntimeError("unsupported SMB authentication policy")


def run():
    import ctypes

    # exec resets the Linux dump policy. Protect the helper before reading stdin.
    if ctypes.CDLL(None).prctl(4, 0, 0, 0, 0) != 0:
        raise RuntimeError("cannot protect credential memory")

    from samba import NTSTATUSError, credentials, ntstatus
    from samba.dcerpc import security
    from samba.samba3 import libsmb_samba_internal as smb
    from samba.samba3 import param

    host, port, user, password, share, path, action = json.loads(
        sys.stdin.buffer.readline()
    )
    lp = param.get_context()
    lp.load_default()
    configure(lp, port)
    creds = credentials.Credentials()
    creds.set_smb_signing(credentials.SMB_SIGNING_REQUIRED)
    creds.set_workstation("HICS")
    domain, _, account = user.rpartition("\\")
    creds.set_domain(domain or "WORKGROUP")
    creds.set_username(account)
    creds.set_password(password)
    creds.set_kerberos_state(credentials.DONT_USE_KERBEROS)
    conn = None
    try:

        def reconnect():
            started = time.monotonic()
            connection = smb.Conn(host, share, lp=lp, creds=creds)
            # TCP, negotiation, two session setup exchanges, tree connect.
            if time.monotonic() - started > 1.5:
                connection.settimeout(40000)
            return connection

        if action == "download":
            try:
                import smbprotocol.open  # noqa: F401
            except ImportError:
                # Samba-only installations expose no negotiated credit window.
                pass
            else:
                return download((host, port, user, password, share), path, security, smb)
        conn = reconnect()
        scope = (host, port, user, share)
        if isinstance(action, dict) and "replace" in action:
            with journal(scope, path.rpartition("\\")[0]) as fd:
                name = record_name(path)
                if name in os.listdir(fd):
                    return "recovery"
                outcome = write_request(
                    conn,
                    path,
                    action,
                    security,
                    smb,
                    (host, port, user, password, share),
                    reconnect,
                    fd,
                )
                if outcome in (None, "restored"):
                    forget(fd, name)
                return outcome
        if isinstance(action, int):
            return write_request(
                conn,
                path,
                action,
                security,
                smb,
                (host, port, user, password, share),
                reconnect,
            )
        if action == "inspect" or isinstance(action, dict):
            return change(conn, path, action, security, smb)
        if action == "folder":
            conn.mkdir(path)
            return None
        if action == "list":
            try:
                with journal(scope, path, False) as fd:
                    status = (
                        replay(fd, path, conn, security, smb) if fd is not None else ""
                    )
            except OSError:
                status = "pending"
            items = conn.list(path)
            if len(items) > 10000:
                return "limit"
            rows = [
                (entry["name"], bool(entry["attrib"] & smb.FILE_ATTRIBUTE_DIRECTORY))
                for entry in items
                if not entry["attrib"] & smb.FILE_ATTRIBUTE_REPARSE_POINT
            ]
            print(json.dumps([rows, status]))
            return None
        handle, info, _ = conn.create_ex(
            path,
            DesiredAccess=security.SEC_FILE_READ_DATA,
            ShareAccess=1,
            CreateDisposition=smb.FILE_OPEN,
            CreateOptions=smb.FILE_NON_DIRECTORY_FILE,
        )
        try:
            offset = 0
            length = info["end_of_file"]
            if action == "download":
                sys.stdout.buffer.write(length.to_bytes(8, "big"))
            if action == "preview":
                length = min(length, 65536)
            while offset < length:
                block = conn.read(handle, offset, min(16384, length - offset))
                if not block:
                    return "changed"
                sys.stdout.buffer.write(block)
                offset += len(block)

        finally:
            conn.close(handle)
    except NTSTATUSError as error:
        print(f"NTSTATUS={int(error.args[0]) & 0xffffffff}", file=sys.stderr)
        if conn is None and error.args[0] in (
            ntstatus.NT_STATUS_CONNECTION_DISCONNECTED,
            ntstatus.NT_STATUS_NOT_SUPPORTED,
        ):
            return "unsupported"
        if isinstance(action, dict) and error.args[0] in (
            ntstatus.NT_STATUS_OBJECT_NAME_NOT_FOUND,
            ntstatus.NT_STATUS_OBJECT_PATH_NOT_FOUND,
            ntstatus.NT_STATUS_FILE_IS_A_DIRECTORY,
        ):
            return "changed"
        return {
            ntstatus.NT_STATUS_OBJECT_NAME_COLLISION: "exists",
            ntstatus.NT_STATUS_SHARING_VIOLATION: "locked",
            ntstatus.NT_STATUS_FILE_LOCK_CONFLICT: "locked",
            ntstatus.NT_STATUS_ACCESS_DENIED: "denied",
            ntstatus.NT_STATUS_LOGON_FAILURE: "signIn",
            ntstatus.NT_STATUS_BAD_NETWORK_NAME: "missingFolder",
            ntstatus.NT_STATUS_OBJECT_NAME_NOT_FOUND: "missingFolder",
            ntstatus.NT_STATUS_NOT_SUPPORTED: "unsupported",
        }.get(error.args[0], "connection")
    return None


if __name__ == "__main__":
    try:
        result = run()
    except ImportError:
        result = "smbUnavailable"
    except (RuntimeError, ValueError, OSError, TypeError, KeyError, AttributeError):
        result = "connection"
    if result:
        print(result, file=sys.stderr)
        sys.exit(1)
