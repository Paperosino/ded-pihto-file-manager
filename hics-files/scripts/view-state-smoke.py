#!/usr/bin/env python3
"""Actual header input -> immediate normal exit -> independent disk read -> new UI."""
from fixture_checks import fixture_check
import argparse
from fixture_checks import expect_equal
import hashlib
import json
import os
from pathlib import Path
import subprocess
import signal
import time
import selectors

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('--binary', type=Path, required=True)
parser.add_argument('--output', type=Path, required=True)
parser.add_argument('--language', choices=('en', 'ru'), default='en')
parser.add_argument('--narrow', action='store_true')
parser.add_argument('--large-text', action='store_true', help='Controlled 200%% notice text stress, not a global font setting')
parser.add_argument('--raw-config', action='store_true', help='Private non-UTF-8 config directory')
parser.add_argument('--history', choices=['icons','list','tree','gallery'], help='Return through 16 directories preserving the actual selection and viewport')
parser.add_argument('--locations', action='store_true', help='Restore both panes and recover removed directories')
parser.add_argument('--geometry', action='store_true', help='Check client dimensions across screen sizes and visibility transitions')
parser.add_argument('--session', action='store_true', help='Verify split, per-folder modes and tree expansion across restart')
parser.add_argument('--signal', choices=('SIGINT', 'SIGTERM'), help='Interrupt save phase and verify the restored state')
parser.add_argument('--degraded', choices=('absent', 'readonly'), help='Start without writable HOME or D-Bus')
a = parser.parse_args()
if a.signal and not a.session:
    parser.error('--signal requires --session')
output = a.output.resolve()
if not str(output).startswith('/var/tmp/dpfm/') or output.exists():
    parser.error('output must be fresh below /var/tmp/dpfm/')
output.mkdir(mode=0o700)
(output/'view-state-fixture').write_text('private view-state acceptance\n')
home = output/'home'
home.mkdir()
(home/'folder').mkdir()
(home/'file2.txt').write_text('two')
(home/'file10.txt').write_text('ten')
binary = a.binary.resolve(strict=True)
config_home = output/os.fsdecode(b'config-\xff') if a.raw_config else output/'config'
locale = 'ru_RU.UTF-8' if a.language == 'ru' else 'en_US.UTF-8'
env = dict(os.environ, HOME=str(home), XDG_CONFIG_HOME=str(config_home),
           XDG_STATE_HOME=str(output/'state'), XDG_DATA_HOME=str(output/'data'),
           XDG_CACHE_HOME=str(output/'cache'), TMPDIR='/var/tmp/dpfm/tmp',
           QT_QPA_PLATFORM='offscreen', QT_QUICK_BACKEND='software',
           QT_FORCE_STDERR_LOGGING='1', DBUS_SESSION_BUS_ADDRESS='unix:path='+str(output/'absent-bus'),
           HICS_FM_EXPECTED_ROWS='3', LANGUAGE=a.language, LANG=locale, LC_ALL=locale)
for key in list(env):
    if key.startswith('HICS_FM_SMOKE_') or key in ('HICS_FM_SINGLE_CLICK_OPEN', 'HICS_FM_PSEUDOLOCALE'):
        del env[key]
if a.narrow:
    env['HICS_FM_SMOKE_NARROW'] = '1'
result = dict(status='running', appSha256=hashlib.sha256(binary.read_bytes()).hexdigest(),
              language=a.language, narrow=a.narrow, controlledLargeText=a.large_text,
              rawConfig=a.raw_config, phases=[])
config = config_home/'hics-fm/views.json'

if a.history:
    for i in range(16):
        (home / f"via{i}").mkdir()
    for i in range(201):
        (home / f"entry{i:03}.txt").write_bytes(b"fixture")
    launch = dict(env, HICS_FM_EXPECTED_ROWS="220", HICS_FM_SMOKE_RETURN_MODE=a.history,
                  HICS_FM_SMOKE_OUTPUT=str(output / "return.png"))
    proc = subprocess.run([binary, "--smoke-test"], env=launch, text=True, capture_output=True, timeout=25)
    (output / "return.log").write_text(proc.stderr)
    if (proc.returncode or "PASS 16-directory return" not in proc.stderr or "hics-fm-qml:" in proc.stderr
            or (a.history == "icons" and "PASS grid pointer anchor" not in proc.stderr)):
        raise AssertionError(f"{a.history}, exit={proc.returncode}: {proc.stderr[-1600:]}")
    print(proc.stderr.strip())
    raise SystemExit(0)

if a.locations:
    left_parent = home / "folder"
    right_parent = home / "right"
    left = left_parent / "gone-left" / "inside"
    right = right_parent / "gone-right"
    left.mkdir(parents=True)
    right.mkdir(parents=True)

    def verify_locations(phase, primary, secondary):
        frame = output / (phase + ".png")
        launch = dict(env, HICS_FM_SMOKE_RESTORE_PATHS=phase, HICS_FM_SMOKE_OUTPUT=str(frame),
                      HICS_FM_EXPECT_LEFT=str(primary), HICS_FM_EXPECT_RIGHT=str(secondary))
        proc = subprocess.run([binary, "--smoke-test"], env=launch, text=True, capture_output=True, timeout=20)
        (output / (phase + ".log")).write_text(proc.stderr)
        if proc.returncode or "PASS restored pane locations" not in proc.stderr or "hics-fm-qml:" in proc.stderr:
            raise AssertionError(f"{phase}, exit={proc.returncode}: {proc.stderr[-1800:]}")
        state = json.loads(config.read_bytes())["paneSession"]
        expected = primary.as_uri(), secondary.as_uri()
        actual = state.get("primary"), state.get("split")
        if expected != actual:
            raise AssertionError(f"{phase}: expected {expected}, persisted {actual}")
        print("PASS", phase, expected, flush=True)

    verify_locations("save", left, right)
    verify_locations("restore", left, right)
    left.rmdir()
    left.parent.rmdir()
    right.rmdir()
    right.write_bytes(b"replacement")
    verify_locations("missing", left_parent, right_parent)
    verify_locations("repaired", left_parent, right_parent)
    if right.read_bytes() != b"replacement" or left.parent.exists():
        raise AssertionError("restoring panes modified the source namespace")
    raise SystemExit(0)

if a.geometry:
    def geometry(phase, dimensions=(1440, 960)):
        w, h = dimensions
        screen = output / f"{phase}.json"
        screen.write_text(json.dumps({"screens": [dict(name="fixture", x=0, y=0, width=w, height=h,
                                                        logicalDpi=96, dpr=1.0)]}))
        launch = dict(env, QT_QPA_PLATFORM="offscreen:configfile=" + str(screen),
                      HICS_FM_SMOKE_WINDOW_SIZE=phase, HICS_FM_SMOKE_OUTPUT=str(output / (phase + ".png")))
        proc = subprocess.run([binary, "--smoke-test"], env=launch, text=True, capture_output=True, timeout=20)
        (output / (phase + ".log")).write_text(proc.stderr)
        if proc.returncode or "PASS client dimensions" not in proc.stderr or "hics-fm-qml:" in proc.stderr:
            raise AssertionError(f"{phase}, screen={dimensions}, exit={proc.returncode}: {proc.stderr[-1800:]}")
        print(proc.stderr.strip(), flush=True)

    def verify(expected):
        value = json.loads(config.read_bytes())["paneSession"]["window"]
        if value != expected:
            raise AssertionError(f"persisted geometry expected {expected}, observed {value}")

    normal = dict(width=913, height=587, maximized=False)
    for phase in ["resize", "restore", "fullscreen", "maximize", "maximized"]:
        geometry(phase)
        verify(dict(normal, maximized=phase in ("maximize", "maximized")))
    data = json.loads(config.read_bytes())
    data["paneSession"]["window"] = dict(normal, x=9000, y=-1024)
    config.write_text(json.dumps(data))
    geometry("clamp", (720, 540))
    verify(dict(width=720, height=540, maximized=False))
    data["paneSession"]["window"] = dict(normal, height=-1)
    config.write_text(json.dumps(data))
    geometry("invalid")
    raise SystemExit(0)

if a.degraded:
    env.update(DBUS_SYSTEM_BUS_ADDRESS='unix:path='+str(output/'absent-system'),
               HICS_FM_SMOKE_OUTPUT=str(output/'launch.png'),
               HICS_FM_SMOKE_DEGRADED='/' if a.degraded == 'absent' else str(home))
    if a.degraded == 'absent':
        env.pop('HOME')
    else:
        home.chmod(0o555)
        for key in ('XDG_STATE_HOME', 'XDG_CONFIG_HOME', 'XDG_DATA_HOME', 'XDG_CACHE_HOME'):
            env.pop(key)
    try:
        subprocess.run([binary, '--smoke-test'], env=env, check=True, timeout=15)
        fixture_check((output/'launch.png').stat().st_size > 1000, invariant='missing startup frame')
        print('PASS degraded', a.degraded)
    finally:
        home.chmod(0o700)
    raise SystemExit(0)


def interrupt_session(launch):
    launch['HICS_FM_SMOKE_WAIT_SIGNAL'] = '1'
    with subprocess.Popen([binary, '--smoke-test'], env=launch, stdout=subprocess.PIPE,
                          stderr=subprocess.STDOUT) as proc, selectors.DefaultSelector() as sel:
        sel.register(proc.stdout, selectors.EVENT_READ)
        log = bytearray()
        try:
            deadline = time.monotonic() + 20
            while b'PASS pane session' not in log:
                if not sel.select(max(0, deadline - time.monotonic())):
                    raise TimeoutError(log)
                block = os.read(proc.stdout.fileno(), 4096)
                if not block:
                    raise RuntimeError(log)
                log.extend(block)
            start = time.monotonic()
            proc.send_signal(signal.Signals[a.signal])
            log.extend(proc.communicate(timeout=2)[0])
            elapsed = time.monotonic() - start
            if elapsed > 2 or proc.returncode != 0:
                raise RuntimeError((a.signal, elapsed, proc.returncode, log))
            print(a.signal, 'shutdown seconds', elapsed)
            return subprocess.CompletedProcess(proc.args, proc.returncode, stderr=log.decode())
        finally:
            if proc.poll() is None:
                proc.kill()


if a.session:
    child = home / 'folder'
    (child / 'leaf').write_bytes(b'child')
    for phase in ('save', 'restore'):
        launch = dict(env, HICS_FM_SMOKE_SESSION=phase, HICS_FM_SMOKE_OUTPUT=str(output/(phase+'.png')))
        if a.signal and phase == 'save':
            result = interrupt_session(launch)
        else:
            result = subprocess.run([str(binary), '--smoke-test'], env=launch,
                                    text=True, capture_output=True, timeout=25)
        print(result.stderr)
        result.check_returncode()
        fixture_check('PASS pane session', 'in', result.stderr)
        from PIL import Image
        with Image.open(output / (phase + '.png')) as frame:
            w, h = frame.size
            # Interior of the first icon cell on the right, excluding toolbar and frame.
            cell = frame.crop((int(.62*w), int(.25*h), int(.77*w), int(.42*h))).convert('L')
            low, high = cell.getextrema()
            assert high - low > 45, (phase, 'empty right pane', low, high)
        state = json.loads(config.read_text())
        session = state['paneSession']
        assert session['use_modes'] and state['global']['mode'] == 'tree', state
        assert session['trees'][home.as_uri()] == [child.as_uri()], session
        assert state['views'][child.as_uri()]['mode'] == 'icons', state
        assert session['split'] == (child.as_uri() if phase == 'save' else ''), session
        expect_equal((child/'leaf').read_bytes(), b'child', case=a.output.name)
    print('PASS: persisted split, URI expansion, default mode and override, then closed split')
    raise SystemExit(0)

def run(phase, label, initial=90, target=137, notice=False):
    log_path = output/(label+'.log')
    with log_path.open('w') as log:
        completed = subprocess.run([str(binary), '--smoke-test'], env=dict(env,
            HICS_FM_SMOKE_VIEW_FLUSH=phase, HICS_FM_SMOKE_OUTPUT=str(output/(label+'.png')),
            HICS_FM_VIEW_INITIAL_WIDTH=str(initial), HICS_FM_VIEW_FINAL_WIDTH=str(target),
            HICS_FM_VIEW_EXPECT_NOTICE=str(int(notice))),
            stdout=log, stderr=log, timeout=20)
    text = log_path.read_text()
    assert completed.returncode == 0, (label, completed.returncode, text[-3000:])
    assert 'PASS: view-flush '+phase+' width='+str(target) in text, text
    assert not any(error in text for error in ('hics-fm-qml:', 'ReferenceError:', 'TypeError:')), text
    result['phases'].append(dict(phase=label, returncode=0))
    return text

def run_notice(label, split=False):
    frame = output/(label+'.png')
    environment = dict(env, HICS_FM_SMOKE_VIEW_NOTICE='1',
        HICS_FM_NOTICE_SPLIT=str(int(split)), HICS_FM_SMOKE_OUTPUT=str(frame))
    if a.large_text:
        environment['HICS_FM_SMOKE_NOTICE_LARGE_TEXT'] = '1'
    with (output/(label+'.log')).open('w') as log:
        completed = subprocess.run([str(binary), '--smoke-test'], env=environment,
            stdout=log, stderr=log, timeout=30)
    text = (output/(label+'.log')).read_text()
    assert completed.returncode == 0, (label, completed.returncode, text[-4000:])
    assert 'PASS: view-notice details and active-pane folder navigation' in text, text
    assert not any(error in text for error in ('hics-fm-qml:', 'ReferenceError:', 'TypeError:')), text
    for suffix in ('.notice.png', '.details.png', '.folder.png'):
        fixture_check(Path(str(frame)+suffix).read_bytes().startswith(b'\x89PNG\r\n\x1a\n'))
    result['phases'].append(dict(phase=label, returncode=0))

try:
    if not a.raw_config:
        run('debounce', 'coalesced-header-edits')
        expect_equal(json.loads(config.read_bytes())['views'][home.as_uri()]['widths'][1], 137, case=a.output.name)
        config.unlink()  # Private fixture. The next process must start with default widths.
    run('write', 'write-immediate-exit')
    document = json.loads(config.read_bytes())
    assert document['views'][home.as_uri()]['widths'][1] == 137, document
    committed = config.read_bytes()
    run('read', 'read-new-process')
    fixture_check(config.read_bytes() == committed, invariant='read-only process rewrote preferences')
    corrupt = b'{this must remain byte-identical\n'
    config.write_bytes(corrupt)
    log = run('write', 'corrupt-source-exit', notice=True)
    assert 'preference persistence disabled' in log, log
    fixture_check(config.read_bytes() == corrupt, invariant='failed initialization overwrote original file')
    config.write_bytes(committed)  # fixture recovery only; never a product repair claim
    run('read', 'read-after-fixture-recovery')
    expect_equal(config.read_bytes(), committed, case=a.output.name)
    malformed = [
        ('wrong-schema', {'global': [], 'views': []}),
        ('mixed-record-types', dict(document, views=dict(document['views'], **{(home/'folder').as_uri(): []}))),
        ('unsupported-version', dict(document, version=999)),
        ('wrong-global-field', dict(document, **{'global': dict(document['global'], widths='not an array')})),
        ('private-invalid-value', dict(document, **{'global': dict(document['global'], zoom='private-config-value')})),
    ]
    for label, value in malformed:
        source = (json.dumps(value, ensure_ascii=False, indent=2)+'\n').encode()
        config.write_bytes(source)
        log = run('write', label, notice=True)
        assert 'preference persistence disabled' in log, (label, log)
        fixture_check('private-config-value' not in log, invariant='startup diagnostic exposed configuration content')
        assert config.read_bytes() == source, label+' was overwritten after failed initialization'
        fixture_check(sorted(p.name for p in config.parent.iterdir()) == ['views.json'], invariant='rejected source left extra files')
    preserved = config.read_bytes()
    run_notice('notice-primary')
    fixture_check(config.read_bytes() == preserved, invariant='notice interaction changed original config')
    run_notice('notice-secondary', split=True)
    fixture_check(config.read_bytes() == preserved, invariant='secondary notice action changed original config')
    unknown_root = {'array': [1, None, {'x': True}], 'text': 'future value', 'counter': (1 << 100) + 1}
    unknown_state = {'widths': [0, 190, 0, 0], 'zoom': 16, 'mode': 'future-nested-mode'}
    document['future-root'] = unknown_root
    document['global']['a-future-global'] = unknown_state
    document['views'][home.as_uri()]['a-future-folder'] = unknown_state
    config.write_text(json.dumps(document, ensure_ascii=False, indent=2)+'\n')
    before = config.read_bytes()
    run('read', 'nested-fields-do-not-shadow')
    expect_equal(config.read_bytes(), before, case=a.output.name)
    run('write', 'preserve-unknown-on-edit', initial=137, target=184)
    edited = json.loads(config.read_bytes())
    expect_equal(edited['future-root'], unknown_root, case=a.output.name)
    expect_equal(edited['global']['a-future-global'], unknown_state, case=a.output.name)
    expect_equal(edited['views'][home.as_uri()]['a-future-folder'], unknown_state, case=a.output.name)
    expect_equal(edited['views'][home.as_uri()]['widths'][1], 184, case=a.output.name)
    run('read', 'read-edited-unknown-document', target=184)
    # Import more than the real limit with monotonically ordered ages. Force a
    # real UI write, then open a fresh process against the compacted document.
    if not a.raw_config:
        views = edited['views']
        for index in range(5005):
            views[f'file:///lru-{index:04}'] = dict(zoom=24, used=index+1)
        config.write_text(json.dumps(edited))
        run('write', 'evict-oldest-views', initial=184, target=137)
        compacted = json.loads(config.read_bytes())['views']
        assert len(compacted) == 5000, len(compacted)
        fixture_check(not any(f'file:///lru-{index:04}' in compacted for index in range(5)))
        fixture_check('file:///lru-5004' in compacted and home.as_uri() in compacted)
        run('read', 'read-compacted-views', target=137)
        print('PASS: 5000 folder LRU limit with protected Home, oldest evicted and newest retained')
    result['status'] = 'passed'
    print('PASS: immediate-exit persistence, new-process UI, schema/version refusal, unknown-field preservation')
except BaseException as error:
    result['status'] = 'failed'
    result['error'] = dict(type=type(error).__name__, message=str(error))
    raise
finally:
    (output/'result.json').write_text(json.dumps(result, indent=2)+'\n')
