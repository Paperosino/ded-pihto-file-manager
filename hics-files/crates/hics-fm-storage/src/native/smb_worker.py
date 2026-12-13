"""One request per process. Only standard input carries credentials."""

import json
import sys


def upload(conn, path, length, security, smb):
    # Exclusive handle, pending deletion until the parent verifies the source.
    handle = conn.create(
        path,
        DesiredAccess=security.SEC_FILE_WRITE_DATA | security.SEC_STD_DELETE,
        ShareAccess=0,
        CreateDisposition=smb.FILE_CREATE,
        CreateOptions=smb.FILE_NON_DIRECTORY_FILE,
    )
    try:
        conn.delete_on_close(handle, True)
        offset = 0
        while offset < length:
            chunk = sys.stdin.buffer.read(min(65536, length - offset))
            if not chunk:
                return "changed"
            written = conn.write(handle, chunk, offset)
            if written != len(chunk):
                return "changed"
            offset += written
        if sys.stdin.buffer.read(1) != b"!":
            return "changed"
        conn.delete_on_close(handle, False)
    finally:
        conn.close(handle)
    return None


def run():
    from samba import NTSTATUSError, credentials, ntstatus
    from samba.dcerpc import security
    from samba.samba3 import libsmb_samba_internal as smb
    from samba.samba3 import param

    host, port, user, password, share, path, action = json.loads(
        sys.stdin.buffer.readline()
    )
    lp = param.get_context()
    lp.load_default()
    lp.set("client smb transports", f"tcp:{port}")
    lp.set("client min protocol", "SMB2_02")
    lp.set("client signing", "mandatory")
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
        conn = smb.Conn(host, share, lp=lp, creds=creds)
        if action == "folder":
            conn.mkdir(path)
            return None
        if isinstance(action, int):
            return upload(conn, path, action, security, smb)
        if action == "list":
            items = conn.list(path)
            if len(items) > 10000:
                return "limit"
            rows = [
                (entry["name"], bool(entry["attrib"] & smb.FILE_ATTRIBUTE_DIRECTORY))
                for entry in items
                if not entry["attrib"] & smb.FILE_ATTRIBUTE_REPARSE_POINT
            ]
            print(json.dumps(rows))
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
            if action == "preview":
                length = min(length, 65536)
            while offset < length:
                block = conn.read(handle, offset, min(65536, length - offset))
                if not block:
                    return "changed"
                sys.stdout.buffer.write(block)
                offset += len(block)

        finally:
            conn.close(handle)
    except NTSTATUSError as error:
        if conn is None and error.args[0] in (
            ntstatus.NT_STATUS_CONNECTION_DISCONNECTED,
            ntstatus.NT_STATUS_NOT_SUPPORTED,
        ):
            return "unsupported"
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
