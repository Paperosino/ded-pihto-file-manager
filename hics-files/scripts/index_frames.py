"""Bounded input for probes of the persistent index process."""
import json
import os
import select
import struct
import time

from fixture_checks import fixture_check


def exact(proc, size):
    buf = bytearray()
    deadline = time.monotonic() + 30
    while len(buf) < size:
        if not select.select([proc.stdout], [], [], max(0, deadline - time.monotonic()))[0]:
            raise TimeoutError('worker did not respond')
        data = os.read(proc.stdout.fileno(), size - len(buf))
        if not data:
            raise RuntimeError(f'unexpected EOF, exit {proc.wait(timeout=2)}')
        buf.extend(data)
    return buf


def receive(proc):
    size, = struct.unpack('<I', exact(proc, 4))
    fixture_check(0 < size <= 64 * 1024**2)
    result = json.loads(exact(proc, size))
    if not result.get('indexed') or result.get('partial'):
        raise RuntimeError(result)
    return result['rows']
