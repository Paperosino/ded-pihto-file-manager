#!/usr/bin/env python3
"""Controlled custom Weston input -> actual hics root; never uses the host socket."""
from fixture_checks import fixture_check
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import select
import signal
import socket
import subprocess
import sys
import time

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'tooling/qt-wayland-runtime'))
from runtime_validation import validate_runtime

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('--binary', type=Path, required=True)
parser.add_argument('--module', type=Path, required=True)
parser.add_argument('--qt-input-trace', action='store_true', help='Enable Qt pointer routing diagnostics only in the private fixture')
parser.add_argument('--weston-prefix', type=Path, required=True)
parser.add_argument('--qt-wayland-runtime', type=Path, required=True)
parser.add_argument('--output', type=Path, required=True)
parser.add_argument('--single-click-open', action='store_true', help='Additionally require pending single-click opening, then its cancellation; default proves background selection clearing only')
parser.add_argument('--view-mode', choices=('list', 'icons'), default='list', help='Projection configured before native pointer delivery')
parser.add_argument('--split-band', action='store_true', help='Capture a drag across the pane divider in a restored split')
parser.add_argument('--scroll', type=int, help='Test selection edge scrolling at a configured speed')
parser.add_argument('--drop', choices=('folder','file','return-file','conflict','background','cancel','external','external-source','multiple','self','replaced','split'), help='Real Wayland file drag instead of plain clicks')
a = parser.parse_args()
if a.drop and a.single_click_open:
    parser.error('choose a single input scenario')
if a.split_band and (a.drop or a.single_click_open or a.scroll or a.view_mode != 'list'):
    parser.error('split band requires a separate list fixture')
if a.scroll is not None and (a.drop or a.single_click_open or not 40 <= a.scroll <= 2000):
    parser.error('scroll requires 40..2000 px/s and a separate fixture')
output = a.output.resolve()
if not str(output).startswith('/var/tmp/dpfm/') or output.exists():
    parser.error('output must be a fresh directory below /var/tmp/dpfm/')
output.mkdir(parents=True, mode=0o700)
run = output / 'run'
run.mkdir(mode=0o700)
home = output / 'home'
home.mkdir(mode=0o700)
(home / 'folder').mkdir()
(home / 'file2.txt').write_bytes(b'second file')
(home / 'file10.txt').write_bytes(b'tenth file')
moving = a.drop in ('folder', 'multiple', 'split')
returns = a.drop in ('background', 'self', 'return-file')
journal = output/'state/hics-fm/undo.jsonl'
if a.drop == 'conflict':
    (home/'folder/file2.txt').write_bytes(b'existing')
if a.scroll:
    config = output/'config/hics-fm'
    config.mkdir(parents=True)
    (config/'config.toml').write_text(f'version = 1\n[interaction]\nautoscroll_max_px_s = {a.scroll}\n')
    for index in range(200):
        (home/f'row-{index:03}.txt').touch()
if a.drop == 'split' and a.view_mode != 'list':
    parser.error('split drop uses the paired list fixture')
if a.split_band or a.drop == 'split':
    config = output/'config/hics-fm'
    config.mkdir(parents=True)
    (config/'views.json').write_text(json.dumps({
        'version': 1, 'views': {},
        'global': {'mode': 'icons', 'scroll': None, 'secondarySort': 0, 'showHidden': False,
                   'sortDescending': False, 'sortField': 2, 'used': 0, 'widths': [0]*4, 'zoom': 0},
        'paneSession': {'split': home.as_uri(), 'use_modes': False, 'trees': {}}
    }))
binary, module, prefix = (p.resolve(strict=True) for p in (a.binary, a.module, a.weston_prefix))
qt = validate_runtime(a.qt_wayland_runtime.resolve(strict=True))
state_path = output / 'state.json'
control = run / 'input'
client = run / 'driver'
if len(str(control).encode()) >= 108 or len(str(client).encode()) >= 108:
    parser.error('output path too long for Unix input sockets')
env = dict(PATH='/usr/bin:/bin', LANG='C.UTF-8', HOME=str(home),
           CUDA_CACHE_PATH=str(output/'cache'/'cuda'),
           QT_FFMPEG_DECODING_HW_DEVICE_TYPES=',', QT_FFMPEG_ENCODING_HW_DEVICE_TYPES=',',
           XDG_RUNTIME_DIR=str(run), WAYLAND_DISPLAY='private-native-background',
           XDG_CONFIG_HOME=str(output/'config'), XDG_DATA_HOME=str(output/'data'),
           XDG_CACHE_HOME=str(output/'cache'), XDG_STATE_HOME=str(output/'state'),
           DBUS_SESSION_BUS_ADDRESS='unix:path='+str(output/'absent-session-bus'),
           DBUS_SYSTEM_BUS_ADDRESS='unix:path='+str(output/'absent-system-bus'),
           QT_QPA_PLATFORM='wayland', QT_QPA_PLATFORMTHEME='', QT_QUICK_BACKEND='software',
           QT_WAYLAND_DISABLE_WINDOWDECORATION='1', QT_FORCE_STDERR_LOGGING='1',
           HICS_FM_SMOKE_NATIVE_BACKGROUND='1', HICS_FM_NATIVE_INPUT_STATE=str(state_path),
           HICS_FM_NATIVE_SINGLE_CLICK='1' if a.single_click_open else '0',
           HICS_FM_NATIVE_VIEW_MODE=a.view_mode,
           HICS_FM_NATIVE_MOVE_ROWS='2' if a.drop == 'multiple' else '1' if moving else '0',
           HICS_FM_NATIVE_INPUT_SOCKET=str(control), HICS_FM_SMOKE_OUTPUT=str(output/'frame.png'),
           HICS_FM_NATIVE_SCROLL='1' if a.scroll else '0', HICS_FM_EXPECTED_ROWS='203' if a.scroll else '3', WAYLAND_DEBUG='1',
           LD_LIBRARY_PATH=str(prefix/'lib')+':'+str(prefix/'lib/weston')+':'+qt.library_path,
           QT_QPA_PLATFORM_PLUGIN_PATH=str(qt.qpa_platform_plugin_path))
if a.qt_input_trace:
    env['QT_LOGGING_RULES'] = ';'.join(category+'=true' for category in (
        'qt.quick.handler.dispatch', 'qt.quick.pointer', 'qt.quick.pointer.localization',
        'qt.quick.mouse.target', 'qt.quick.mouse', 'qt.quick.handler.tap'))
modules = list((prefix/'lib/libweston-15').glob('*.so')) + list((prefix/'lib/weston').glob('*.so'))
# Kiosk hides the receiving surface when a foreign source is mapped.
shell = 'desktop-shell.so' if a.drop == 'external-source' else 'kiosk-shell.so'
if a.drop == 'external-source':
    modules.extend(prefix/'lib/weston'/name for name in ('weston-desktop-shell', 'weston-keyboard'))
env['WESTON_MODULE_MAP'] = ';'.join(p.name+'='+str(p) for p in modules)
sha = lambda p: hashlib.sha256(p.read_bytes()).hexdigest()
result = dict(status='running', qtInputTrace=a.qt_input_trace, viewMode=a.view_mode, mode='pending-open-cancellation' if a.single_click_open else 'background-selection-clearing',
              assertions=['native row selection', 'native background clears selection'] + (['pending open observed', 'background cancels pending open'] if a.single_click_open else []), scope='Controlled custom Weston15 input module, real wl_pointer protocol to actual hics root; not host Hyprland or physical hardware acceptance',
              appSha256=sha(binary), moduleSha256=sha(module), westonSha256=sha(prefix/'bin/weston'), snapshots=[], commands=[])
process = None
peer = None
sock = socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM)

def wait_state(predicate, seconds=5):
    deadline = time.monotonic()+seconds
    latest = None
    while time.monotonic() < deadline:
        if process.poll() is not None:
            raise AssertionError(f'private compositor exited {process.returncode}; inspect session.log')
        try:
            latest = json.loads(state_path.read_text())
            if predicate(latest):
                result['snapshots'].append(latest)
                return latest
        except FileNotFoundError:
            pass
        select.select([], [], [], .005)
    raise AssertionError(f'timed out waiting for app state; last={latest}')

def command(text):
    sock.sendto(text.encode(), str(control))
    reply = sock.recv(4096).decode()
    result['commands'].append(dict(command=text, reply=reply))
    assert reply.startswith('OK '), reply

try:
    sock.bind(str(client))
    sock.settimeout(2)
    with (output/'session.log').open('w') as log:
        process = subprocess.Popen([str(prefix/'bin/weston'), '--backend=headless', '--renderer=pixman', '--fake-seat',
            f'--shell={shell}', '--width=1100', '--height=760', '--idle-time=0', '--no-config',
            '--socket=private-native-background', '--modules='+str(module), '--', str(binary), '--smoke-test'],
            env=env, stdout=log, stderr=log, start_new_session=True)
        ready = wait_state(lambda s: s['selectedCount'] == 0 and s['pendingOpenRow'] < 0)
        fixture_check(ready['singleClickOpen'] == a.single_click_open, invariant='app fixture mode differs from driver mode')
        fixture_check(ready['viewMode'] == a.view_mode, invariant='app projection differs from requested projection')
        fixture_check(control.is_socket(), invariant='custom input module socket absent')
        if a.split_band:
            result.update(mode='split-band', assertions=['two panes', 'three selected in source', 'band still active'])
            ready = wait_state(lambda s: s['backgroundX'] < 550)
            x = ready['rowX']
            def point(x, y):
                command(f"move {ready['pid']} {x} {y}")
            point(x, ready['backgroundY'] - 180)
            command('button 1')
            point(x + 30, ready['backgroundY'] - 240)
            wait_state(lambda s: s['bandActive'])
            point(970, ready['rowY'])
            wait_state(lambda s: s['selectedCount'] == 3 and s['bandActive'])
            # Capture before release for manual inspection of the divider and peer.
        elif a.scroll:
            result.update(mode='band-scroll', assertions=['configured limit', 'proportional speed',
                'selection across recycled delegates', 'stop in centre', 'reverse', 'release'])
            ready = wait_state(lambda s: s['scrollLimit'] == a.scroll and s['gapY'] > s['rowY'])
            def point(x, y):
                command(f"move {ready['pid']} {x} {y}")
            x = ready['rowX']
            point(x, ready['gapY'])
            command('button 1')
            point(x + 2, ready['gapY'] + 1)
            wait_state(lambda s: s['elapsed'] > ready['elapsed'] + 40)
            point(x + 24, ready['gapY'] + 35)
            wait_state(lambda s: s['bandActive'])
            # Selecting the first items shrinks the viewport to show the footer.
            pane = wait_state(lambda s: s['backgroundY'] < ready['backgroundY'])
            point(x + 90, pane['backgroundY'] - 18)
            slow = wait_state(lambda s: 0 < s['edgeSpeed'] < a.scroll and s['scrollY'] > 0)
            point(x + 90, pane['backgroundY'] + 4)
            fast = wait_state(lambda s: s['edgeSpeed'] == a.scroll and s['scrollY'] > slow['scrollY'] + min(1300, a.scroll))
            assert fast['selectedCount'] > slow['selectedCount'], (slow,fast)
            point(x + 90, 400)
            stopped = wait_state(lambda s: not s['edgeSpeed'] and s['bandActive'])
            later = wait_state(lambda s: s['elapsed'] > stopped['elapsed']+120)
            assert abs(later['scrollY'] - stopped['scrollY']) < 1, (stopped,later)
            point(x + 90, ready['rowY'] - 25)
            wait_state(lambda s: s['edgeSpeed'] < 0 and s['scrollY'] < stopped['scrollY'])
            command('button 0')
            wait_state(lambda s: not s['bandActive'] and not s['edgeSpeed'])
        elif a.drop == 'external-source':
            result.update(mode="wayland-file-drop-external-source", assertions=["separate GTK drag source", "text/uri-list request", "product receives external drop", "source preserved", "verified disk result"])
            src = output/'foreign-drop.txt'
            src.write_bytes(b'foreign drop source')
            stamp = src.stat().st_ino
            peer = subprocess.Popen([sys.executable, '-B', str(Path(__file__).with_name('native-drop-source.py')), str(output)],
                                    env=dict(env, HICS_NATIVE_SOURCE=str(src)), stdout=log, stderr=log)
            wait_state(lambda s: (output/'mapped').exists())
            # GTK's map signal can precede the compositor's first scene rebuild.
            def mapped_source(_):
                fixture_check(peer.poll() is None, invariant='GTK source exited before input')
                text = f"move {peer.pid} 160 80"
                sock.sendto(text.encode(), str(control))
                reply = sock.recv(4096).decode()
                result['commands'].append(dict(command=text, reply=reply))
                if reply.startswith("ERROR surface PID not uniquely mapped matches=0 "):
                    return False
                fixture_check(reply.startswith("OK "), invariant=reply)
                return True
            wait_state(mapped_source)
            command('button 1')
            wait_state(lambda s: (output/'pressed').exists())
            command(f"move {peer.pid} 220 100")
            wait_state(lambda s: (output/'drag-begin').exists())
            command(f"move {ready['pid']} {ready['rowX']} {ready['rowY']}")
            wait_state(lambda s: s['dropUri'].endswith('/folder') and not s['dropPending'])
            wait_state(lambda s: (output/'frame.png.drag.png').exists())
            command('button 0')
            wait_state(lambda s: not s['dropUri'] and not s['dropReason'])
            dst = home/'folder'/src.name
            wait_state(lambda s: dst.is_file() and dst.read_bytes() == src.read_bytes())
            fixture_check(dst.stat().st_ino, '!=', stamp)
            fixture_check((output/'drag-end').exists(), invariant='GTK external drag did not finish')
            fixture_check(peer.wait(timeout=4) == 0, invariant='external GTK source failed')
            fixture_check(src.read_bytes() == b'foreign drop source' and src.stat().st_ino == stamp)
        elif a.drop:
            result.update(mode="wayland-file-drop-"+a.drop, assertions=["native start_drag", "copy-only transport", "same-FS move" if moving else "source preserved", "verified disk result"])
            src = home/'file2.txt'
            dst = home/'folder/file2.txt'
            stamp = src.stat().st_ino
            second_stamp = (home/'file10.txt').stat().st_ino
            before = journal.read_bytes() if journal.exists() else b''
            def move(x,y):
                command(f"move {ready['pid']} {x} {y}")
            x, y = ready['sourceX'], ready['sourceY']
            if a.drop == 'self':
                x, y = ready['rowX'], ready['rowY']
            assert x > 0 and y > 0, ready
            if a.drop == 'split':
                ready = wait_state(lambda s: s['backgroundX'] < 550)
                x, y = ready['sourceX'], ready['sourceY']
            if a.drop=='multiple':
                move(ready['backgroundX'],ready['backgroundY']-140)
                command('button 1')
                move(x-120, ready["backgroundY"]-180)
                wait_state(lambda s: s["elapsed"] > ready["elapsed"]+70)
                move(x-150,y+90)
                wait_state(lambda s: s["elapsed"] > ready["elapsed"]+135)
                move(x-180,y)
                wait_state(lambda s: s['selectedCount'] == 2)
                command('button 0')
                ready = wait_state(lambda s: s['selectedCount'] == 2 and s['backgroundY'] < ready['backgroundY'])
                x, y = ready['sourceX'], ready['sourceY']
            move(x, y)
            command('button 1')
            move(x + 2, y)
            wait_state(lambda s: s['elapsed'] > ready['elapsed']+40)
            fixture_check('.start_drag(', 'not in', (output/'session.log').read_text())
            move(x + 26, y)
            wait_state(lambda s: '.start_drag(' in (output/'session.log').read_text())
            if a.drop == 'external':
                peer = subprocess.Popen([sys.executable, '-B', str(Path(__file__).with_name('native-drop-peer.py')), str(output)],
                                        env=env, stdout=log, stderr=log)
                wait_state(lambda s: (output/'mapped').exists())
                def enter_peer(state):
                    sock.sendto(f"move {peer.pid} 240 180".encode(), str(control))
                    reply = sock.recv(256)
                    return reply.startswith(b'OK') and (output/'entered').exists()
                wait_state(enter_peer)
            elif a.drop == 'split':
                # Equal panes in the 1100 px fixture. Cross the divider, then
                # let the second DropArea render before releasing the pointer.
                move(ready['rowX'] + 426, ready['rowY'])
                crossed = wait_state(lambda s: not s['dropUri'] and not s['dropReason'])
                wait_state(lambda s: s['elapsed'] > crossed['elapsed'] + 90)
            elif a.drop == 'cancel':
                move(ready['rowX'],ready['rowY'])
                wait_state(lambda s: s['dropUri'].endswith('/folder'))
                move(200, 30)
                wait_state(lambda s: not s['dropUri'])
            elif a.drop == 'file':
                move(x, y + ready['sourceY'] - ready['rowY'])
                wait_state(lambda s: bool(s['dropReason']) and not s['dropUri'])
            elif a.drop in ('self', 'return-file'):
                move(x+5,y)
                wait_state(lambda s: s['dropReturning'] and not s['dropReason'])
            elif a.drop == 'background':
                move(ready['backgroundX'],ready['backgroundY']-140)
                wait_state(lambda s: s['dropUri'].endswith('/home'))
            else:
                move(ready['rowX'],ready['rowY'])
                wait_state(lambda s: s['dropUri'].endswith('/folder'))
            if returns:
                wait_state(lambda s: s['dropReturning'] and not s['dropReason'])
            if a.drop in ('folder', 'multiple', 'conflict'):
                wait_state(lambda s: s['dropMode'] == 'move' and not s['dropPending'])
            if a.drop == 'replaced':
                (home/'folder').rename(output/'original-folder')
                (home/'folder').mkdir()
                wait_state(lambda s: bool(s['dropReason']) and not s['dropUri'])
                move(ready['rowX']+8,ready['rowY'])
                wait_state(lambda s: bool(s['dropReason']) and not s['dropUri'])
            if a.drop in ('file','folder','multiple','background','self','replaced'):
                wait_state(lambda s: (output/'frame.png.drag.png').exists())
            command('button 0')
            wait_state(lambda s: not s['dropUri'] and not s['dropReason'])
            if a.drop == 'external':
                fixture_check(peer.wait(timeout=4)==0, invariant='external receiver failed')
                fixture_check((output/'received').read_bytes().splitlines(), '==', [src.as_uri().encode()])
            if returns or a.drop == 'cancel':
                final = wait_state(lambda s: not s['dropPending'] and s['pasteJobsIdle'] and not s['dropUri'])
                fixture_check(not final['lastDropReason'] and not final['pasteError'] and not final['anyModalOpen'])
                fixture_check(final['dropSerial'], '==', ready['dropSerial'])
                fixture_check(not final['lastDropGate'] and not final['pendingTransfer'])
                fixture_check(journal.read_bytes() if journal.exists() else b'', '==', before)
            if a.drop == 'conflict':
                wait_state(lambda s: s['dropSerial'] > ready['dropSerial'] and
                           (s['pasteError'] or s['anyModalOpen']))
                fixture_check(dst.read_bytes(), '==', b'existing')
            if moving:
                wait_state(lambda s: dst.is_file() and dst.read_bytes() == b'second file')
                if a.drop=='multiple':
                    second = home/'folder/file10.txt'
                    wait_state(lambda s: second.is_file() and second.read_bytes()==b'tenth file')
                    fixture_check(second.stat().st_ino, '==', second_stamp)
                    fixture_check(not (home/'file10.txt').exists())
                fixture_check(dst.stat().st_ino, '==', stamp)
                wait_state(lambda s: s['pasteJobsIdle'] and s['lastDropGate'].get('mode') == 'move'
                           and s['visibleRows'] == (1 if a.drop == 'multiple' else 2)
                           and not src.exists() and journal.exists())
                records = [json.loads(line) for line in journal.read_bytes()[len(before):].splitlines()]
                committed = {r['op'] for r in records if r['k'] == 'op.commit'}
                fixture_check(any(r['k'] == 'step.done' and r['op'] in committed
                                  and r.get('created') == dst.as_uri() for r in records))
            else:
                fixture_check(src.read_bytes()==b'second file' and src.stat().st_ino==stamp)
        else:
            command(f"move {ready['pid']} {ready['rowX']} {ready['rowY']}")
            command('button 1')
            command('button 0')
            selected = wait_state(lambda s: s['elapsed'] > ready['elapsed'] and s['selectedCount'] == 1 and (s['pendingOpenRow'] == 0 if a.single_click_open else s['pendingOpenRow'] < 0), seconds=1)
            command(f"move {ready['pid']} {selected['backgroundX']} {selected['backgroundY']-140}")
            command('button 1')
            command('button 0')
            cleared = wait_state(lambda s: s['elapsed'] > selected['elapsed'] and s['selectedCount'] == 0 and s['pendingOpenRow'] < 0, seconds=1)
            final = wait_state(lambda s: s['elapsed'] > cleared['elapsed']+ready['doubleClickInterval']+100, seconds=2)
            assert final['location'] == ready['location'] and final['selectedCount'] == 0 and final['pendingOpenRow'] < 0, final
        state_path.with_suffix('.json.finish').touch()
        status = process.wait(timeout=5)
        assert status == 0, f'Weston exit {status}'
    text = (output/'session.log').read_text()
    fixture_check('PASS: controlled native background input fixture completed', 'in', text)
    fixture_check('wl_pointer' in text and '.button(' in text, invariant='missing actual pointer protocol trace')
    fixture_check('hics-fm-qml:' not in text and 'hics-fm-app: GUI exited' not in text)
    fixture_check((output/'frame.png').read_bytes().startswith(b'\x89PNG\r\n\x1a\n'), invariant='missing actual app PNG frame')
    result['frameSha256'] = sha(output/'frame.png')
    result['status'] = 'passed'
    if a.split_band:
        fixture_check('.start_drag(', 'not in', text)
        print('PASS native split selection, inspect the divider and peer in frame.png')
    elif a.scroll:
        fixture_check('.start_drag(', 'not in', text)
        print('PASS native band scrolling', a.view_mode, a.scroll, fast['selectedCount'])
    elif a.drop:
        fixture_check(re.search(r'wl_data_device#\d+\.start_drag\(wl_data_source#\d+, wl_surface#\d+, wl_surface#\d+,', text), invariant='missing native drag icon surface')
        fixture_check('.offer("text/uri-list")' in text, invariant='missing file URI offer')
        if a.drop == 'external':
            fixture_check('.receive("text/uri-list",' in text, invariant='GTK did not request the URI list')
        if a.drop == 'external-source':
            fixture_check((output/'drag-end').exists(), invariant='GTK drag source did not complete')
            fixture_check('.receive("text/uri-list",' in text, invariant='product did not request the GTK URI list')
        expected_home = ['folder'] if a.drop == 'multiple' else ['file10.txt','folder'] if moving else ['file10.txt','file2.txt','folder']
        fixture_check(sorted(p.name for p in home.iterdir()), '==', expected_home)
        fixture_check(sorted(p.name for p in (home/'folder').iterdir()), '==', ['file10.txt','file2.txt'] if a.drop=='multiple' else ['file2.txt'] if a.drop in ('folder','split','conflict') else ['foreign-drop.txt'] if a.drop=='external-source' else [])
        if a.drop == 'replaced':
            fixture_check(not list((output/'original-folder').iterdir()))
        if a.drop == 'external-source':
            fixture_check(src.stat().st_ino==stamp and src.read_bytes()==b'foreign drop source')
        elif moving:
            fixture_check(not src.exists() and dst.stat().st_ino == stamp)
        else:
            fixture_check(src.stat().st_ino==stamp and src.read_bytes()==b'second file')
        if returns or a.drop == 'cancel':
            fixture_check(journal.read_bytes() if journal.exists() else b'', '==', before)
        fixture_check((home/('folder/file10.txt' if a.drop=='multiple' else 'file10.txt')).read_bytes(), '==', b'tenth file')
        print("PASS native Wayland drag", a.drop, a.view_mode)
    elif a.single_click_open:
        print('PASS: actual root received native row click, background cancelled observed pending open and cleared selection')
    else:
        print('PASS: actual root received native row click and background cleared selection; single-click opening disabled')
except BaseException as error:
    result['status'] = 'failed'
    result['error'] = dict(type=type(error).__name__, message=str(error))
    try:
        result['lastAppState'] = json.loads(state_path.read_text())
    except (OSError, ValueError) as state_error:
        result['lastAppStateError'] = str(state_error)
    raise
finally:
    if peer is not None and peer.poll() is None:
        peer.kill()
        peer.wait(timeout=3)
    result['cleanupSignal'] = None
    if process is not None and process.poll() is None:
        result['cleanupSignal'] = 'SIGTERM'
        os.killpg(process.pid, signal.SIGTERM)
        try:
            process.wait(timeout=5)
        except subprocess.TimeoutExpired:
            result['cleanupSignal'] = 'SIGKILL'
            os.killpg(process.pid, signal.SIGKILL)
            process.wait(timeout=5)
    result['process'] = dict(pid=process.pid, returncode=process.poll(), terminal=process.poll() is not None) if process is not None else dict(started=False, terminal=True)
    sock.close()
    (output/'result.json').write_text(json.dumps(result, indent=2)+'\n')
