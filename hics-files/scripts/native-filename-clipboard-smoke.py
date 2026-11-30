#!/usr/bin/env python3
"""Private Weston component gate; policy API transport, not actual application GUI acceptance."""
import argparse
import ctypes
import hashlib
import json
import os
from pathlib import Path
import select
import signal
import socket
import subprocess
import sys
import time

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT/'tooling/qt-wayland-runtime'))
from runtime_validation import validate_runtime

p = argparse.ArgumentParser(description=__doc__)
for flag in ('probe', 'peer', 'module', 'weston-prefix', 'qt-wayland-runtime', 'stock-platform-plugins', 'output'):
    p.add_argument('--'+flag, type=Path, required=True)
p.add_argument('--mode', choices=('all', 'clipboard', 'primary'), default='all',
    help='all requires PRIMARY support; clipboard is a separately scoped component gate')
a = p.parse_args()
modes = ('clipboard', 'primary') if a.mode == 'all' else (a.mode,)
out = a.output.resolve()
if not out.is_relative_to(Path('/var/tmp/dpfm')) or out.exists():
    p.error('output must be fresh below /var/tmp/dpfm')
# Refuse memory-backed evidence/temp before creating the fixture.
fs = subprocess.check_output(['findmnt', '-n', '-o', 'FSTYPE', '-T', str(out.parent)], text=True).strip()
if not fs or fs in ('tmpfs', 'ramfs') or os.environ.get('TMPDIR') != '/var/tmp/dpfm/tmp':
    p.error('disk filesystem and TMPDIR=/var/tmp/dpfm/tmp are required')
out.mkdir(mode=0o700)
for d in ('run', 'home', 'config', 'data', 'cache', 'state'):
    (out/d).mkdir(mode=0o700)
probe, peer, module, prefix, stock = (x.resolve(strict=True) for x in (a.probe,a.peer,a.module,a.weston_prefix,a.stock_platform_plugins))
qt = validate_runtime(a.qt_wayland_runtime.resolve(strict=True))
run = out/'run'; control=run/'input'; client=run/'driver'
if max(len(str(x).encode()) for x in (control,client)) >= 108:
    p.error('Unix socket path too long')
env = dict(PATH='/usr/bin:/bin', LANG='C.UTF-8', TMPDIR='/var/tmp/dpfm/tmp', HOME=str(out/'home'),
    XDG_RUNTIME_DIR=str(run), WAYLAND_DISPLAY='private-filename',
    DBUS_SESSION_BUS_ADDRESS='unix:path='+str(out/'absent-session'),
    DBUS_SYSTEM_BUS_ADDRESS='unix:path='+str(out/'absent-system'),
    QT_QPA_PLATFORM='wayland', QT_QPA_PLATFORMTHEME='', QT_QUICK_BACKEND='software',
    QT_WAYLAND_DISABLE_WINDOWDECORATION='1', WAYLAND_DEBUG='1', HICS_FM_NATIVE_INPUT_SOCKET=str(control))
for kind in ('CONFIG','DATA','CACHE','STATE'):
    env['XDG_'+kind+'_HOME']=str(out/kind.lower())
modules=list((prefix/'lib/libweston-15').glob('*.so'))+list((prefix/'lib/weston').glob('*.so'))
env['WESTON_MODULE_MAP']=';'.join(x.name+'='+str(x) for x in modules)
env['LD_LIBRARY_PATH']=str(prefix/'lib')+':'+str(prefix/'lib/weston')
processes=[]; logs=[]; endpoints={}; sock=socket.socket(socket.AF_UNIX,socket.SOCK_DGRAM)
readiness_watch = None
weston_pidfd = None
result=dict(status='running', scope=__doc__, requestedMode=a.mode, testedModes=list(modes), filesystem=fs, cases=[], events=[], inputCommands=[])
sha=lambda x:hashlib.sha256(x.read_bytes()).hexdigest()
result['sha256']={str(x):sha(x) for x in (probe,peer,module,prefix/'bin/weston')}

def launch(name, argv, environment, pipe=False):
    log=(out/(name+'.log')).open('wb'); logs.append(log)
    proc=subprocess.Popen(argv, env=environment, stdin=subprocess.PIPE if pipe else subprocess.DEVNULL,
        stdout=subprocess.PIPE if pipe else log, stderr=log, start_new_session=True)
    processes.append(proc)
    if pipe: endpoints[name]=dict(proc=proc, buffer=b'', queued=[])
    return proc

def send(name, **command):
    proc=endpoints[name]['proc']; proc.stdin.write((json.dumps(command)+'\n').encode()); proc.stdin.flush()

def wait(name, predicate, timeout=8):
    endpoint=endpoints[name]; deadline=time.monotonic()+timeout
    while True:
        for i,event in enumerate(endpoint['queued']):
            if predicate(event): return endpoint['queued'].pop(i)
        remaining=deadline-time.monotonic()
        if remaining<=0: raise AssertionError(f'{name} event deadline; queued={endpoint["queued"]}')
        ready,_,_=select.select([endpoint['proc'].stdout],[],[],remaining)
        if not ready: continue
        data=os.read(endpoint['proc'].stdout.fileno(),65536)
        if not data: raise AssertionError(f'{name} exited {endpoint["proc"].poll()}')
        endpoint['buffer']+=data
        while b'\n' in endpoint['buffer']:
            line,endpoint['buffer']=endpoint['buffer'].split(b'\n',1)
            event=json.loads(line); result['events'].append(dict(endpoint=name,event=event))
            assert 'fatal' not in event, event
            endpoint['queued'].append(event)

def input_command(text):
    sock.sendto(text.encode(),str(control))
    raw = sock.recv(128)
    result['inputCommands'].append(dict(command=text, reply=raw.decode('utf-8', errors='backslashreplace')))
    assert raw.startswith(b'OK '), f'input command {text!r} failed: {raw!r}'

def synchronize(name):
    send(name,op='sync')
    acknowledgement = wait(name,lambda e:'synchronized' in e)
    assert acknowledgement['synchronized'], acknowledgement

def show(name):
    send(name,op='show')
    acknowledgement = wait(name,lambda e:e.get('shown'))
    wait(name,lambda e:e.get('painted') and e['seq'] > acknowledgement['frame'])
    synchronize(name)

def focus(name,pid):
    # Existing module resolves exactly one genuinely mapped surface by client PID.
    endpoints[name]['queued'] = [e for e in endpoints[name]['queued'] if 'active' not in e and 'pointerEntered' not in e]
    other = 'peer' if name == 'probe' else 'probe'
    send(other,op='hide'); wait(other,lambda e:e.get('hidden'))
    synchronize(other)
    show(name)
    input_command(f'move {pid} 20 {150 if name == "probe" else 20}')
    wait(name,lambda e:e.get('pointerEntered'))
    input_command('button 1'); input_command('button 0')
    wait(name,lambda e:e.get('active') is True)

try:
    sock.bind(str(client)); sock.settimeout(2)
    # Register before launch: no create event can race the readiness check.
    libc = ctypes.CDLL(None, use_errno=True)
    libc.inotify_init1.argtypes = [ctypes.c_int]
    libc.inotify_init1.restype = ctypes.c_int
    libc.inotify_add_watch.argtypes = [ctypes.c_int, ctypes.c_char_p, ctypes.c_uint32]
    libc.inotify_add_watch.restype = ctypes.c_int
    readiness_watch = libc.inotify_init1(os.O_NONBLOCK | os.O_CLOEXEC)
    if readiness_watch < 0:
        readiness_watch = None
        code = ctypes.get_errno()
        raise OSError(code, os.strerror(code))
    # IN_CREATE | IN_MOVED_TO | IN_DELETE_SELF | IN_MOVE_SELF.
    if libc.inotify_add_watch(readiness_watch, os.fsencode(run), 0x100 | 0x80 | 0x400 | 0x800) < 0:
        code = ctypes.get_errno()
        raise OSError(code, os.strerror(code))
    weston=launch('weston',[str(prefix/'bin/weston'),'--backend=headless','--renderer=pixman','--fake-seat',
        '--shell=kiosk-shell.so','--width=1100','--height=760','--idle-time=0','--no-config',
        '--socket=private-filename','--modules='+str(module)],env)
    weston_pidfd = os.pidfd_open(weston.pid)
    deadline=time.monotonic()+8
    while not (run/'private-filename').is_socket() or not control.is_socket():
        assert weston.poll() is None, 'Weston exited before readiness'
        remaining = deadline-time.monotonic()
        assert remaining > 0, 'Weston readiness deadline'
        events, _, _ = select.select([readiness_watch, weston_pidfd], [], [], remaining)
        assert events, 'Weston readiness deadline'
        assert weston_pidfd not in events, 'Weston exited before readiness'
        if readiness_watch in events:
            os.read(readiness_watch, 65536)
    os.close(readiness_watch); readiness_watch = None
    os.close(weston_pidfd); weston_pidfd = None
    stock_env=dict(env,QT_QPA_PLATFORM_PLUGIN_PATH=str(stock))
    launch('peer',[str(peer)],stock_env,True)
    peer_ready=wait('peer',lambda e:e.get('ready'))
    assert peer_ready['platform']=='wayland' and not peer_ready['hicsClipboardExtension'], peer_ready
    native_env=dict(env,LD_LIBRARY_PATH=env['LD_LIBRARY_PATH']+':'+qt.library_path,
        QT_QPA_PLATFORM_PLUGIN_PATH=str(qt.qpa_platform_plugin_path))
    launch('probe',[str(probe)],native_env,True)
    ready=wait('probe',lambda e:e.get('ready'))
    assert ready['nativeV2'], ready
    if 'primary' in modes:
        assert ready['supportsSelection'] and peer_ready['supportsSelection'], 'PRIMARY requested but compositor does not expose selection support: '+repr(ready)
    show('peer')
    show('probe')
    for mode in modes:
        for label,payload,expected in (('utf8','новое\r\nимя','новое имя'),('oversize','a'*20000,'a'*251)):
            # Preserve .txt and exercise actual byte limit through foreign bounded-prefix transport.
            if mode=='primary':
                send('probe',op='prepare',text='.txt',cursor=0)
            else:
                send('probe',op='prepare',text='old.txt',start=0,end=3,cursor=3)
            wait('probe',lambda e:e.get('prepared'))
            focus('peer',peer_ready['pid'])
            send('peer',op='publishText',mode=mode,text=payload)
            publication=wait('peer',lambda e:e.get('published'))
            assert publication['owns'], publication
            focus('probe',ready['pid'])
            send('probe',op='paste',mode=mode,expected=expected+'.txt')
            wait('probe',lambda e:e.get('admitted'))
            completed=wait('probe',lambda e:e.get('completed'))
            assert completed['exact'] and not completed['error'] and not completed['rejected'],completed
            assert completed['adjusted'],completed
            send('probe',op='undo'); undo=wait('probe',lambda e:e.get('undone'))
            assert undo['exact'],undo
            result['cases'].append(dict(mode=mode,case=label,completed=completed,undo=undo))
    for name in ('probe','peer'):
        send(name,op='quit');wait(name,lambda e:e.get('quitting'))
        assert endpoints[name]['proc'].wait(timeout=5)==0
    result['status']='passed'
    print('PASS: foreign stock Qt Wayland '+ ' + '.join(modes) +' -> actual async filename policy; exact UTF8/oversize text and Undo; component transport only')
except BaseException as error:
    result['status']='failed';result['error']=repr(error);raise
finally:
    for fd in (readiness_watch, weston_pidfd):
        if fd is not None: os.close(fd)
    for proc in reversed(processes):
        if proc.poll() is None:
            os.killpg(proc.pid,signal.SIGTERM)
            try: proc.wait(timeout=5)
            except subprocess.TimeoutExpired: os.killpg(proc.pid,signal.SIGKILL);proc.wait(timeout=5)
    result['processes']=[dict(pid=x.pid,returncode=x.poll()) for x in processes]
    for log in logs: log.close()
    sock.close();(out/'result.json').write_text(json.dumps(result,ensure_ascii=False,indent=2)+'\n')
