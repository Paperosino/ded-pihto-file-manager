"""REQ-ARCV-077. Generate on disk, inspect without extracting untrusted paths."""
import io
import os
from pathlib import Path
import subprocess
import tarfile
import tempfile
import zipfile

from rar import rar4, rar5


def run(*args):
    return subprocess.check_output(args, stderr=subprocess.PIPE, env=dict(os.environ, LC_ALL="C.UTF-8"))


def zip_cases():
    with zipfile.ZipFile('many.zip', 'w') as archive:
        for i in range(10_000):
            archive.writestr(str(i), b'x')
    with zipfile.ZipFile('many.zip') as archive:
        assert len(archive.infolist()) == 10_000 and archive.testzip() is None

    with open('big.zip', 'wb') as stream:
        stream.seek(2**32)
        with zipfile.ZipFile(stream, 'w') as archive:
            archive.writestr('tail', b'x')
    with zipfile.ZipFile('big.zip') as archive:
        assert archive.getinfo('tail').header_offset == 2**32
        assert archive.read('tail') == b'x'

    with zipfile.ZipFile('paths.zip', 'w') as archive:
        for name in ('../escape', '/absolute', 'привет'):
            archive.writestr(name, b'x')
        archive.comment = b'PK\x05\x06 and trailing bytes'
    assert run('bsdtar', '-tf', 'paths.zip').splitlines()[:2] == [b'../escape', b'/absolute']
    damaged = Path('paths.zip').read_bytes().split(b'PK\x01\x02')[0]
    assert not zipfile.is_zipfile(io.BytesIO(damaged))

    for codec in ('cp866', 'cp1251', 'utf-8'):
        raw = 'привет'.encode(codec)
        name = codec + '.zip'
        with zipfile.ZipFile(name, 'w') as archive:
            archive.writestr('x' * len(raw), b'x')
        p = Path(name)
        p.write_bytes(p.read_bytes().replace(b'x' * len(raw), raw))
        with zipfile.ZipFile(p, metadata_encoding=codec) as archive:
            assert archive.read('привет') == b'x'

    # Scaled limits isolate each axis while keeping total decompression under 1 MiB.
    for index, (count, size, method) in enumerate(((101, 1, 0), (2, 6000, 0), (1, 9000, 8))):
        name = f'limit-{index}.zip'
        with zipfile.ZipFile(name, 'w', compression=method) as archive:
            for i in range(count):
                archive.writestr(str(i), bytes(size))
        with zipfile.ZipFile(name) as archive:
            rows = archive.infolist()
            flags = [len(rows) > 100, sum(r.file_size for r in rows) > 10000,
                     any(r.file_size > 100 * r.compress_size for r in rows)]
            assert flags.count(True) == 1 and flags[index]
    print('PASS ZIP structure encodings and limits')


def archives():
    Path('item').write_bytes(b'example')
    Path('second').write_bytes(b'another')
    for method, marker in [('AES256', b'AES-256'), ('ZipCrypto', b'ZipCrypto')]:
        name = method + '.zip'
        run('7z', 'a', '-tzip', '-mem=' + method, '-pfixture', name, 'item')
        assert marker in run('7z', 'l', '-slt', name)
        assert run('7z', 'x', '-so', '-pfixture', name, 'item') == b'example'
    run('7z', 'a', '-ms=on', 'solid.7z', 'item', 'second')
    assert b'Solid = +' in run('7z', 'l', '-slt', 'solid.7z')
    run('7z', 't', 'solid.7z')
    for name, make in [('four.rar', rar4), ('five.rar', rar5)]:
        Path(name).write_bytes(make(b'item', b'example'))
        assert run('bsdtar', '-xOf', name, 'item') == b'example'
    for name, mode in [('links.tar', 'w'), ('links.tar.gz', 'w:gz')]:
        with tarfile.open(name, mode) as archive:
            archive.add('item')
            for label, kind in [('sym', tarfile.SYMTYPE), ('hard', tarfile.LNKTYPE),
                                ('char', tarfile.CHRTYPE), ('block', tarfile.BLKTYPE)]:
                row = tarfile.TarInfo(label)
                row.type = kind
                if row.islnk() or row.issym():
                    row.linkname = 'item'
                archive.addfile(row)
        with tarfile.open(name) as archive:
            assert archive.getmember('char').ischr() and archive.getmember('block').isblk()
            for label in ('sym', 'hard'):
                assert archive.extractfile(label).read() == b'example'
    print('PASS encrypted ZIP solid 7z RAR and TAR')


def images():
    src = Path('app')
    src.mkdir()
    (src / 'AppRun').write_bytes(b'#!/bin/sh\nexit 0\n')
    (src / 'AppRun').chmod(0o755)
    (src / 'fixture.desktop').write_text('[Desktop Entry]\nType=Application\nName=Fixture\nExec=AppRun\n')
    run('xorriso', '-as', 'mkisofs', '-R', '-o', 'app.iso', src)
    assert b'AppRun' in run('bsdtar', '-tf', 'app.iso')
    run('mksquashfs', src, 'app.sqfs', '-noappend', '-processors', '1')
    # Type-2 structural test only. Never execute the stub or mount an image.
    Path('stub.c').write_text('int main(void) { return 1; }')
    run('cc', 'stub.c', '-o', 'stub')
    stub = bytearray(Path('stub').read_bytes())
    stub[8:11] = b'AI\x02'
    Path('app.AppImage').write_bytes(stub + Path('app.sqfs').read_bytes())
    for name, offset in [('app.sqfs', 0), ('app.AppImage', len(stub))]:
        assert run('unsquashfs', '-processors', '1', '-offset', str(offset), '-cat',
                   name, 'AppRun') == (src / 'AppRun').read_bytes()
    (src / 'DEBIAN').mkdir()
    (src / 'DEBIAN/control').write_text('Package: fixture\nVersion: 1\nArchitecture: all\n'
                                        'Maintainer: Test <test@example.org>\nDescription: fixture\n')
    run('dpkg-deb', '--build', '--root-owner-group', src, 'test.deb')
    assert b'AppRun' in run('dpkg-deb', '-c', 'test.deb')
    print('PASS ISO SquashFS AppImage and deb')


if __name__ == '__main__':
    if not __debug__:
        raise RuntimeError('Assertions required')
    with tempfile.TemporaryDirectory() as work:
        os.chdir(work)
        zip_cases()
        archives()
        images()
