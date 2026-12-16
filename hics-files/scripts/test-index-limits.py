"""Probe the shipped index worker in a private disk-backed HOME."""
from fixture_checks import fixture_check
import json
import os
from pathlib import Path
import resource
import select
import struct
import subprocess
import sys
import tempfile
import time

base = Path('/var/tmp/dpfm')
if subprocess.check_output(['findmnt', '-n', '-o', 'FSTYPE', '-T', base], text=True).strip() in ('tmpfs', 'ramfs', ''):
    sys.exit('disk-backed directory required')
command = [sys.argv[1], '--hics-index-worker']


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
    assert result.get('indexed') and not result.get('partial'), result
    return result['rows']


def probe(request, mib):
    data = json.dumps(request).encode()
    budget = mib * 1024**2
    with subprocess.Popen(command, env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                          preexec_fn=lambda: resource.setrlimit(resource.RLIMIT_DATA, (budget, budget))) as proc:
        try:
            proc.stdin.write(struct.pack('<I', len(data)) + data)
            proc.stdin.flush()
            if request:
                fixture_check(len(receive(proc)), '==', 1)
                (home / 'needle2.txt').touch()
                fixture_check(len(receive(proc)), '==', 2)
            deadline = time.monotonic() + 5
            while True:
                limits = Path(f'/proc/{proc.pid}/limits').read_text().splitlines()
                values = next(line.split()[3:5] for line in limits if line.startswith('Max data size'))
                core = next(line.split()[4:6] for line in limits if line.startswith('Max core file size'))
                if values == [str(min(budget, 96 * 1024**2))] * 2 and core == ['0', '0']:
                    break
                if time.monotonic() > deadline:
                    raise RuntimeError((values, core))
                time.sleep(.02)
            print(request is None, values, [s for s in Path(f'/proc/{proc.pid}/status').read_text().splitlines()
                                            if s.startswith(('VmHWM:', 'VmData:'))])
            proc.stdin.close()
            fixture_check(proc.wait(timeout=5), '==', 0)
        finally:
            if proc.poll() is None:
                proc.kill()


with tempfile.TemporaryDirectory(dir=base) as tmp:
    root = Path(tmp)
    home = root / 'home'
    home.mkdir(mode=0o700)
    (home / 'needle.txt').touch()
    config = root / 'config/hics-fm'
    config.mkdir(parents=True)
    (config / 'config.toml').write_text('version = 1\n[search.index]\nenabled = true\n')
    env = dict(os.environ, HOME=str(home), XDG_CACHE_HOME=str(root / 'cache'),
               XDG_CONFIG_HOME=str(root / 'config'), XDG_DATA_HOME=str(root / 'data'),
               MALLOC_ARENA_MAX='1', RAYON_NUM_THREADS='2')
    probe([home.as_uri(), 'needle', False], 128)
    probe(None, 80)
    for packet in (struct.pack('<I', 262145), b'\x08\0\0\0bad'):
        fixture_check(subprocess.run(command, input=packet, env=env, timeout=5).returncode, '==', 1)
