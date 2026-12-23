"""Supply real keys on a private FileTransfer bus and verify disk results."""
import os
from pathlib import Path
import subprocess
import sys
import dbus

base = Path.cwd()
home = base/'home'
src = base/'source'
files = [src/'a b.txt', src/'файл+2.txt']
for i, path in enumerate(files):
    path.write_bytes(bytes([65+i])*65537)
decoy = base/'wrong.txt'
decoy.write_bytes(b'wrong fallback')
api = dbus.Interface(dbus.SessionBus().get_object('org.freedesktop.portal.Documents',
                     '/org/freedesktop/portal/documents'), 'org.freedesktop.portal.FileTransfer')
options = dbus.Dictionary({}, signature='sv')
docs = dbus.Interface(dbus.SessionBus().get_object('org.freedesktop.portal.Documents',
                      '/org/freedesktop/portal/documents'), 'org.freedesktop.portal.Documents')
grants = []
for path in files:
    with path.open('rb') as stream:
        entry = docs.Add(dbus.types.UnixFd(stream.fileno()), False, False)
    grants.append(base/'run/doc'/entry/path.name)


def offer(entries):
    token = api.StartTransfer(options)
    for document in entries:
        descriptor = os.open(document, os.O_RDONLY | os.O_NOFOLLOW)
        try:
            api.AddFiles(token, [dbus.types.UnixFd(descriptor)], options)
        finally:
            os.close(descriptor)
    return token


key = offer(grants)
hidden = base/'empty'
hidden.mkdir()
for case in ['copy', 'replay', 'collision', 'undo', 'directory', 'limit']:
    if case in ('collision','undo'):
        key = offer(grants)
    if case=='directory':
        key = offer([grants[0],hidden])
    if case=='limit':
        key = offer(grants*17)
    if case=='collision':
        (home/files[0].name).write_bytes(b'existing')
    env = dict(os.environ, LD_PRELOAD=str(base/'probe.so'), KEY=str(key), MODE=case,
               DECOY=decoy.as_uri(), OUT=str(base))
    command = ['bwrap','--die-with-parent','--unshare-net','--ro-bind','/','/',
               '--dev-bind','/dev/null','/dev/null','--bind',str(base),str(base),
               '--ro-bind',str(hidden),str(src),'--setenv','LD_PRELOAD',env.pop('LD_PRELOAD'),
               '--setenv','FLATPAK_ID','org.hics.Files','--',sys.argv[1]]
    subprocess.run(command, cwd=home, env=env, timeout=24, check=True)
    if (home/decoy.name).exists():
        raise RuntimeError('URI fallback copied')
    for i, path in enumerate(files):
        target = home/path.name
        if path.read_bytes()!=bytes([65+i])*65537:
            raise RuntimeError('source modified')
        if case=='collision' and i==0:
            other = [p for p in home.iterdir() if p.name not in (files[0].name,files[1].name) and not p.name.startswith('.')]
            if target.read_bytes()!=b'existing' or len(other)!=1 or other[0].read_bytes()!=path.read_bytes():
                raise RuntimeError('conflict did not preserve both')
            other[0].unlink()
            target.unlink()
        elif case in ('copy','collision'):
            if target.samefile(path) or target.read_bytes()!=path.read_bytes():
                raise RuntimeError('invalid copy')
            target.unlink()
        elif target.exists():
            raise RuntimeError('unexpected target after replay or undo')
    print('PASS FileTransfer '+case)
