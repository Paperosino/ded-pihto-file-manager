#!/usr/bin/env python3
"""Private compositor component gate; policy API transport, not actual application GUI acceptance."""
from fixture_checks import fixture_check
import argparse
import ctypes
import hashlib
import json
import os
import re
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
for flag in ('probe', 'peer', 'qt-wayland-runtime', 'stock-platform-plugins', 'output'):
    p.add_argument('--'+flag, type=Path, required=True)
p.add_argument('--mode', choices=('all', 'clipboard', 'primary'), default='all',
    help='all requires PRIMARY support; clipboard is a separately scoped component gate')
p.add_argument('--adversarial', action='store_true',
    help='also stop the owned foreign peer during pending reads (five-second reader deadline)')
p.add_argument('--backend', choices=('weston', 'labwc'), default='weston')
for flag in ('module', 'weston-prefix', 'labwc', 'labwc-manifest', 'virtual-pointer', 'virtual-keyboard'):
    p.add_argument('--'+flag, type=Path)
p.add_argument('--labwc-library-path', type=Path, help='private extracted shared-library directory')
a = p.parse_args()
required = ('module', 'weston_prefix') if a.backend == 'weston' else ('labwc', 'labwc_manifest', 'virtual_pointer', 'virtual_keyboard')
if any(getattr(a, key) is None for key in required):
    p.error('backend requires: '+', '.join('--'+key.replace('_', '-') for key in required))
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
probe, peer, stock = (x.resolve(strict=True) for x in (a.probe,a.peer,a.stock_platform_plugins))
module = a.module.resolve(strict=True) if a.module else None
prefix = a.weston_prefix.resolve(strict=True) if a.weston_prefix else None
sha=lambda x:hashlib.sha256(x.read_bytes()).hexdigest()
if a.backend == 'labwc':
    labwc = a.labwc.resolve(strict=True)
    pointer_binary = a.virtual_pointer.resolve(strict=True)
    keyboard_binary = a.virtual_keyboard.resolve(strict=True)
    manifest = json.loads(a.labwc_manifest.read_text())
    fixture_check(manifest.get('schema') == 1 and manifest.get('features', {}).get('xwayland') is False, invariant='unproved no-Xwayland build')
    fixture_check(manifest.get('mesonOptions', {}).get('xwayland') == 'disabled', invariant='Xwayland must be disabled at build time')
    source = manifest.get('source', {})
    fixture_check(source.get('version') == '0.20.3' and source.get('url') == 'https://github.com/labwc/labwc', invariant='unexpected labwc source')
    fixture_check(source.get('commit') == 'e0a3970b0c70e321814e8004ff7c6dbc7aeaf884', invariant='unexpected labwc 0.20.3 source commit')
    fixture_check(manifest.get('binarySha256') == sha(labwc), invariant='labwc manifest hash mismatch')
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
if a.backend == 'weston':
    modules=list((prefix/'lib/libweston-15').glob('*.so'))+list((prefix/'lib/weston').glob('*.so'))
    env['WESTON_MODULE_MAP']=';'.join(x.name+'='+str(x) for x in modules)
    env['LD_LIBRARY_PATH']=str(prefix/'lib')+':'+str(prefix/'lib/weston')
else:
    env.update(WLR_BACKENDS='headless', WLR_HEADLESS_OUTPUTS='1', WLR_RENDERER='pixman',
        LABWC_UPDATE_ACTIVATION_ENV='false', XDG_CONFIG_DIRS=str(out/'config'),
        XDG_DATA_DIRS='/usr/share', LD_LIBRARY_PATH=str(a.labwc_library_path.resolve(strict=True) if a.labwc_library_path else labwc.parent.parent/'lib'))
    for name in ('environment', 'autostart', 'shutdown', 'xinitrc'):
        (out/'config'/name).write_text('')
    (out/'config'/'rc.xml').write_text('<labwc_config><core><primarySelection>yes</primarySelection></core></labwc_config>')
    version=subprocess.run([str(labwc), '--version'], env=env, capture_output=True, text=True, check=True, timeout=5)
    fixture_check('labwc 0.20.3 (-xwayland ' in version.stdout, invariant='labwc does not report compiled-out Xwayland')
processes=[]; logs=[]; endpoints={}; sock=socket.socket(socket.AF_UNIX,socket.SOCK_DGRAM)
stopped_peers = set()
readiness_watch = None
weston_pidfd = None
result=dict(status='running', scope=__doc__, requestedMode=a.mode, testedModes=list(modes), adversarial=a.adversarial, filesystem=fs, cases=[], events=[], inputCommands=[])
result['backend']=a.backend
result['sha256']={str(x):sha(x) for x in ((probe,peer,module,prefix/'bin/weston') if a.backend=='weston' else (probe,peer,labwc,pointer_binary,keyboard_binary))}
if a.backend == 'labwc': result['labwcManifest']=manifest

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

def fixture_reply(name, expected, timeout=3):
    # Same bounded byte parser as JSON endpoints, with plaintext input helpers.
    endpoint=endpoints[name]; deadline=time.monotonic()+timeout
    while b'\n' not in endpoint['buffer']:
        remaining=deadline-time.monotonic()
        assert remaining > 0, name+' acknowledgement deadline'
        readable,_,_=select.select([endpoint['proc'].stdout],[],[],remaining)
        assert readable, name+' acknowledgement deadline'
        data=os.read(endpoint['proc'].stdout.fileno(),4096)
        assert data, name+' exited '+str(endpoint['proc'].poll())
        endpoint['buffer']+=data
        assert len(endpoint['buffer']) <= 4096, name+' oversized reply'
    line,endpoint['buffer']=endpoint['buffer'].split(b'\n',1)
    reply=line.decode('ascii')
    result['events'].append(dict(endpoint=name,event=dict(reply=reply)))
    assert reply == expected, (name,reply)
    return reply

def input_command(text):
    if a.backend == 'labwc':
        proc=endpoints['pointer']['proc']
        proc.stdin.write((text+'\n').encode()); proc.stdin.flush()
        reply=fixture_reply('pointer', 'ok', 2)
        result['inputCommands'].append(dict(command=text,reply=reply))
        assert reply == 'ok', reply
        return
    sock.sendto(text.encode(),str(control))
    raw = sock.recv(128)
    result['inputCommands'].append(dict(command=text, reply=raw.decode('utf-8', errors='backslashreplace')))
    assert raw.startswith(b'OK '), f'input command {text!r} failed: {raw!r}'

def synchronize(name):
    send(name,op='sync')
    acknowledgement = wait(name,lambda e:'synchronized' in e)
    assert acknowledgement['synchronized'], acknowledgement
    return acknowledgement

def show(name):
    send(name,op='show',fullscreen=a.backend=='labwc')
    acknowledgement = wait(name,lambda e:e.get('shown'))
    wait(name,lambda e:e.get('painted') and e['seq'] > acknowledgement['frame'])
    geometry=synchronize(name)
    if a.backend == 'labwc':
        assert geometry['width']==1280 and geometry['height']==720 and geometry['fullscreen'], geometry

def focus(name,pid):
    # Existing module resolves exactly one genuinely mapped surface by client PID.
    endpoints[name]['queued'] = [e for e in endpoints[name]['queued'] if 'active' not in e and 'pointerEntered' not in e]
    other = 'peer' if name == 'probe' else 'probe'
    send(other,op='hide'); wait(other,lambda e:e.get('hidden'))
    synchronize(other)
    show(name)
    if a.backend == 'weston':
        # Client paint/sync precede Weston's scene rebuild; await its real repaint.
        input_command('frame')
    input_command('move 20 640' if a.backend=='labwc' else f'move {pid} 20 {150 if name == "probe" else 20}')
    wait(name,lambda e:e.get('pointerEntered'))
    input_command('button 272 1' if a.backend=='labwc' else 'button 1'); input_command('button 272 0' if a.backend=='labwc' else 'button 0')
    # A previously active Qt window need not emit activeChanged again.
    # Check its current native state after the compositor processed the click.
    if not synchronize(name)['active']:
        wait(name,lambda e:e.get('active') is True)
    assert synchronize(name)['active'], name+' did not acquire native focus'

def stop_peer():
    """Confirm our child's stop via SIGCHLD events, without polling sleeps."""
    proc = endpoints['peer']['proc']
    previous = signal.pthread_sigmask(signal.SIG_BLOCK, {signal.SIGCHLD})
    try:
        stopped_peers.add(proc.pid)  # Finally must resume even if confirmation fails.
        os.kill(proc.pid, signal.SIGSTOP)
        deadline = time.monotonic() + 3
        while True:
            pid, status = os.waitpid(proc.pid, os.WNOHANG | os.WUNTRACED)
            if pid:
                assert os.WIFSTOPPED(status) and os.WSTOPSIG(status) == signal.SIGSTOP, status
                result['events'].append(dict(endpoint='peer', event=dict(stopped=True, pid=pid)))
                return
            remaining = deadline - time.monotonic()
            fixture_check(remaining > 0, invariant='peer stop acknowledgement deadline')
            fixture_check(signal.sigtimedwait({signal.SIGCHLD}, remaining), invariant='peer stop acknowledgement deadline')
    finally:
        signal.pthread_sigmask(signal.SIG_SETMASK, previous)

def resume_peer():
    proc = endpoints['peer']['proc']
    os.kill(proc.pid, signal.SIGCONT)
    stopped_peers.discard(proc.pid)
    synchronize('peer')

def observe():
    send('probe', op='observe')
    return wait('probe', lambda e:e.get('observed'), timeout=3)

def unchanged(actual, baseline):
    for key in ('text', 'cursor', 'start', 'end', 'undo'):
        assert actual[key] == baseline[key], (key, actual, baseline)
    assert not actual['busy'], actual

def successful_read(mode, payload, baseline):
    expected = payload + '.txt'
    send('probe', op='paste', mode=mode, expected=expected)
    wait('probe', lambda e:e.get('admitted'), timeout=3)
    completed = wait('probe', lambda e:e.get('completed'), timeout=7)
    assert completed['text'] == expected and completed['exact'], completed
    assert not completed['busy'] and not completed['error'] and not completed['rejected'], completed
    send('probe', op='undo')
    undo = wait('probe', lambda e:e.get('undone'), timeout=3)
    assert undo['exact'] and undo['text'] == baseline['text'] and undo['undo'] == baseline['undo'], undo
    return dict(completed=completed, undo=undo)

def adversarial_cases(mode):
    for label in ('resume', 'timeout', 'invalidate', 'owner-replacement'):
        foreign = 'foreign-' + mode + '-' + label
        focus('peer', peer_ready['pid'])
        send('peer', op='publishText', mode=mode, text=foreign)
        publication = wait('peer', lambda e:e.get('published'))
        assert publication['owns'], publication
        synchronize('peer')
        focus('probe', ready['pid'])
        # PRIMARY insertion and clipboard replacement intentionally have different selection contracts.
        prepare = dict(text='.txt', cursor=0) if mode == 'primary' else dict(text='old.txt', start=0, end=3, cursor=3)
        send('probe', op='prepare', **prepare)
        baseline = wait('probe', lambda e:e.get('prepared'))
        assert baseline['active'] and not baseline['busy'] and not baseline['undo'], baseline
        assert baseline['text'] == prepare['text'] and baseline['cursor'] == prepare['cursor'], baseline
        assert (baseline['start'], baseline['end']) == ((0, 0) if mode == 'primary' else (0, 3)), baseline
        synchronize('probe')
        stop_peer()
        try:
            send('probe', op='paste', mode=mode, expected=foreign+'.txt')
            admitted = wait('probe', lambda e:e.get('admitted'), timeout=3)
            assert admitted['busy'], admitted
            pending = observe()
            assert pending['busy'] and pending['active'], pending
            for key in ('text', 'cursor', 'start', 'end', 'undo'):
                assert pending[key] == baseline[key], (key, pending, baseline)
            case = dict(mode=mode, case='pending-foreign-read-'+label,
                publication=publication, baseline=baseline, admitted=admitted, liveObservation=pending)
            if label == 'resume':
                resume_peer()
                completed = wait('probe', lambda e:e.get('completed'), timeout=7)
                assert completed['text'] == foreign+'.txt' and completed['exact'] and not completed['error'], completed
                assert not completed['busy'] and not completed['rejected'], completed
                send('probe', op='undo')
                undo = wait('probe', lambda e:e.get('undone'))
                assert undo['exact'] and undo['text'] == baseline['text'] and undo['undo'] == baseline['undo'], undo
                case.update(completed=completed, undo=undo)
            else:
                if label == 'invalidate':
                    send('probe', op='invalidate')
                    case['invalidation'] = wait('probe', lambda e:e.get('invalidated'), timeout=3)
                elif label == 'owner-replacement':
                    send('probe', op='publishText', mode=mode, text='replacement-'+mode)
                    replacement = wait('probe', lambda e:e.get('localPublished'), timeout=3)
                    assert replacement['owns'] and replacement['active'], replacement
                    case['replacement'] = replacement
                completed = wait('probe', lambda e:e.get('completed'), timeout=7)
                unchanged(completed, baseline)
                assert completed['error'] == ('clipboard-timeout' if label == 'timeout' else 'clipboard-changed' if label == 'owner-replacement' else ''), completed
                case['completed'] = completed
                cancelled = observe()
                unchanged(cancelled, baseline)
                assert cancelled['active'], cancelled
                case['cancelledObservation'] = cancelled
                resume_peer()
                synchronize('probe')
                late = observe()
                unchanged(late, baseline)
                case['afterResume'] = late
                # A fresh immutable publication avoids refocusing or resetting the field;
                # its distinct value cannot accidentally match the old pending answer.
                recovery = 'recovery-'+mode+'-'+label
                send('probe', op='publishText', mode=mode, text=recovery)
                published = wait('probe', lambda e:e.get('localPublished'), timeout=3)
                assert published['owns'] and published['active'], published
                case['recovery'] = successful_read(mode, recovery, baseline)
                final = observe()
                assert final['text'] == baseline['text'] and not final['busy'] and not final['error'], final
                case['finalObservation'] = final
                # Also prove that the foreign transport can serve a fresh request
                # after cancellation. Refocus only after the late-answer oracle.
                fresh = 'fresh-foreign-'+mode+'-'+label
                focus('peer', peer_ready['pid'])
                send('peer', op='publishText', mode=mode, text=fresh)
                fresh_publication = wait('peer', lambda e:e.get('published'))
                assert fresh_publication['owns'], fresh_publication
                focus('probe', ready['pid'])
                send('probe', op='prepare', **prepare)
                fresh_baseline = wait('probe', lambda e:e.get('prepared'))
                assert fresh_baseline['text'] == prepare['text'] and fresh_baseline['active'], fresh_baseline
                case['foreignRecovery'] = successful_read(mode, fresh, fresh_baseline)
            result['cases'].append(case)
        finally:
            if endpoints['peer']['proc'].pid in stopped_peers:
                resume_peer()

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
    if a.backend == 'weston':
        weston=launch('weston',[str(prefix/'bin/weston'),'--backend=headless','--renderer=pixman','--fake-seat',
        '--shell=kiosk-shell.so','--width=1100','--height=760','--idle-time=0','--no-config',
        '--socket=private-filename','--modules='+str(module)],env)
    else:
        weston=launch('labwc',[str(labwc),'-d','-C',str(out/'config'),'-c',str(out/'config'/'rc.xml')],env)
    weston_pidfd = os.pidfd_open(weston.pid)
    deadline=time.monotonic()+8
    while ((not (run/'private-filename').is_socket() or not control.is_socket()) if a.backend=='weston' else not any(x.is_socket() for x in run.glob('wayland-*'))):
        fixture_check(weston.poll() is None, invariant='Weston exited before readiness')
        remaining = deadline-time.monotonic()
        fixture_check(remaining > 0, invariant='Weston readiness deadline')
        events, _, _ = select.select([readiness_watch, weston_pidfd], [], [], remaining)
        fixture_check(events, invariant='Weston readiness deadline')
        fixture_check(weston_pidfd not in events, invariant='Weston exited before readiness')
        if readiness_watch in events:
            os.read(readiness_watch, 65536)
    os.close(readiness_watch); readiness_watch = None
    os.close(weston_pidfd); weston_pidfd = None
    if a.backend == 'labwc':
        env['WAYLAND_DISPLAY']=next(x.name for x in run.glob('wayland-*') if x.is_socket())
        pointer=launch('pointer',[str(pointer_binary)],env,True)
        fixture_reply('pointer', 'ready')
        # Advertise an actual keyboard capability before either Qt client binds
        # the seat; keep this device alive for the entire focus/PRIMARY matrix.
        keyboard=launch('keyboard',[str(keyboard_binary)],env,True)
        fixture_reply('keyboard', 'ready')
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
    for mode in modes:
        for label,payload,expected in (('utf8','новое\r\nимя','новое имя'),('oversize','a'*20000,'a'*251)):
            # Preserve .txt and exercise actual byte limit through foreign bounded-prefix transport.
            focus('peer',peer_ready['pid'])
            send('peer',op='publishText',mode=mode,text=payload)
            publication=wait('peer',lambda e:e.get('published'))
            assert publication['owns'], publication
            focus('probe',ready['pid'])
            if mode=='primary':
                send('probe',op='prepare',text='.txt',cursor=0)
            else:
                send('probe',op='prepare',text='old.txt',start=0,end=3,cursor=3)
            wait('probe',lambda e:e.get('prepared'))
            send('probe',op='observe')
            admission=wait('probe',lambda e:e.get('observed'))
            result.setdefault('admissions',[]).append(dict(mode=mode,case=label,state=admission))
            assert admission['active'], ('paste admission lacks native focus',admission)
            wanted=(0,0) if mode=='primary' else (0,3)
            assert (admission['start'],admission['end'])==wanted, ('native focus changed prepared selection',admission)
            send('probe',op='paste',mode=mode,expected=expected+'.txt')
            wait('probe',lambda e:e.get('admitted'))
            completed=wait('probe',lambda e:e.get('completed'))
            assert completed['exact'] and not completed['error'] and not completed['rejected'],completed
            assert completed['adjusted'],completed
            send('probe',op='undo'); undo=wait('probe',lambda e:e.get('undone'))
            assert undo['exact'],undo
            result['cases'].append(dict(mode=mode,case=label,completed=completed,undo=undo))
    if a.adversarial:
        for mode in modes:
            adversarial_cases(mode)
    for name in ('probe','peer'):
        send(name,op='quit');wait(name,lambda e:e.get('quitting'))
        fixture_check(endpoints[name]['proc'].wait(timeout=5), '==', 0)
    for name in ('probe', 'peer'):
        trace=(out/(name+'.log')).read_text(errors='replace')
        assert not re.search(r'(?:wl_display(?:@|#)\d+\.error\(|protocol error|Error sending request|The Wayland connection experienced a fatal error)', trace, re.I), name+' Wayland protocol error'
        assert re.search(r'wl_keyboard(?:@|#)\d+\.enter\(', trace), name+' lacks native keyboard focus evidence'
        if 'primary' in modes:
            assert 'zwp_primary_selection_device_manager_v1' in trace, name+' lacks PRIMARY registry evidence'
    result['status']='passed'
    print('PASS: foreign stock Qt Wayland '+ ' + '.join(modes) +' -> actual async filename policy; exact UTF8/oversize text and Undo; component transport only')
except BaseException as error:
    result['status']='failed';result['error']=repr(error);raise
finally:
    # A stopped child cannot handle TERM; always continue before normal cleanup.
    for pid in tuple(stopped_peers):
        try: os.kill(pid, signal.SIGCONT)
        except ProcessLookupError: pass
        stopped_peers.discard(pid)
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
