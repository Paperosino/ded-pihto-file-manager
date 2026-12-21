#!/usr/bin/env python3
"""Real host-Wayland drag from an independent GTK process into the product (REQ-OPS-147)."""
import argparse, importlib.util, json, os, shutil, signal, subprocess, sys, time
from pathlib import Path

root = Path(__file__).resolve().parents[1]
parser = argparse.ArgumentParser()
parser.add_argument('--binary', type=Path, required=True)
parser.add_argument('--output', type=Path, required=True)
parser.add_argument('--ws', type=int, default=99)
args = parser.parse_args()
if not str(args.output.resolve()).startswith('/var/tmp/dpfm/') or args.output.exists():
    raise SystemExit('fresh /var/tmp/dpfm output required')
out = args.output.resolve(); out.mkdir(parents=True, mode=0o700)
home = out/'home'; (home/'folder').mkdir(parents=True)
(home/'file2.txt').write_bytes(b'second file'); (home/'file10.txt').write_bytes(b'tenth file')
source = out/'foreign-drop'; source.write_bytes(b'\x89PNG\r\n\x1a\n')

def hypr(*a):
    return subprocess.check_output(['hyprctl', *a], text=True).strip()

def clients():
    return json.loads(hypr('clients', '-j'))

def addr_for(pid):
    for c in clients():
        if c.get('pid') == pid: return c['address']
    return ''

def eval_lua(text):
    subprocess.run(['hyprctl', 'eval', text], stdout=subprocess.DEVNULL,
                   stderr=subprocess.DEVNULL, check=False)

def active_workspace():
    workspace = json.loads(hypr('activeworkspace', '-j'))
    # Special/fullscreen placeholder workspaces may report id null; Hyprland's
    # focus selector accepts the unique workspace name as a fallback.
    return workspace.get('id', workspace.get('name'))

old_ws = active_workspace()
env = dict(PATH='/usr/bin:/bin', LANG='C.UTF-8', HOME=str(home),
           XDG_CONFIG_HOME=str(out/'config'), XDG_STATE_HOME=str(out/'state'),
           XDG_CACHE_HOME=str(out/'cache'), XDG_DATA_HOME=str(out/'data'),
           WAYLAND_DISPLAY=os.environ['WAYLAND_DISPLAY'], XDG_RUNTIME_DIR=os.environ['XDG_RUNTIME_DIR'],
           TMPDIR=os.environ.get('TMPDIR', '/var/tmp/dpfm/tmp'), QT_QPA_PLATFORM='wayland',
           HICS_FM_SMOKE_NATIVE_BACKGROUND='1', HICS_FM_NATIVE_INPUT_STATE=str(out/'state.json'),
           HICS_FM_NATIVE_VIEW_MODE='list', HICS_FM_EXPECTED_ROWS='3',
           HICS_FM_SMOKE_OUTPUT=str(out/'frame.png'))
product = srcpeer = None
try:
    product = subprocess.Popen([str(args.binary.resolve()), '--smoke-test'], env=env,
                               stdout=(out/'app.log').open('w'), stderr=subprocess.STDOUT, start_new_session=True)
    deadline = time.monotonic()+5
    paddr = ''
    while time.monotonic() < deadline and not (paddr := addr_for(product.pid)): time.sleep(.05)
    if not paddr: raise SystemExit('product window did not map')
    eval_lua(f'hl.dispatch(hl.dsp.window.move({{window="address:{paddr}", workspace="{args.ws}", follow=false}}))')
    eval_lua(f'hl.dispatch(hl.dsp.focus({{window="address:{paddr}"}}))')
    srcpeer = subprocess.Popen([sys.executable, '-B', str(root/'scripts/native-drop-source.py'), str(out)],
                               env=dict(env, HICS_NATIVE_HOST='1', HICS_NATIVE_SOURCE=str(source)),
                               stdout=(out/'source.log').open('w'), stderr=subprocess.STDOUT, start_new_session=True)
    deadline = time.monotonic()+5
    saddr = ''
    while time.monotonic() < deadline and not (saddr := addr_for(srcpeer.pid)): time.sleep(.05)
    if not saddr: raise SystemExit('source window did not map')
    eval_lua(f'hl.dispatch(hl.dsp.window.float({{window="address:{saddr}", action="on"}}))')
    eval_lua(f'hl.dispatch(hl.dsp.window.resize({{window="address:{saddr}", x=320, y=160, relative=false}}))')
    # Position the source relative to the focused monitor and product window so
    # the test never depends on a fixed host resolution or window position.
    monitors = json.loads(hypr('monitors', '-j'))
    mon = next((m for m in monitors if m.get('focused')), monitors[0])
    pbox = next(c for c in clients() if c['address'] == paddr)
    sx = pbox['at'][0] + pbox['size'][0] + 40
    if sx + 320 > mon['x'] + mon['width']:
        sx = max(mon['x'] + 40, pbox['at'][0] - 360)
    # Align the GTK drawing area with the actual Qt row before grabbing.
    # libinput acceleration during DnD makes relative Y distance unreliable.
    deadline = time.monotonic() + 3
    while not (out/'state.json').exists() and time.monotonic() < deadline:
        time.sleep(.05)
    state = json.loads((out/'state.json').read_text())
    sy = int(pbox['at'][1] + state['rowY'] - 104)
    eval_lua(f'hl.dispatch(hl.dsp.window.move({{window="address:{saddr}", x={sx}, y={sy}, relative=false}}))')
    deadline = time.monotonic() + 3
    while time.monotonic() < deadline:
        cs = {c['address']: c for c in clients()}
        p, s = cs[paddr], cs[saddr]
        state = json.loads((out/'state.json').read_text())
        px = int(p['at'][0] + state['rowX'])
        py = int(p['at'][1] + state['rowY'])
        if s['at'] == [sx,sy] and 48 <= py-sy <= s['size'][1]-12:
            break
        time.sleep(.025)
    else:
        raise SystemExit('GTK surface did not align with target row')
    sx = int(s['at'][0] + s['size'][0]/2)
    sy = py
    (out/'coords.json').write_text(json.dumps(dict(source=s['at'], product=p['at'], row=[state['rowX'], state['rowY']], drag=[sx,sy,px,py]), indent=2))
    spec = importlib.util.spec_from_file_location('ptr', root/'scripts/host-uinput-pointer.py')
    ptrmod = importlib.util.module_from_spec(spec); spec.loader.exec_module(ptrmod)
    ctl = importlib.util.spec_from_file_location('ctl', root/'scripts/host-pointer-ctl.py')
    ctlmod = importlib.util.module_from_spec(ctl); ctl.loader.exec_module(ctlmod)
    pointer = ptrmod.Pointer()
    try:
        ctlmod.move_abs(pointer, sx, sy)
        pointer.button(True); time.sleep(.1)
        # cursorpos is not reliable while a Wayland DnD grab is active, so use
        # fixed one-pixel relative motion after the initial source press.
        for _ in range(30):
            pointer.move(1, 0); time.sleep(.003)
        deadline = time.monotonic()+2
        while not (out/'drag-begin').exists() and time.monotonic() < deadline:
            time.sleep(.02)
        if not (out/'drag-begin').exists(): raise SystemExit('GTK drag did not begin')
        dx = px - (sx + 30)
        for i in range(abs(dx)):
            pointer.move(1 if dx > 0 else -1, 0)
            if i % 8 == 0:
                state = json.loads((out/'state.json').read_text())
                if state.get('dropUri', '').endswith('/folder'):
                    break
            time.sleep(.003)
        deadline = time.monotonic()+2
        while time.monotonic() < deadline:
            state = json.loads((out/'state.json').read_text())
            if state.get('dropUri', '').endswith('/folder'): break
            time.sleep(.05)
        else:
            raise SystemExit('product did not enter the folder drop target: ' + str(state.get('dropUri')))
        time.sleep(.2)
        pointer.button(False)
    finally:
        pointer.close()
    target = home/'folder'/source.name
    deadline = time.monotonic()+4
    while not target.exists() and time.monotonic() < deadline: time.sleep(.05)
    if not target.exists(): raise SystemExit('drop did not copy')
    if target.read_bytes() != source.read_bytes(): raise SystemExit('copied bytes differ')
    if source.read_bytes() != b'\x89PNG\r\n\x1a\n': raise SystemExit('source changed')
    deadline = time.monotonic()+3
    drop_mime = ''
    while time.monotonic() < deadline:
        state = json.loads((out/'state.json').read_text())
        if (drop_mime := state.get('dropMime', '')) == 'image/png':
            break
        time.sleep(.05)
    if drop_mime != 'image/png':
        raise SystemExit(f'lazy DnD receiver MIME not resolved: {drop_mime!r}')
    if srcpeer.wait(timeout=3) != 0: raise SystemExit('GTK drag source did not finish')
    (out/'state.json.finish').touch()
    status = product.wait(timeout=6)
    text = (out/'app.log').read_text()
    if status or 'FAIL' in text or 'PASS: controlled native background input fixture completed' not in text:
        raise SystemExit(f'product smoke failed: {status}\n{text[-2000:]}')
    print('PASS: independent GTK drag source -> product drop and verified copy', out)
finally:
    for p in (srcpeer, product):
        if p is not None and p.poll() is None:
            os.killpg(p.pid, signal.SIGTERM)
            try: p.wait(timeout=3)
            except subprocess.TimeoutExpired: os.killpg(p.pid, signal.SIGKILL)
    eval_lua(f'hl.dispatch(hl.dsp.focus({{workspace="{old_ws}"}}))')
