"""Private bus. A selected file must reach OpenURI as an FD, never as a path."""
import os
from pathlib import Path
import subprocess
import sys
import dbus
from dbus.mainloop.glib import DBusGMainLoop
from dbus import lowlevel as ll
from gi.repository import GLib

DBusGMainLoop(set_as_default=True)
bus = dbus.SessionBus()
service = 'org.freedesktop.portal.Desktop'
if bus.request_name(service) != 1:
    raise SystemExit('private bus ownership failed')
base = Path.cwd()
folder = base/'selected'
folder.mkdir()
doc = folder/'a b.txt'
doc.write_bytes(b'portal proof')
loop = GLib.MainLoop()
chooser = 'org.freedesktop.portal.FileChooser'
opener = 'org.freedesktop.portal.OpenURI'
calls = []
def receive(conn, message):
    if message.get_type() != ll.MESSAGE_TYPE_METHOD_CALL or message.get_path() != '/org/freedesktop/portal/desktop':
        return
    interface = message.get_interface()
    args = message.get_args_list()
    reply = ll.MethodReturnMessage(message)
    if message.get_member() == 'Get' and args[0] in (opener,chooser):
        reply.append(dbus.UInt32(4,variant_level=1),signature='v')
        conn.send_message(reply)
        return ll.HANDLER_RESULT_HANDLED
    if interface not in (chooser,opener) or message.get_member() != 'OpenFile':
        return
    parent, value, options = args
    token = options['handle_token']
    if not token.startswith('hics_files_') or token in calls:
        raise RuntimeError('invalid token')
    path = '/org/freedesktop/portal/desktop/request/'+message.get_sender()[1:].replace('.','_')+'/'+token
    reply.append(dbus.ObjectPath(path),signature='o')
    result = {}
    code = 0
    if interface == chooser:
        n = len(calls)
        calls.append(token)
        if not value or options['multiple'] or not options['modal'] or bool(options['directory']) != (n == 5):
            raise RuntimeError('incorrect chooser options')
        uris = [[], ['file://remote.invalid/path'], [doc.as_uri(),doc.as_uri()],
                ['file:///bad%00name'], [doc.as_uri()], [folder.as_uri()]][n]
        if n == 0:
            code = 1
        else:
            result['uris'] = dbus.Array(uris,signature='s')
        (base/f'done{n}').touch()
    else:
        with os.fdopen(value.take(),'rb') as stream:
            if len(calls)!=5 or not options['ask'] or stream.read()!=b'portal proof' or not os.path.samestat(os.fstat(stream.fileno()),doc.stat()):
                raise RuntimeError('wrong document')
        (base/'fd').touch()
    signal = ll.SignalMessage(path,'org.freedesktop.portal.Request','Response')
    signal.append(dbus.UInt32(code),dbus.Dictionary(result,signature='sv'),signature='ua{sv}')
    conn.send_message(signal)
    conn.send_message(reply)
    return ll.HANDLER_RESULT_HANDLED
bus.add_message_filter(receive)
env = dict(os.environ,PORTAL_CASE=str(base),LD_PRELOAD=str(base.parent/'driver.so'))
cmd = [sys.argv[1]]
if env['PORTAL_MODE'] == 'isolated':
    cmd = ['bwrap','--die-with-parent','--unshare-net','--ro-bind','/','/',
           '--dev-bind','/dev/null','/dev/null','--bind',str(base),str(base),
           '--ro-bind',str(folder),str(folder),'--setenv','FLATPAK_ID','org.hics.Files',
           '--setenv','LD_PRELOAD',env.pop('LD_PRELOAD'),'--',*cmd]
with subprocess.Popen(cmd,env=env,cwd=base/'home') as proc:
    def poll():
        if proc.poll() is None:
            return True
        loop.quit()
        return False
    GLib.timeout_add(60,poll)
    GLib.timeout_add_seconds(25,lambda: (proc.kill(),False)[1])
    loop.run()
    if proc.returncode or len(calls)!=6 or not (base/'fd').exists():
        raise SystemExit(f'portal failure status={proc.returncode} calls={len(calls)}')
print('PASS chooser empty menu cancel remote multiple nul')
print('PASS chooser document descriptor and folder navigation')
