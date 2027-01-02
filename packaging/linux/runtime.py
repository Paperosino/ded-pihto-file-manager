"""Build a private Qt runtime from a trusted local Arch staging tree.

Run only on the release builder. ldd must never process third-party input.
"""
from pathlib import Path
import re
import shutil
import subprocess as sp
import sys

source, dest = map(Path, sys.argv[1:])
usr = dest / 'usr'
prefix = Path('/usr/lib/dpfm/runtime')
runtime = dest / prefix.relative_to('/')
lib = runtime / 'lib'
qt = Path('/usr/lib/qt6')
notices = usr / 'share/licenses/dpfm/runtime'
if dest.exists() or not (source / 'usr/bin/dpfm-app').is_file():
    sys.exit('need a trusted DPFM package root and a fresh destination')
shutil.copytree(source / 'usr', usr, symlinks=True)
lib.mkdir(parents=True)
notices.mkdir(parents=True)
(runtime / 'bin').mkdir()
for binary in (usr / 'bin').glob('dpfm*'):
    binary.rename(runtime / 'bin' / binary.name)
    binary.symlink_to('../lib/dpfm/runtime/bin/' + binary.name)
(runtime / 'bin/qt.conf').write_text('[Paths]\nPrefix=..\nPlugins=plugins\nQmlImports=qml\n')
(runtime / 'qml').mkdir()
terminal = usr / 'lib/qt6/qml/QMLTermWidget'
terminal.rename(runtime / 'qml/QMLTermWidget')
terminal.parent.rmdir()
terminal.parent.parent.rmdir()
for module in ['QtQml', 'QtQuick', 'QtCore', 'QtMultimedia', 'QtNetwork']:
    shutil.copytree(qt / 'qml' / module, runtime / 'qml' / module,
                    ignore=shutil.ignore_patterns('designer','*.qmltypes'))
for group in ['platforms', 'imageformats', 'iconengines', 'wayland-shell-integration',
              'wayland-decoration-client', 'wayland-graphics-integration-client',
              'platforminputcontexts', 'multimedia', 'tls']:
    folder = runtime / 'plugins' / group
    folder.mkdir(parents=True)
    for plugin in (qt / 'plugins' / group).glob('lib*.so'):
        if group == 'platforms' and plugin.name not in ('libqwayland.so', 'libqoffscreen.so'):
            continue
        shutil.copy2(plugin, folder)
# System glibc and loader must stay together. Never bundle drivers or NSS modules.
system = re.compile(r'^(?:lib(?:c|m|dl|rt|pthread|resolv|util|anl|mvec|nss_\w+)\.so\.\d+|ld-linux.*)$')
def elf(path):
    if not path.is_file() or path.is_symlink():
        return False
    with path.open('rb') as data:
        return data.read(4) == b'\x7fELF'
entries = [p for p in usr.rglob('*') if elf(p)]
libs = {}
for path in entries:
    for row in sp.check_output(['ldd', path], env={'PATH':'/usr/bin','LD_LIBRARY_PATH':'/usr/lib'}, text=True).splitlines():
        if 'not found' in row:
            sys.exit(row)
        cols = row.split()
        if len(cols) < 3 or cols[1] != '=>' or '/' in cols[0] or system.match(cols[0]):
            continue
        src = Path(cols[2]).resolve(strict=True)
        if not src.is_relative_to('/usr/lib') or libs.setdefault(cols[0],src) != src:
            sys.exit('unexpected library ' + row)
for name, path in libs.items():
    shutil.copy2(path, lib / name)
# Keep helper processes functional inside their own mount namespaces.
for path in entries + list(lib.iterdir()):
    sp.run(['patchelf','--force-rpath','--set-rpath',str(prefix / 'lib'),path],check=True)
owners = set(sp.check_output(['pacman','-Qoq',*sorted(set(libs.values()))],text=True).splitlines())
owners.update(['qt6-declarative','qt6-multimedia','qt6-base','qt6-imageformats','qt6-svg'])
(notices/'packages.txt').write_text(sp.check_output(['pacman','-Q',*sorted(owners)],text=True))
(notices/'libraries.txt').write_text(''.join(f'{name} {libs[name]}\n' for name in sorted(libs)))
for package in sorted(owners | {'spdx'}):
    directory = Path('/usr/share/licenses') / package
    if directory.is_dir():
        shutil.copytree(directory, notices / package)
print('private runtime:',len(libs),'libraries')
