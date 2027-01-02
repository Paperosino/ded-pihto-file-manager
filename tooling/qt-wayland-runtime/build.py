#!/usr/bin/env python3
"""Build the versioned HICS Qt platform extension into a private directory only."""
import argparse
import io
import os
import tempfile
import hashlib
import json
from pathlib import Path
import subprocess
import shutil
import re
import tarfile
import urllib.request

SOURCES = {
    '6.12.0': ('025bdad181de241e81bf853c8a2d7bf3d19261a9',
               '5045b90abc04c9403aedb2e44e1c696bf047930a6a6ca49d7242a0c139453978'),
    '6.12.1': ('5af1a37e31a869cd6eb8a73d82e2c71a450e6634',
               '825489f6b597b5e7f160a2d1007992c2874c8cfc31ade7bd4b1cbe96ca950f93'),
}
PATCH = Path(__file__).resolve().with_name('qtbase-6.12.0-hics-clipboard-v2.patch')

def run(*args, **kwargs):
    subprocess.run(list(map(str, args)), check=True, **kwargs)

def require_disk_path(path):
    """Validate existing ancestry before creating anything at this path."""
    original = Path(path).absolute()
    resolved = original.resolve()
    for candidate in (original, resolved):
        if candidate == Path('/tmp') or Path('/tmp') in candidate.parents:
            raise ValueError(f'/tmp is forbidden even for small temporary files: {path}')
    parent = resolved
    while not parent.exists():
        parent = parent.parent
    try:
        filesystem = subprocess.check_output(
            ['findmnt', '-n', '-o', 'FSTYPE', '-T', str(parent)], text=True).strip()
    except (OSError, subprocess.CalledProcessError) as error:
        raise ValueError(f'Cannot verify disk filesystem for {path}: {error}') from error
    if not filesystem or filesystem in ('tmpfs', 'ramfs'):
        raise ValueError(f'Path must reside on verified disk, not {filesystem or "unknown filesystem"}: {path}')
    return resolved


def atomic_publish(destination, source, mode=0o644):
    """Replace a staged file without truncating a currently mapped inode."""
    destination = Path(destination)
    descriptor, temporary = tempfile.mkstemp(prefix=f'.{destination.name}.', dir=destination.parent)
    try:
        with os.fdopen(descriptor, 'wb') as output:
            shutil.copyfileobj(source, output)
            os.fchmod(output.fileno(), mode)
            output.flush()
            os.fsync(output.fileno())
        os.replace(temporary, destination)
    finally:
        Path(temporary).unlink(missing_ok=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--work', type=Path, required=True)
    parser.add_argument('--source-archive', type=Path, help='reuse a checksum-verified Qt source archive')
    parser.add_argument('--jobs', type=int, default=2)
    args = parser.parse_args()
    try:
        work = require_disk_path(args.work)
        for child in ('source', 'build', 'runtime'):
            require_disk_path(work / child)
        temporary_directory = require_disk_path(os.environ.get('TMPDIR', '/var/tmp/dpfm/tmp'))
        archive = require_disk_path(args.source_archive if args.source_archive else work / 'qtbase.tar.gz')
        require_disk_path(archive.with_suffix('.download'))
    except ValueError as error:
        parser.error(str(error))
    if args.jobs < 1 or args.jobs > 8:
        parser.error('--jobs must be between 1 and 8')
    if work == Path('/') or work == Path('/usr') or str(work).startswith('/usr/'):
        parser.error('work must be a private, writable directory outside /usr')
    installed = subprocess.check_output(['pkg-config', '--modversion', 'Qt6Gui'], text=True).strip()
    if installed not in SOURCES:
        parser.error(f'no pinned QtBase source for host Qt {installed}')
    commit, archive_hash = SOURCES[installed]
    work.mkdir(parents=True, exist_ok=True)
    temporary_directory.mkdir(parents=True, exist_ok=True)
    os.environ['TMPDIR'] = str(temporary_directory)
    source, build, runtime = (work / name for name in ('source', 'build', 'runtime'))
    if not archive.exists():
        if args.source_archive:
            parser.error('--source-archive does not exist')
        temporary = archive.with_suffix('.download')
        urllib.request.urlretrieve(f'https://codeload.github.com/qt/qtbase/tar.gz/{commit}', temporary)
        temporary.rename(archive)
    if hashlib.sha256(archive.read_bytes()).hexdigest() != archive_hash:
        raise SystemExit('Refusing Qt archive with unexpected SHA256')
    revision = work / 'qtbase.commit'
    if source.exists() and (not revision.is_file() or revision.read_text().strip() != commit):
        parser.error('source revision differs or is unknown, use a fresh --work directory')
    if not source.exists():
        source.mkdir()
        # Verified upstream archive; strip its one top-level directory explicitly.
        with tarfile.open(archive, 'r:gz') as package:
            for member in package.getmembers():
                pieces = Path(member.name).parts
                if len(pieces) < 2:
                    continue
                member.name = str(Path(*pieces[1:]))
                package.extract(member, source, filter='data')
        revision.write_text(commit + '\n')
    patch_hash = hashlib.sha256(PATCH.read_bytes()).hexdigest()
    marker = work / 'patch.sha256'
    if not marker.exists():
        run('git', '-C', source, 'apply', '--check', PATCH)
        run('git', '-C', source, 'apply', PATCH)
        marker.write_text(patch_hash + '\n')
    elif marker.read_text().strip() != patch_hash:
        raise SystemExit('Patch changed: use a fresh --work directory (existing build retained)')
    build.mkdir(exist_ok=True)
    run('cmake', '-S', PATCH.parent, '-B', build, '-G', 'Ninja',
        f'-DHICS_QT_VERSION={installed}', f'-DQTBASE_SOURCE={source}', f'-DCMAKE_INSTALL_PREFIX={runtime}',
        '-DQT_BUILD_TESTS=OFF', '-DQT_BUILD_EXAMPLES=OFF', '-DCMAKE_BUILD_TYPE=Release')
    run('cmake', '--build', build, '--target', 'QWaylandIntegrationPlugin', '--parallel', args.jobs)
    # No cmake --install: stage the rebuilt Wayland library AND its matching QPA
    # plugin, whose create() allocates QWaylandIntegration using its private size.
    # Core/Gui/GuiPrivate and their exact feature config are imported from host.
    include_root = Path(subprocess.check_output(
        ['pkg-config', '--variable=includedir', 'Qt6WaylandClient'], text=True).strip())
    feature_defines = {}
    for name, host in (
        ('qtwaylandclient-config.h', include_root / 'QtWaylandClient' / 'qtwaylandclient-config.h'),
        ('qtwaylandclient-config_p.h', include_root / 'QtWaylandClient' / installed / 'QtWaylandClient' / 'private' / 'qtwaylandclient-config_p.h'),
    ):
        def features(path):
            return sorted(re.findall(r'^#define QT_FEATURE_\w+\s+[^\n]+', path.read_text(), re.MULTILINE))
        built = features(build / 'wayland' / name)
        if built != features(host):
            raise SystemExit(f'Host/build Wayland feature mismatch: {name}')
        feature_defines[name] = built
    lib = build / 'lib' / f'libQt6WaylandClient.so.{installed}'
    if not lib.is_file():
        raise SystemExit(f'Expected build output missing: {lib}')
    (runtime / 'lib').mkdir(parents=True, exist_ok=True)
    with lib.open('rb') as source_file:
        atomic_publish(runtime / 'lib' / lib.name, source_file, lib.stat().st_mode & 0o777)
    for name in ('libQt6WaylandClient.so.6', 'libQt6WaylandClient.so'):
        link = runtime / 'lib' / name
        if os.path.lexists(link):
            if not link.is_symlink() or os.readlink(link) != lib.name:
                raise SystemExit(f'Refusing to overwrite an unexpected library alias: {link}')
        else:
            link.symlink_to(lib.name)
    plugin = build / 'lib' / 'qt6' / 'plugins' / 'platforms' / 'libqwayland.so'
    if not plugin.is_file():
        raise SystemExit(f'Expected QPA plugin missing: {plugin}')
    plugin_directory = runtime / 'plugins' / 'platforms'
    plugin_directory.mkdir(parents=True, exist_ok=True)
    with plugin.open('rb') as source_file:
        atomic_publish(plugin_directory / plugin.name, source_file, plugin.stat().st_mode & 0o777)
    host_paths = {name: Path(path).resolve() for name, path in
                  json.loads((build / 'host-qt-libraries.json').read_text()).items()}
    manifest = {'qt_version': installed, 'qtbase_commit': commit, 'patch_sha256': patch_hash,
                'library_sha256': hashlib.sha256(lib.read_bytes()).hexdigest(),
                'platform_plugin_sha256': hashlib.sha256(plugin.read_bytes()).hexdigest(),
                'wayland_feature_defines': feature_defines,
                'host_gui_version': installed,
                'source_archive_sha256': archive_hash,
                'host_libraries': {path.name: hashlib.sha256(path.read_bytes()).hexdigest()
                                   for path in host_paths.values()},
                'host_library_paths': {name: str(path) for name, path in host_paths.items()},
                'api': 'hics_wayland_clipboard_receive_v2'}
    # Publish the manifest last. An interrupted library/plugin pair update fails
    # validation for new launches; already mapped inodes remain intact.
    atomic_publish(runtime / 'manifest.json', io.BytesIO((json.dumps(manifest, indent=2) + '\n').encode()))
    print(f'Private runtime: {runtime}\nLaunch with tooling/qt-wayland-runtime/run.py --runtime {runtime} --binary APP')

if __name__ == '__main__':
    main()
