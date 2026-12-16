#!/usr/bin/env python3
"""USTAR and ZIP64 safety probes using the real command-line entry points."""
import io
import json
import os
from pathlib import Path
import struct
import subprocess
import sys
import tarfile
import tempfile

from fixture_checks import expect_equal, fixture_check

CLI = Path(sys.argv[1]).resolve(strict=True)
PAYLOAD = bytes(range(251)) * 5317


def create(path, entries):
    with tarfile.open(path, 'w', format=tarfile.USTAR_FORMAT) as out:
        for name, kind, value in entries:
            header = tarfile.TarInfo(name)
            header.type = kind
            header.mode = 0o7777
            header.mtime = 1234567890
            if kind == tarfile.REGTYPE:
                header.size = len(value)
            elif kind in (tarfile.LNKTYPE, tarfile.SYMTYPE):
                header.linkname = value
            out.addfile(header, io.BytesIO(value) if header.size else None)


def invoke(*args, expected=0):
    proc = subprocess.run([CLI, *args], env=dict(os.environ, HOME=str(root),
                          XDG_STATE_HOME=str(root / 'state')), capture_output=True,
                          timeout=25, stdin=subprocess.DEVNULL, umask=0o077)
    expect_equal(proc.returncode, expected, case=f"archive {args[0]} status")
    return proc


with tempfile.TemporaryDirectory(prefix="fm-tar-") as work:
    root = Path(work)
    path = root / 'sample.tar'
    base = 'archive://' + str(path) + '!/'
    src = ('./folder/data', tarfile.REGTYPE, PAYLOAD)
    create(path, [('./', tarfile.DIRTYPE, ''), ('empty/', tarfile.DIRTYPE, ''),
                  src, ('alias', tarfile.LNKTYPE, './folder/data')])
    refused = invoke('--op', 'extract', path, root / 'no-secret', '--password', 'dummy', '--json', expected=2)
    fixture_check(not (root / 'no-secret').exists() and b'dummy' not in refused.stderr)
    listing = json.loads(invoke('list', base, '--json').stdout)
    folder = next(row for row in listing if row['name'] == 'folder')
    expect_equal(folder['mtime_display'], '—', case='implicit folder lacks timestamp')
    expect_equal(invoke('read', base+'alias').stdout, PAYLOAD, case='TAR alias read')
    dst = root / 'out'
    invoke('--op', 'extract', path, dst, '--json')
    a, b = dst / 'folder/data', dst / 'alias'
    for item in (a, b):
        expect_equal(item.read_bytes(), PAYLOAD, case='materialized TAR bytes')
        expect_equal(item.stat().st_mode & 0o7777, 0o600, case='private file mode')
        expect_equal(item.stat().st_nlink, 1, case='independent inode')
    fixture_check(a.stat().st_ino, '!=', b.stat().st_ino)
    fixture_check((dst/'empty').is_dir())
    a.write_bytes(b'changed')
    expect_equal(b.read_bytes(), PAYLOAD, case='alias is independent')
    print('PASS USTAR list, read, empty directory, independent hardlink and private modes')
    journal = root/'state/hics-fm/undo.jsonl'
    before = journal.read_bytes()
    marker = root/'outside'
    marker.write_bytes(b'untouched')
    for bad in [('unsafe', kind, '../outside') for kind in
                (tarfile.SYMTYPE, tarfile.FIFOTYPE, tarfile.CHRTYPE, tarfile.BLKTYPE,
                 b's', tarfile.LNKTYPE)] + [('../outside', tarfile.REGTYPE, b'bad'),
                                            ('unknown', tarfile.LNKTYPE, 'absent')]:
        create(path, [src, bad])
        refused = root/'refused'
        proc = invoke('--op', 'extract', path, refused, '--json', expected=3)
        row = json.loads(proc.stdout.splitlines()[-1])
        fixture_check(row['event'] == 'failed' and 'member 2' in row['reason'])
        fixture_check(not os.path.lexists(refused))
        expect_equal(journal.read_bytes(), before, case='no mutation on refusal')
        expect_equal(marker.read_bytes(), b'untouched', case='outside sentinel')
    print('PASS TAR symlink, devices, FIFO, unknown type, escaping and missing link targets')
    create(path, [src])
    path.write_bytes(path.read_bytes()[:1024])
    fixture_check(invoke('list', base, expected=3).stdout, '==', b'')
    for count, limit in ((100001, b'100000'), (1000001, b'1000000')):
        size = count * 46
        with path.open('wb') as out:
            out.write(b'PK\x03\x04')
            out.seek(4+size)
            out.write(struct.pack('<4sQHHIIQQQQ', b'PK\x06\x06', 44, 45, 45, 0, 0, count, count, size, 4))
            out.write(struct.pack('<4sIQI', b'PK\x06\x07', 0, size+4, 1))
            out.write(struct.pack('<4s4H2IH', b'PK\x05\x06', 0, 0, 65535, 65535, 0xffffffff, 0xffffffff, 0))
        result = invoke('list', base, expected=3)
        fixture_check(limit, 'in', result.stderr)
        fixture_check(result.stdout, '==', b'')
    print('PASS truncated TAR and oversized synthetic ZIP64 directory counts')
