"""One request per process. Only standard input carries credentials."""

import json
import secrets
import struct
import sys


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


def change(conn, path, action, security, smb, staged=None):
    from samba import NTSTATUSError

    failures = (NTSTATUSError, OSError, RuntimeError, ValueError, TypeError)
    handle, info, _ = conn.create_ex(
        path,
        DesiredAccess=security.SEC_FILE_READ_ATTRIBUTE | security.SEC_STD_DELETE,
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
        rename_handle(conn, handle, sibling(path, "hics-backup-"), smb)
        try:
            conn.delete_on_close(staged, False)
            rename_handle(conn, staged, path, smb)
        except failures:
            # Never delete an object whose publication may have succeeded.
            try:
                rename_handle(conn, handle, path, smb)
            except failures:
                return "recovery"
            conn.delete_on_close(staged, True)
            raise
        try:
            conn.delete_on_close(handle, True)
        except failures:
            return "recovery"
        return None
    finally:
        conn.close(handle)


def upload(conn, path, length, security, smb, action=None):
    # Exclusive handle, pending deletion until the parent verifies the source.
    handle = conn.create(
        sibling(path, "hics-part-") if action else path,
        DesiredAccess=security.SEC_FILE_WRITE_DATA | security.SEC_STD_DELETE,
        ShareAccess=0,
        CreateDisposition=smb.FILE_CREATE,
        CreateOptions=smb.FILE_NON_DIRECTORY_FILE | smb.FILE_WRITE_THROUGH,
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
        if action:
            return change(conn, path, action, security, smb, handle)
        conn.delete_on_close(handle, False)
    finally:
        conn.close(handle)
    return None


def configure(lp, port):
    lp.set("client smb transports", f"tcp:{port}")
    lp.set("client min protocol", "SMB2_02")
    lp.set("client signing", "mandatory")
    lp.set("client NTLMv2 auth", "yes")
    lp.set("client lanman auth", "no")
    if not lp.get("client NTLMv2 auth") or lp.get("client lanman auth"):
        raise RuntimeError("unsupported SMB authentication policy")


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
        conn = smb.Conn(host, share, lp=lp, creds=creds)
        if isinstance(action, dict) and "replace" in action:
            return upload(conn, path, action["length"], security, smb, action)
        if action == "inspect" or isinstance(action, dict):
            return change(conn, path, action, security, smb)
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
