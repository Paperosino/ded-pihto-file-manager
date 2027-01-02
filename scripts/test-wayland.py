#!/usr/bin/env python3
"""REQ-UX-023 native Wayland acceptance: real compositors, product runtime and application routes.

Uses only private disk-backed fixtures:
  * X11/no-session refusal of the actual application;
  * policy component gate on a private headless labwc (Clipboard + PRIMARY) with a real stock-Qt peer
    and the validated private Qt Wayland runtime;
  * actual application foreign clipboard Paste on private headless Weston
    (keyboard copy and context-menu cut) with real bytes and committed journals;
  * policy component gate on a private nested Hyprland (outer labwc headless, inner Hyprland)
    with a real stock-Qt peer, real pointer/PRIMARY routing and the product runtime;
  * actual application filename paste route (offscreen, own immutable publication).

All executables/fixtures live in the operator-provided disk directories below; missing fixtures
fail explicitly (they are never silently skipped).
"""
from fixture_checks import fixture_check
import argparse
import hashlib
import json
import os
from pathlib import Path
import select
import shutil
import signal
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[1]
TMP = Path('/var/tmp/dpfm/tmp')
WESTON_PREFIX = Path('/var/tmp/dpfm/native-clipboard-v2-deps/weston/usr')
LABWC = Path('/var/tmp/dpfm/primary-compositor-deps/labwc-build/labwc')
LABWC_MANIFEST = Path('/var/tmp/dpfm/primary-compositor-deps/labwc-manifest.json')
LABWC_LIB = Path('/var/tmp/dpfm/primary-compositor-deps/root/usr/lib')
VIRTUAL_POINTER = Path('/var/tmp/dpfm/native-v2-tools/virtual-pointer/virtual-pointer')
VIRTUAL_KEYBOARD = Path('/var/tmp/dpfm/native-v2-tools/virtual-keyboard/virtual-keyboard')
QT_RUNTIME = Path('/var/tmp/dpfm/hics-qt-wayland-v2-6.12.1/runtime')
STOCK_PLUGINS = Path('/usr/lib/qt6/plugins/platforms')
HYPRLAND = Path('/usr/bin/Hyprland')

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('--binary', type=Path, required=True)
parser.add_argument('--output', type=Path, required=True)
a = parser.parse_args()

binary = a.binary.resolve(strict=True)
output = a.output.resolve()
if output.exists():
    parser.error('output must be absent')
if subprocess.run(['findmnt', '-n', '-o', 'FSTYPE', '-T', str(output.parent)], capture_output=True, text=True).stdout.strip() in ('tmpfs', 'ramfs', 'devtmpfs'):
    parser.error('disk-backed output required')
for required in (WESTON_PREFIX / 'bin/weston', LABWC, LABWC_MANIFEST, LABWC_LIB, VIRTUAL_POINTER, VIRTUAL_KEYBOARD,
                 QT_RUNTIME / 'manifest.json', STOCK_PLUGINS, HYPRLAND):
    fixture_check(required.exists(), invariant=f'missing native Wayland fixture {required}')
TMP.mkdir(parents=True, exist_ok=True)
if subprocess.run(['findmnt', '-n', '-o', 'FSTYPE', '-T', str(TMP)], capture_output=True, text=True).stdout.strip() in ('tmpfs', 'ramfs', 'devtmpfs'):
    parser.error('disk TMPDIR /var/tmp/dpfm/tmp required by the private Wayland fixtures')
output.mkdir(mode=0o700)

sha = lambda path: hashlib.sha256(path.read_bytes()).hexdigest()
result = dict(status='running', appSha256=sha(binary), steps={}, tools={})
record = output / 'result.json'

def write_result():
    record.write_text(json.dumps(result, indent=2) + '\n')

def run(argv, log, env=None, timeout=180, cwd=None):
    environment = dict(os.environ if env is None else env)
    environment['TMPDIR'] = str(TMP)
    environment.setdefault('PATH', '/usr/bin:/bin')
    with open(log, 'wb') as out:
        proc = subprocess.run(argv, stdout=out, stderr=subprocess.STDOUT, env=environment, timeout=timeout, cwd=cwd)
    return proc.returncode

def check_result_json(path, status_key='status', wanted='passed', marker=None):
    data = json.loads(Path(path).read_text())
    fixture_check(data.get(status_key), '==', wanted, invariant=f'{path} status')
    if marker is not None:
        fixture_check(marker in Path(path).read_text(), invariant=f'{path} marker {marker}')
    return data

try:
    # 1. X11 and non-Wayland refusal of the actual application.
    refusal = output / 'refusal'
    refusal.mkdir(mode=0o700)
    base_env = dict(PATH='/usr/bin:/bin', HOME=str(refusal / 'home'), XDG_RUNTIME_DIR=str(refusal / 'run'),
                    XDG_CONFIG_HOME=str(refusal / 'config'), XDG_CACHE_HOME=str(refusal / 'cache'),
                    XDG_DATA_HOME=str(refusal / 'data'), XDG_STATE_HOME=str(refusal / 'state'),
                    TMPDIR=str(refusal / 'tmp'), DBUS_SESSION_BUS_ADDRESS='unix:path=' + str(refusal / 'absent'))
    for d in ('home', 'run', 'config', 'cache', 'data', 'state', 'tmp'):
        (refusal / d).mkdir(mode=0o700, parents=True)
    x11_env = dict(base_env, DISPLAY=':99', QT_QPA_PLATFORM='xcb')
    code = run([str(binary), '--smoke-test'], refusal / 'x11.log', x11_env, timeout=20)
    x11_text = (refusal / 'x11.log').read_text(errors='replace')
    fixture_check(code != 0, invariant='X11 QPA must be refused')
    fixture_check('X11 platform is not supported' in x11_text and 'requires Wayland' in x11_text,
                  invariant='X11 refusal diagnostic')
    print('PASS wayland x11-refused', flush=True)
    result['steps']['x11-refused'] = dict(code=code, log=str(refusal / 'x11.log'))
    nosession_env = dict(base_env, DISPLAY=':99')
    code = run([str(binary), '--smoke-test'], refusal / 'no-session.log', nosession_env, timeout=20)
    text = (refusal / 'no-session.log').read_text(errors='replace')
    fixture_check(code != 0, invariant='session without Wayland must be refused')
    fixture_check('Wayland session required' in text, invariant='no-Wayland-session diagnostic')
    print('PASS wayland no-session-refused', flush=True)
    result['steps']['no-session-refused'] = dict(code=code, log=str(refusal / 'no-session.log'))
    write_result()

    # 2. Build the current policy probe and the independent stock-Qt peer from this checkout.
    probe_build = output / 'probe-build'
    code = run(['cmake', '-G', 'Ninja', '-S', str(ROOT / 'tooling/filename-paste-policy'), '-B', str(probe_build)], output / 'probe-configure.log')
    fixture_check(code == 0, invariant='policy probe configure')
    code = run(['cmake', '--build', str(probe_build), '--target', 'filename-paste-native-peer', '-j2'], output / 'probe-build.log')
    fixture_check(code == 0, invariant='policy probe build')
    probe_bin = probe_build / 'filename-paste-native-peer'
    fixture_check(probe_bin.is_file(), invariant='policy probe executable')
    peer_bin = output / 'native-clipboard-peer'
    pkg = subprocess.check_output(['pkg-config', '--cflags', '--libs', 'Qt6Gui', 'Qt6Core', 'wayland-client'], text=True).split()
    code = run(['c++', '-std=c++23', '-fPIC', str(ROOT / 'scripts/native-clipboard-peer.cpp'), '-o', str(peer_bin), *pkg], output / 'peer-build.log')
    fixture_check(code == 0, invariant='stock peer build')
    result['tools'] = dict(probeSha256=sha(probe_bin), peerSha256=sha(peer_bin), appSha256=sha(binary),
                           runtimeManifestSha256=sha(QT_RUNTIME / 'manifest.json'),
                           labwcSha256=sha(LABWC), westonSha256=sha(WESTON_PREFIX / 'bin/weston'))
    write_result()

    # 3. Private headless labwc: real stock peer -> product policy (Clipboard + PRIMARY).
    policy_out = output / 'policy-labwc'
    env = dict(os.environ, TMPDIR=str(TMP))
    code = run([sys.executable, '-B', str(ROOT / 'scripts/native-filename-clipboard-smoke.py'),
                '--probe', str(probe_bin), '--peer', str(peer_bin),
                '--qt-wayland-runtime', str(QT_RUNTIME), '--stock-platform-plugins', str(STOCK_PLUGINS),
                '--output', str(policy_out), '--mode', 'all', '--backend', 'labwc',
                '--labwc', str(LABWC), '--labwc-manifest', str(LABWC_MANIFEST),
                '--labwc-library-path', str(LABWC_LIB),
                '--virtual-pointer', str(VIRTUAL_POINTER), '--virtual-keyboard', str(VIRTUAL_KEYBOARD)],
               output / 'policy-labwc.log', env, timeout=180)
    fixture_check(code == 0, invariant='labwc native policy gate exit')
    data = check_result_json(policy_out / 'result.json')
    modes = {c.get('mode') for c in data.get('cases', [])}
    fixture_check({'clipboard', 'primary'} <= modes, invariant='labwc policy must cover clipboard and primary')
    print('PASS wayland labwc policy clipboard+primary', flush=True)
    result['steps']['policy-labwc'] = dict(sha256=data.get('sha256'), cases=len(data.get('cases', [])), log=str(output / 'policy-labwc.log'))
    write_result()

    # 4. Actual application on private headless Weston with the validated runtime and real stock peer.
    for name, cut, trigger, marker in (
        ('app-copy-keyboard', False, 'keyboard', 'PASS foreign GUI Paste'),
        ('app-cut-context', True, 'context', 'PASS foreign GUI Paste'),
    ):
        weston_out = output / name
        args = [sys.executable, '-B', str(ROOT / 'scripts/gui-foreign-paste-smoke.py'),
                '--weston-prefix', str(WESTON_PREFIX), '--binary', str(binary),
                '--peer-binary', str(peer_bin), '--qt-wayland-runtime', str(QT_RUNTIME),
                '--trigger', trigger, '--raw-uri', '--protocol-log', '--output', str(weston_out)]
        if cut:
            args.append('--cut')
        code = run(args, output / (name + '.log'), env, timeout=180)
        fixture_check(code == 0, invariant=f'{name} exit')
        session_text = (weston_out / 'session.log').read_text(errors='replace')
        fixture_check(marker in session_text, invariant=f'{name} product marker')
        data = check_result_json(weston_out / 'result.json')
        fixture_check(data.get('rawUriReceived') is True, invariant=f'{name} raw URI transport')
        fixture_check(data.get('peerUsesStockQt') is True, invariant=f'{name} independent stock peer')
        fixture_check(data.get('qtWaylandRuntime', {}).get('api') == 'hics_wayland_clipboard_receive_v2', invariant=f'{name} validated runtime')
        print(f'PASS wayland weston app foreign paste {trigger} {"cut" if cut else "copy"}', flush=True)
        result['steps'][name] = dict(appSha256=data.get('appSha256'), log=str(output / (name + '.log')))
        write_result()

    # 5. Actual application filename paste route (offscreen own immutable publication).
    filename_out = output / 'filename-paste'
    code = run([sys.executable, '-B', str(ROOT / 'scripts/filename-paste-smoke.py'), '--binary', str(binary),
                '--output', str(filename_out)], output / 'filename-paste.log', env, timeout=240)
    fixture_check(code == 0, invariant='filename paste smoke exit')
    data = check_result_json(filename_out / 'result.json', wanted='pass')
    fixture_check(len(data.get('cases', [])) == 3 and all(c.get('status') == 'pass' for c in data.get('cases', [])), invariant='filename paste cases')
    print('PASS wayland app filename paste route', flush=True)
    result['steps']['filename-paste'] = dict(log=str(output / 'filename-paste.log'))
    write_result()

    # 6. Private nested Hyprland: real stock peer -> product policy (Clipboard + PRIMARY).
    hy_root = Path(tempfile.mkdtemp(prefix='h', dir='/var/tmp'))  # short XDG_RUNTIME_DIR for Hyprland IPC socket limit
    procs = []
    logs = []
    def launch(name, argv, env, pipe=False):
        log = open(hy_root / (name + '.log'), 'wb')
        logs.append(log)
        proc = subprocess.Popen(argv, env=env, stdin=subprocess.PIPE if pipe else subprocess.DEVNULL,
                                stdout=subprocess.PIPE if pipe else log, stderr=log, start_new_session=True)
        procs.append(proc)
        return proc
    def stop(proc):
        if proc.poll() is None:
            try: os.killpg(proc.pid, signal.SIGTERM)
            except ProcessLookupError: pass
            try: proc.wait(timeout=3)
            except subprocess.TimeoutExpired:
                try: os.killpg(proc.pid, signal.SIGKILL)
                except ProcessLookupError: pass
                proc.wait()
    try:
        for d in ('home', 'run', 'config', 'cache', 'data', 'state'):
            (hy_root / d).mkdir(mode=0o700)
        (hy_root / 'config/rc.xml').write_text('<labwc_config><core><primarySelection>yes</primarySelection></core></labwc_config>\n')
        (hy_root / 'hyprland.conf').write_text(
            'monitor = WAYLAND-1, 1280x720@60, 0x0, 1\n'
            'misc:disable_hyprland_logo = true\nmisc:disable_splash_rendering = true\n'
            'misc:disable_autoreload = true\nmisc:disable_update_check = true\n'
            'ecosystem:no_update_news = true\nrender:explicit_sync = 0\n'
            'general:gaps_in = 0\ngeneral:gaps_out = 0\n')
        common = dict(PATH='/usr/bin:/bin', LANG='C.UTF-8', HOME=str(hy_root / 'home'),
                      XDG_RUNTIME_DIR=str(hy_root / 'run'), XDG_CONFIG_HOME=str(hy_root / 'config'),
                      XDG_CACHE_HOME=str(hy_root / 'cache'), XDG_DATA_HOME=str(hy_root / 'data'),
                      XDG_STATE_HOME=str(hy_root / 'state'), TMPDIR=str(TMP),
                      DBUS_SESSION_BUS_ADDRESS='unix:path=' + str(hy_root / 'absent'))
        lab_env = dict(common, WLR_BACKENDS='headless', WLR_HEADLESS_OUTPUTS='1', WLR_RENDERER='gles2',
                       LIBGL_ALWAYS_SOFTWARE='1', LD_LIBRARY_PATH=str(LABWC_LIB))
        launch('labwc', [str(LABWC), '-d', '-C', str(hy_root / 'config'), '-c', str(hy_root / 'config/rc.xml')], lab_env)
        deadline = time.monotonic() + 10
        while not (hy_root / 'run/wayland-0').exists():
            fixture_check(time.monotonic() < deadline, invariant='outer labwc Wayland readiness')
            time.sleep(0.05)
        outer_env = dict(lab_env, WAYLAND_DISPLAY='wayland-0')
        pointer = launch('pointer', [str(VIRTUAL_POINTER)], outer_env, pipe=True)
        keyboard = launch('keyboard', [str(VIRTUAL_KEYBOARD)], outer_env, pipe=True)
        for dev in (pointer, keyboard):
            line = dev.stdout.readline().decode().strip()
            fixture_check(line == 'ready', invariant='virtual input readiness')
        hy_env = dict(outer_env, HYPRLAND_CONFIG=str(hy_root / 'hyprland.conf'),
                      HYPRLAND_NO_SD_NOTIFY='1', HYPRLAND_NO_SD_VARS='1', HYPRLAND_NO_CRASHREPORTER='1',
                      AQ_DRM_DEVICES='/nonexistent')
        launch('hyprland', [str(HYPRLAND), '-c', str(hy_root / 'hyprland.conf')], hy_env)
        sig = None
        deadline = time.monotonic() + 15
        while time.monotonic() < deadline:
            directory = hy_root / 'run/hypr'
            entries = list(directory.iterdir()) if directory.exists() else []
            if entries and (entries[0] / '.socket.sock').exists():
                sig = entries[0].name
                break
            time.sleep(0.05)
        fixture_check(sig is not None, invariant='inner Hyprland IPC readiness')
        hypr_env = dict(common, HYPRLAND_INSTANCE_SIGNATURE=sig)
        def hyprctl(*args):
            return subprocess.run(['/usr/bin/hyprctl', *args], env=hypr_env, capture_output=True, text=True, timeout=5)
        inner_env = dict(common, WAYLAND_DISPLAY='wayland-1', QT_QPA_PLATFORM='wayland',
                         QT_QPA_PLATFORMTHEME='', QT_QUICK_BACKEND='software',
                         QT_WAYLAND_DISABLE_WINDOWDECORATION='1', QT_FORCE_STDERR_LOGGING='1')
        peer = launch('peer', [str(peer_bin)], dict(inner_env, QT_QPA_PLATFORM_PLUGIN_PATH=str(STOCK_PLUGINS)), pipe=True)
        probe = launch('probe', [str(probe_bin)], dict(inner_env, LD_LIBRARY_PATH=str(QT_RUNTIME / 'lib') + ':/usr/lib',
                         QT_QPA_PLATFORM_PLUGIN_PATH=str(QT_RUNTIME / 'plugins/platforms')), pipe=True)
        endpoints = {'peer': peer, 'probe': probe}
        buffers = {'peer': b'', 'probe': b''}
        def readline(name, timeout):
            end = time.monotonic() + timeout
            while b'\n' not in buffers[name]:
                remaining = end - time.monotonic()
                fixture_check(remaining > 0, invariant=f'hyprland {name} JSON deadline')
                ready, _, _ = select.select([endpoints[name].stdout], [], [], remaining)
                if not ready:
                    continue
                chunk = os.read(endpoints[name].stdout.fileno(), 65536)
                fixture_check(chunk, invariant=f'hyprland {name} alive')
                buffers[name] += chunk
            line, buffers[name] = buffers[name].split(b'\n', 1)
            return json.loads(line)
        def send(name, obj):
            endpoints[name].stdin.write((json.dumps(obj) + '\n').encode())
            endpoints[name].stdin.flush()
        def wait(name, predicate, timeout=10):
            end = time.monotonic() + timeout
            while True:
                event = readline(name, max(0.05, end - time.monotonic()))
                if predicate(event):
                    return event
        peer_ready = wait('peer', lambda e: e.get('ready'))
        fixture_check(peer_ready.get('platform') == 'wayland' and peer_ready.get('hicsClipboardExtension') is False, invariant='stock peer attestation')
        probe_ready = wait('probe', lambda e: e.get('ready'))
        fixture_check(probe_ready.get('nativeV2') is True, invariant='product runtime extension')
        pids = {'peer': peer_ready.get('pid'), 'probe': probe_ready.get('pid')}
        def outer(command):
            pointer.stdin.write((command + '\n').encode()); pointer.stdin.flush()
            time.sleep(0.15)
        def focus(name):
            send(name, {'op': 'show'})
            client = None
            deadline = time.monotonic() + 8
            while time.monotonic() < deadline:
                clients = json.loads(hyprctl('-j', 'clients').stdout or '[]')
                client = next((c for c in clients if c.get('pid') == pids[name] and c.get('mapped')), None)
                if client:
                    break
                time.sleep(0.05)
            fixture_check(client is not None, invariant=f'hyprland client {name}')
            time.sleep(0.2)
            x, y, w, h = client['at'][0], client['at'][1], client['size'][0], client['size'][1]
            outer(f'move {x + w - 8} {y + h - 8}')
            wait(name, lambda e: e.get('pointerEntered'), timeout=4)
            for _ in range(2):
                outer('button 272 1'); outer('button 272 0'); time.sleep(0.2)
            send(name, {'op': 'sync'})
            state = wait(name, lambda e: 'synchronized' in e)
            deadline = time.monotonic() + 4
            while not state.get('active') and time.monotonic() < deadline:
                time.sleep(0.1)
                send(name, {'op': 'sync'})
                state = wait(name, lambda e: 'synchronized' in e)
            fixture_check(state.get('active') is True, invariant=f'hyprland native focus {name}')
        checked = 0
        for mode in ('clipboard', 'primary'):
            focus('peer')
            send('peer', {'op': 'publishText', 'mode': mode, 'text': 'новое\r\nимя'})
            published = wait('peer', lambda e: e.get('published') or e.get('error'))
            fixture_check(published.get('owns') is True, invariant=f'hyprland peer owns {mode}')
            focus('probe')
            if mode == 'primary':
                send('probe', {'op': 'prepare', 'text': '.txt', 'cursor': 0})
            else:
                send('probe', {'op': 'prepare', 'text': 'old.txt', 'start': 0, 'end': 3, 'cursor': 3})
            wait('probe', lambda e: e.get('prepared'))
            send('probe', {'op': 'paste', 'mode': mode, 'expected': 'новое имя.txt'})
            wait('probe', lambda e: e.get('admitted'))
            completed = wait('probe', lambda e: e.get('completed'), timeout=10)
            fixture_check(completed.get('exact') is True and not completed.get('error'),
                          invariant=f'hyprland {mode} exact paste {completed}')
            checked += 1
        for name in ('probe', 'peer'):
            send(name, {'op': 'quit'}); wait(name, lambda e: e.get('quitting'))
        for name in ('probe', 'peer'):
            fixture_check(endpoints[name].wait(timeout=5) == 0, invariant=f'hyprland {name} clean exit')
        fixture_check(checked == 2, invariant='hyprland policy coverage')
        dest = output / 'hyprland'
        dest.mkdir(mode=0o700)
        for log in hy_root.glob('*.log'):
            shutil.copy2(log, dest / log.name)
        print('PASS wayland hyprland policy clipboard+primary', flush=True)
        result['steps']['policy-hyprland'] = dict(modes=['clipboard', 'primary'], log=str(dest))
        write_result()
    finally:
        for proc in reversed(procs):
            stop(proc)
        for log in logs:
            log.close()
        failed = output / 'hyprland-logs'
        failed.mkdir(mode=0o700, exist_ok=True)
        for log in hy_root.glob('*.log'):
            shutil.copy2(log, failed / log.name)
        shutil.rmtree(hy_root, ignore_errors=True)

    print('PASS wayland acceptance complete', flush=True)
    result['status'] = 'passed'
    write_result()
except BaseException as error:
    result['status'] = 'failed'
    result['error'] = repr(error)
    write_result()
    raise
