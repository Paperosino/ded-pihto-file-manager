"""Private TrashFile bus. Only the real case delegates to the installed desktop service."""
import json
import os
from pathlib import Path
import subprocess
import sys
import dbus
import dbus.service
from dbus.mainloop.glib import DBusGMainLoop
from gi.repository import GLib

DBusGMainLoop(set_as_default=True)
root = Path.cwd()
binary, mode = sys.argv[1:]
src = root/'home/payload.txt'
proof = b'private trash fixture'
old = root/'moved'
if mode == 'directory':
    src.mkdir()
    (src/'child').write_bytes(proof)
elif mode == 'symlink':
    old.write_bytes(proof)
    src.symlink_to(old)
else:
    src.write_bytes(proof)
if mode == 'readonly':
    src.chmod(0o400)
second = root/'home/zzz.txt'
if mode == 'cancel-batch':
    second.write_bytes(b'second')
    # Both files are selected. Filesystem enumeration order is unspecified.
    second_identity = second.lstat()
identity = src.lstat()
trash = root/'data/Trash'
for child in ('files','info'):
    (trash/child).mkdir(parents=True)
if mode != 'local':
    (trash/'info').chmod(0o500)
calls = []
class Receiver(dbus.service.Object):
    @dbus.service.method('org.freedesktop.portal.Trash', in_signature='h', async_callbacks=('respond','reject'), out_signature='s' if mode=='malformed' else 'u')
    def TrashFile(self, handle, respond, reject):
        with os.fdopen(handle.take(),'rb') as stream:
            actual = os.fstat(stream.fileno())
            if mode == 'cancel-batch' and os.path.samestat(second_identity, actual):
                expected = b'second'
            elif os.path.samestat(identity, actual):
                expected = proof
            else:
                raise RuntimeError('unexpected descriptor identity')
            if stream.read() != expected:
                raise RuntimeError('wrong descriptor')
        calls.append(True)
        if mode.startswith('cancel') or mode == 'timeout':
            if mode == 'cancel-moved':
                src.rename(old)
            (root/'dispatched').touch()
            return
        if mode in ('lost','replacement'):
            src.rename(old)
            if mode == 'lost':
                raise dbus.exceptions.DBusException('no confirmation')
            src.write_bytes(b'replacement')
        respond({'deny':0, 'malformed':'1', 'unknown':7}.get(mode,1))

bus = dbus.SessionBus()
if mode not in ('real','absent'):
    name = dbus.service.BusName('org.freedesktop.portal.Desktop',bus=bus,do_not_queue=True)
    receiver = Receiver(name, '/org/freedesktop/portal/desktop')
env = dict(os.environ, HOME=str(root/'home'), XDG_DATA_HOME=str(root/'data'),
           XDG_STATE_HOME=str(root/'state'), QT_QPA_PLATFORM='offscreen', QT_QUICK_BACKEND='software',
           CASE=mode, DISPATCHED=str(root/"dispatched"), FRAME=str(root/'frame.png'), LD_PRELOAD=str(root.parent/'driver.so'))
if mode == 'absent':
    env['DBUS_SESSION_BUS_ADDRESS']='unix:path='+str(root/'no-bus')
loop = GLib.MainLoop()
with (root/'app.log').open('w') as log, subprocess.Popen([binary],cwd=root/'home',env=env,stderr=log) as proc:
    def poll():
        if proc.poll() is None:
            return True
        loop.quit()
        return False
    GLib.timeout_add(60,poll)
    GLib.timeout_add_seconds(20,loop.quit)
    try:
        loop.run()
    finally:
        if proc.poll() is None:
            proc.kill()
            proc.wait(timeout=3)
        (trash/'info').chmod(0o700)
text = (root/'app.log').read_text()
if proc.returncode or 'trash result' not in text or 'hics-fm-qml:' in text:
    raise RuntimeError(f"{mode}: application exit {proc.returncode}: {text[-1600:]}")
log = root/'state/hics-fm/undo.jsonl'
events = [json.loads(line) for line in log.read_text().splitlines()] if log.exists() else []
if mode in ('real','local'):
    dest = root/'service/data/Trash' if mode=='real' else trash
    payload, = (dest/'files').iterdir()
    if src.exists() or payload.read_bytes()!=proof or not os.path.samestat(identity,payload.stat()):
        raise RuntimeError('wrong trash object')
    if not (dest/'info'/(payload.name+'.trashinfo')).is_file() or 'trash result 0 ' not in text:
        raise RuntimeError('missing trash pair or stale row')
elif mode in ('lost','replacement','cancel-moved'):
    if old.read_bytes()!=proof or (mode=='replacement' and src.read_bytes()!=b'replacement'):
        raise RuntimeError('replayed or removed replacement')
elif not os.path.samestat(identity,src.lstat()) or (src/'child' if mode=='directory' else src).read_bytes()!=proof:
    raise RuntimeError('source changed')
if mode == 'lost' and 'trash result 0 ' not in text:
    raise RuntimeError('stale row after unconfirmed operation')
if mode == 'cancel-batch' and (not os.path.samestat(second_identity, second.lstat())
                               or second.read_bytes() != b'second'):
    raise RuntimeError('continued after cancellation')
if mode.startswith('cancel') or mode == 'timeout':
    outcome = 'timeout' if mode=='timeout' else 'cancelled'
    if events[-1].get('reason')!='storage.'+outcome+'_unconfirmed':
        raise RuntimeError('wrong pending outcome')
mocked = mode.startswith('cancel') or mode == 'timeout' or mode in ('deny','unknown','malformed','lost','unchanged','replacement')
if len(calls)!=int(mocked):
    raise RuntimeError('unexpected TrashFile count')
if mocked or mode in ('real','absent'):
    if len([e for e in events if e.get('target')=='portalTrash'])!=1:
        raise RuntimeError('missing unique journal intent')
    terminal = 'op.commit' if mode=='real' else 'op.abort'
    if events[-1]['k']!=terminal:
        raise RuntimeError('wrong journal outcome')
if mode == 'real':
    info = (dest/'info'/(payload.name+'.trashinfo')).read_text().splitlines()
    if 'Path='+str(src) not in info or [e['k'] for e in events]!=['op.begin','step.done','op.commit'] or events[1].get('created') is not None:
        raise RuntimeError('invalid original path or fabricated inverse')
if mode in ('readonly','directory','symlink','local') and any(e.get('target')=='portalTrash' for e in events):
    raise RuntimeError('unexpected portal admission')
if (mocked or mode=='absent') and ('отклонила' if mode in ('deny','absent') else 'не подтвердила') not in text:
    raise RuntimeError('missing visible refusal')
print('PASS portal TrashFile '+mode,flush=True)
