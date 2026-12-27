"""Private bus. A selected file must reach OpenURI as an FD, never as a path."""
import os
import fcntl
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
installed = os.environ.get('INSTALLED_TEST') == '1'
markers = base/'home/.var/app/org.hics.Files/data/markers' if installed else base
if installed:
    markers.mkdir(parents=True)
sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "scripts"))
from view_profile import prepare_config
prepare_config(markers.parents[1] / "config" if installed else base / "config")
folder = base/'home/selected' if installed else base/'selected'
folder.mkdir()
doc = folder/'a b.txt'
doc.write_bytes(b'portal proof')
source = doc
attributes = os.listxattr(source)
documents = None
if os.environ['PORTAL_MODE'] == 'documents':
    from documents import Documents
    documents = Documents()
    original = folder
    doc = documents.export(doc)
    folder = documents.export(folder)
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
        if not value or options['multiple'] or not options['modal'] or bool(options['directory']) != (n == 12):
            raise RuntimeError('incorrect chooser options')
        uris = [[], ['file://remote.invalid/path'], [doc.as_uri(),doc.as_uri()],
                ['file:///bad%00name'], ['file:////host/path'], ['file:///a/%2E/b'],
                ['file:///a/%2E%2e/b'], ['file:///a%2fb'], ['file:///a?x'], ['file:///a#x'],
                ['file:///'+'a'*16384], [doc.as_uri()], [folder.as_uri()]][n]
        if n == 0:
            code = 1
        else:
            result['uris'] = dbus.Array(uris,signature='s')
        (markers/f'done{n}').touch()
    else:
        with os.fdopen(value.take(),'rb') as stream:
            if options.get("writable", False) or (fcntl.fcntl(stream, fcntl.F_GETFL) & os.O_ACCMODE) != os.O_RDONLY:
                raise RuntimeError("unexpected write access")
            if len(calls)!=12 or not options['ask'] or stream.read()!=b'portal proof' or not os.path.samestat(os.fstat(stream.fileno()),(exported if documents else doc).stat()):
                raise RuntimeError('wrong document')
        (markers/'fd').touch()
    signal = ll.SignalMessage(path,'org.freedesktop.portal.Request','Response')
    signal.append(dbus.UInt32(code),dbus.Dictionary(result,signature='sv'),signature='ua{sv}')
    conn.send_message(signal)
    conn.send_message(reply)
    return ll.HANDLER_RESULT_HANDLED
def checked_receive(conn, message):
    # Do not let exceptions escape into libdbus and strand the GLib loop.
    try:
        return receive(conn, message)
    except Exception as error:
        print(f'portal assertion failed: {error}', file=sys.stderr)
        loop.quit()
        return ll.HANDLER_RESULT_HANDLED

bus.add_message_filter(checked_receive)
env = dict(os.environ,PORTAL_CASE=str(base),LD_PRELOAD=str(base.parent/'driver.so'))
cmd = [sys.argv[1]]
if not installed and env['PORTAL_MODE'] != 'native':
    mounts = ['--ro-bind',str(folder),str(folder)]
    if documents:
        hidden = base/'empty'
        hidden.mkdir()
        mounts = ['--ro-bind',str(hidden),str(original),'--ro-bind',str(documents.root),str(base/'run/doc')]
    cmd = ['bwrap','--die-with-parent','--unshare-net','--ro-bind','/','/',
           '--dev-bind','/dev/null','/dev/null','--bind',str(base),str(base),
           *mounts,'--setenv','FLATPAK_ID','org.hics.Files',
           '--setenv','LD_PRELOAD',env.pop('LD_PRELOAD'),'--',*cmd]
if documents:
    # URI visible to the client after remapping the per-app FUSE subtree.
    exported = doc
    mount = Path('/run/user')/str(os.getuid())/'doc' if installed else base/'run/doc'
    doc = mount/doc.relative_to(documents.root)
    folder = mount/folder.relative_to(documents.root)
    if installed:
        env.pop('LD_PRELOAD')
        options = dict(PORTAL_CASE=markers, PORTAL_MODE='documents', ORIGINAL_FILE=source,
                       GRANTED_FILE=doc, GRANTED_FOLDER=folder, QT_QPA_PLATFORM='offscreen',
                       QT_QUICK_BACKEND='software', QML_IMPORT_PATH='/app/qml',
                       QT_PLUGIN_PATH='/app/plugins', LD_PRELOAD='/app/lib/driver.so')
        cmd = ['flatpak', 'run', '--user', *[f'--env={k}={v}' for k,v in options.items()], sys.argv[1]]
    else:
        cmd[1:1] = ['--setenv','GRANTED_FILE',str(doc),'--setenv','GRANTED_FOLDER',str(folder)]
with subprocess.Popen(cmd,env=env,cwd=base/'home') as proc:
    def poll():
        if documents and (markers/'revoke').exists() and not (markers/'revoked').exists():
            documents.revoke()
            (markers/'revoked').touch()
        if proc.poll() is None:
            return True
        loop.quit()
        return False
    GLib.timeout_add(60,poll)
    def timeout():
        loop.quit()
        return False

    GLib.timeout_add_seconds(25,timeout)
    try:
        loop.run()
    finally:
        if proc.poll() is None:
            proc.kill()
            proc.wait(timeout=5)
    if proc.returncode or len(calls)!=13 or not (markers/'fd').exists():
        raise SystemExit(f'portal failure status={proc.returncode} calls={len(calls)}')
if os.listxattr(source) != attributes:
    raise RuntimeError('external file attributes changed')
print('PASS chooser empty menu cancel remote multiple nul')
print('PASS chooser document descriptor and folder navigation')

if documents:
    if not (markers/'revoked').exists() or (original/'a b.txt').read_bytes() != b'portal proof':
        raise RuntimeError('missing revocation or original modified')
    documents.remove_exports()
    print('PASS Documents sandbox denied reopen after revoke')
    if not (markers/'properties.png').is_file():
        raise RuntimeError('missing document properties frame')
    print('PASS Documents visible file properties')
if installed:
    copy = markers/'private-copy/a b.txt'
    if (copy.is_symlink() or copy.samefile(source) or copy.read_bytes() != b'portal proof'
            or not (markers/'copy.png').is_file()):
        raise RuntimeError('private copy was not independently published')
    print("PASS Flatpak clipboard path refused with copy guidance")
    print('PASS Flatpak app identity and hidden original')
    print('PASS Flatpak file and directory write denied')
    print('PASS Flatpak private copy survives revocation')
