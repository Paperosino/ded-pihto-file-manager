"""Private Weston and genuine Qt clipboard owner. No desktop bus or selection."""
import base64
import json
import os
from pathlib import Path
import subprocess as sp
import sys
import dbus

base = Path.cwd()
root = Path(__file__).resolve().parents[2]
sys.path.insert(0,str(root/'tooling/qt-wayland-runtime'))
from runtime_validation import validate_runtime

prefix = Path('/var/tmp/dpfm/native-clipboard-v2-deps/weston/usr')
qt = validate_runtime(Path('/var/tmp/dpfm/hics-qt-wayland-v2-6.12.1/runtime'))
home = base/'home'
src = base/'source'/'portal + файл.txt'
decoy = base/'wrong.txt'


def request(peer, op, field, **args):
    print(json.dumps(dict(op=op, **args)),file=peer.stdin,flush=True)
    for line in peer.stdout:
        data=json.loads(line)
        if 'error' in data:
            raise RuntimeError(data['error'])
        if data.get(field):
            return data
    raise RuntimeError('peer closed')


def run(mode):
    bus=dbus.SessionBus()
    obj=bus.get_object('org.freedesktop.portal.Documents','/org/freedesktop/portal/documents')
    api=dbus.Interface(obj,'org.freedesktop.portal.FileTransfer')
    docs=dbus.Interface(obj,'org.freedesktop.portal.Documents')
    options=dbus.Dictionary({},signature='sv')
    key=api.StartTransfer(options)
    with src.open('rb') as f:
        entry=docs.Add(dbus.types.UnixFd(f.fileno()),False,False)
    with (base/'run/doc'/entry/src.name).open('rb') as doc:
        api.AddFiles(key,[dbus.types.UnixFd(doc.fileno())],options)
    formats={'application/vnd.portal.filetransfer':str(key).encode()}
    bad = {'empty':b'', 'oversize':b'X'*257, 'nul':b'a\0b', 'space':b'x y'}
    if mode in bad:
        formats['application/vnd.portal.filetransfer']=bad[mode]
    if mode=='legacy':
        formats={'application/vnd.portal.files':b'unsupported'}
    if mode not in ('button','empty','legacy'):
        formats.update({'text/uri-list':(decoy.as_uri()+'\\r\\n').encode(),
                        'application/x-kde-cutselection':b'1'})
    with sp.Popen([base/'peer'],stdin=sp.PIPE,stdout=sp.PIPE,text=True) as peer:
        try:
            ready=json.loads(peer.stdout.readline())
            if not ready['ready'] or ready['hicsClipboardExtension']:
                raise RuntimeError('expected stock Qt peer')
            request(peer,'show','active')
            request(peer,'publish','published',formats={k:base64.b64encode(v).decode() for k,v in formats.items()})
            request(peer,'sync','synchronized')
            env=dict(os.environ,OUT=str(base),CASE=mode,LD_PRELOAD=str(base/'paste.so'),
                     LD_LIBRARY_PATH=qt.library_path,QT_QPA_PLATFORM_PLUGIN_PATH=str(qt.qpa_platform_plugin_path))
            if mode=='stock':
                env.pop('LD_LIBRARY_PATH')
                env.pop('QT_QPA_PLATFORM_PLUGIN_PATH')
            if mode=='folder':
                (home/'nested').mkdir()
            sp.run([sys.argv[1]],cwd=home,env=env,timeout=18,check=True)
            if src.read_bytes()!=b'clipboard proof' or decoy.read_bytes()!=b'must remain' or (home/decoy.name).exists():
                raise RuntimeError('unexpected clipboard mutation')
            if mode in ('keyboard','button','copy','folder'):
                target=(home/'nested' if mode=='folder' else home)/src.name
                if target.read_bytes()!=src.read_bytes() or target.samefile(src):
                    raise RuntimeError('incorrect paste')
                target.unlink()
                if mode=='folder':
                    (home/'nested').rmdir()
            if any(item.name != ".nv" for item in home.iterdir()):
                raise RuntimeError('unexpected extra publication')
        finally:
            peer.terminate()
    (base/(mode+'.passed')).touch()
    print('PASS native portal paste '+mode,flush=True)


if len(sys.argv)>2:
    run(sys.argv[2])
else:
    src.write_bytes(b'clipboard proof')
    decoy.write_bytes(b'must remain')
    modules=list((prefix/'lib/libweston-15').glob('*.so'))+list((prefix/'lib/weston').glob('*.so'))
    for mode in ('keyboard','button','copy','folder','move','link','legacy','stock','empty','oversize','nul','space'):
        display='wayland-transfer-'+mode
        env=dict(os.environ,WAYLAND_DISPLAY=display,QT_WAYLAND_DISABLE_WINDOWDECORATION='1',
                 WESTON_MODULE_MAP=';'.join(p.name+'='+str(p) for p in modules),
                 LD_LIBRARY_PATH=f'{prefix}/lib:{prefix}/lib/weston')
        sp.run([prefix/'bin/weston','--backend=headless','--renderer=pixman','--fake-seat',
                '--shell=kiosk-shell.so','--width=1100','--height=760','--idle-time=0',
                '--no-config','--socket='+display,'--',sys.executable,__file__,sys.argv[1],mode],
               env=env,timeout=34,check=True)
        if not (base/(mode+'.png')).is_file() or not (base/(mode+'.passed')).is_file():
            raise RuntimeError('missing paste capture')
