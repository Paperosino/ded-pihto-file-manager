"""Isolated Samba test. Cut the real writer transport at a specified protocol boundary."""

import os
import runpy
import subprocess
import sys
from pathlib import Path

from smbprotocol.connection import Connection
from smbprotocol.header import Commands

gui = sys.argv[1:4] == ["-I", "-B", "-c"]
if gui:
    marker = Path(os.environ["HICS_SMB_INTERRUPT"])
    mode = "normal" if marker.exists() else "before"
else:
    mode, worker = sys.argv[1:]
send, receive = Connection.send, Connection.receive
opened = {}
events = []
handles = set()


def observe(self, message, *args, **kwargs):
    op = message.COMMAND
    if (
        mode == "crash-before"
        and op == Commands.SMB2_SET_INFO
        and message["file_info_class"].get_value() == 10
    ):
        os._exit(73)
    if op in (
        Commands.SMB2_WRITE,
        Commands.SMB2_FLUSH,
        Commands.SMB2_CLOSE,
        Commands.SMB2_SET_INFO,
    ):
        handles.add(message["file_id"].get_value())
        events.append(op)
        if (
            op == Commands.SMB2_SET_INFO
            and message["file_info_class"].get_value() == 10
            and mode == "before"
        ):
            if gui:
                marker.touch(exist_ok=False)
            self.disconnect(close=False)
            raise OSError("fixture disconnected before publication")
    request = send(self, message, *args, **kwargs)
    opened[id(request)] = message
    return request


def acknowledge(self, request, *args, **kwargs):
    response = receive(self, request, *args, **kwargs)
    packet = opened.pop(id(request), None)
    if packet is not None:
        op = packet.COMMAND
        if (
            mode == "crash-after"
            and op == Commands.SMB2_SET_INFO
            and packet["file_info_class"].get_value() == 10
        ):
            os._exit(73)
        if op == Commands.SMB2_FLUSH:
            events.append("ack")
        if (mode == "flush" and op == Commands.SMB2_FLUSH) or (
            mode in ("after", "edited")
            and op == Commands.SMB2_SET_INFO
            and packet["file_info_class"].get_value() == 10
        ):
            self.disconnect(close=False)
            events.append("cut")
            raise OSError("fixture withheld acknowledgement")
    return response


Connection.send = observe
Connection.receive = acknowledge
if gui:
    # Exercise the actual embedded worker with its original stdin and arguments.
    command = subprocess.check_output(
        ["ps", "-ww", "-p", str(os.getpid()), "-o", "args="]
    )
    if not (os.environ['HICS_PROTOCOL_FIXTURE'].encode() not in command):
        raise AssertionError("SMB os.environ['HICS_PROTOCOL_FIXTURE'].encode() not in command expected true, actual false")
    embedded = Path(os.environ["HICS_SMB_WORKER_SOURCE"])
    if not (embedded.read_text() == sys.argv[4]):
        raise AssertionError('SMB embedded.read_text() == sys.argv[4] expected true, actual false')
    runpy.run_path(str(embedded), run_name="__main__")
    sys.exit(0)
main = runpy.run_path(worker)["run"]
if mode == "edited":
    # Inject a same-length edit after publication, before reconciliation.
    from unittest.mock import patch

    import samba.samba3.libsmb_samba_internal as smb
    from samba.dcerpc import security

    original = main.__globals__["recover"]

    def edit_first(conn, path, *args):
        handle = conn.create(
            path,
            DesiredAccess=security.SEC_FILE_WRITE_DATA,
            CreateDisposition=smb.FILE_OPEN,
            ShareAccess=0,
        )
        try:
            if not (conn.write(handle, b'Z', 0) == 1):
                raise AssertionError("SMB conn.write(handle, b'Z', 0) == 1 expected true, actual false")
        finally:
            conn.close(handle)
        return original(conn, path, *args)

    with patch.dict(main.__globals__, recover=edit_first):
        result = main()
else:
    result = main()
if not (len(handles) == 1):
    raise AssertionError('SMB len(handles) == 1 expected true, actual false')
if not (events.count(Commands.SMB2_FLUSH) == 1):
    raise AssertionError('SMB events.count(Commands.SMB2_FLUSH) == 1 expected true, actual false')
if not (events.index(Commands.SMB2_FLUSH) < events.index('ack')):
    raise AssertionError("SMB events.index(Commands.SMB2_FLUSH) < events.index('ack') expected true, actual false")
if Commands.SMB2_WRITE in events:
    if not (max((i for i, op in enumerate(events) if op == Commands.SMB2_WRITE)) < events.index(Commands.SMB2_FLUSH)):
        raise AssertionError('SMB max((i for i, op in enumerate(events) if op == Commands.SMB2_WRITE)) < events.index(Commands.SMB2_FLUSH) expected true, actual false')
if mode in ("normal", "empty", "short"):
    if not (events.index('ack') < events.index(Commands.SMB2_CLOSE)):
        raise AssertionError("SMB events.index('ack') < events.index(Commands.SMB2_CLOSE) expected true, actual false")
if mode in ("flush", "after", "edited"):
    if not ('cut' in events):
        raise AssertionError("SMB 'cut' in events expected true, actual false")
print(result or "published")
