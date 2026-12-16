#!/usr/bin/env python3
"""Real menu -> shared policy -> atomic config -> new-process reload, private disk only."""
from fixture_checks import fixture_check
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tomllib

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('--binary', type=Path, required=True)
parser.add_argument('--output', type=Path, required=True)
parser.add_argument('--language', choices=('en', 'ru'), default='en')
parser.add_argument('--narrow', action='store_true', help='Exercise the actual menu at the minimum 640x480 window size')
a = parser.parse_args()
output = a.output.resolve()
if not str(output).startswith('/var/tmp/dpfm/') or output.exists():
    parser.error('output must be fresh below /var/tmp/dpfm/')
output.mkdir(mode=0o700)
(output/'preferences-fixture').write_text('private preferences acceptance\n')
home = output/'home'
home.mkdir()
(home/'folder').mkdir()
(home/'file2.txt').write_bytes(b'x' * 1536)
(home/'file10.txt').write_bytes(b'file ten')
config = output/'config/hics-fm/config.toml'
config.parent.mkdir(parents=True)
config.write_text('# preserve my comment\nversion = 1\n[view]\nsingle_click_open = false\n[future]\noption = "untouched"\n')
# An XDG override must never redirect shell writes into the fallback HOME tree.
shell_dirs = (output/'state/hics', output/'config/hics', output/'config/hypr/scheme',
              home/'.config/hics', home/'.config/hypr/scheme', home/'.local/state/hics')
for folder in shell_dirs:
    folder.mkdir(parents=True)
    name = 'current.lua' if folder.name == 'scheme' else 'scheme.json'
    (folder/name).write_text('-- private marker\n' if name.endswith('.lua') else '{}\n')


def shell_snapshot():
    return {path: (path.lstat().st_ino, path.lstat().st_ctime_ns, path.lstat().st_mode,
                   path.read_bytes() if path.is_file() and not path.is_symlink() else None)
            for folder in shell_dirs for path in [folder, *folder.rglob('*')]}


original_shell = shell_snapshot()
binary = a.binary.resolve(strict=True)
env = dict(os.environ, HOME=str(home), XDG_CONFIG_HOME=str(output/'config'),
           XDG_STATE_HOME=str(output/'state'), XDG_DATA_HOME=str(output/'data'),
           XDG_CACHE_HOME=str(output/'cache'), TMPDIR='/var/tmp/dpfm/tmp',
           QT_QPA_PLATFORM='offscreen', QT_QUICK_BACKEND='software',
           QT_FORCE_STDERR_LOGGING='1', DBUS_SESSION_BUS_ADDRESS='unix:path='+str(output/'absent-bus'),
           HICS_FM_EXPECTED_ROWS='3', LANGUAGE=a.language,
           LANG='ru_RU.UTF-8' if a.language == 'ru' else 'en_US.UTF-8')
env['LC_ALL'] = env['LANG']
# No inherited scenario may bypass the product path or mutate this fixture unexpectedly.
for key in list(env):
    if key.startswith('HICS_FM_SMOKE_') or key in ('HICS_FM_PREF_UNIT', 'HICS_FM_SIZE_UNITS', 'HICS_FM_SINGLE_CLICK_OPEN', 'HICS_FM_PSEUDOLOCALE'):
        del env[key]
result = dict(status='running', language=a.language, narrow=a.narrow, appSha256=hashlib.sha256(binary.read_bytes()).hexdigest(), phases=[])
def run(phase, expected, label=None, error="", unit=""):
    label = label or phase
    frame = output/(label+'.png')
    environment = dict(env, HICS_FM_PREF_EXPECT_ERROR=error, HICS_FM_SMOKE_PREFERENCES=phase, HICS_FM_PREF_EXPECTED=str(int(expected)), HICS_FM_SMOKE_OUTPUT=str(frame))
    if unit:
        environment["HICS_FM_PREF_UNIT"] = unit
        if phase == "read":
            # A committed preference must override a conflicting process fallback.
            environment["HICS_FM_SIZE_UNITS"] = "si" if unit == "bytes" else "bytes"
    if a.narrow:
        environment['HICS_FM_SMOKE_NARROW'] = '1'
    with (output/(label+'.log')).open('w') as log:
        completed = subprocess.run([str(binary), '--smoke-test'], env=environment, stdout=log, stderr=log, timeout=18)
    if shell_snapshot() != original_shell or (home/'.config/hics-fm').exists():
        raise SystemExit(f'{label}: preferences touched the shell or ignored XDG_CONFIG_HOME')
    text = (output/(label+'.log')).read_text()
    assert completed.returncode == 0, (phase, completed.returncode, text[-3000:])
    assert 'PASS: preferences '+phase+' through real menu and shared split views' in text, text
    assert 'hics-fm-qml:' not in text and 'ReferenceError:' not in text and 'TypeError:' not in text, text
    if unit:
        assert 'PASS live size units in both panels' in text, text
    if error:
        assert 'hics preferences '+error+':' in text, text
    header = frame.read_bytes()[:8]
    assert header == b'\x89PNG\r\n\x1a\n', f'{label} expected PNG frame, got {header!r}'
    result['phases'].append(dict(phase=label, returncode=0, frameSha256=hashlib.sha256(frame.read_bytes()).hexdigest()))
try:
    run('write', False)
    document = tomllib.loads(config.read_text())
    assert document['view']['single_click_open'] is True and document['future']['option'] == 'untouched', document
    fixture_check('# preserve my comment' in config.read_text(), invariant='saving click policy removed fixture comment')
    committed = config.read_bytes()
    run('read', True)
    fixture_check(config.read_bytes() == committed, invariant='read-only new process changed config')
    run('keyboard', True)
    fixture_check(tomllib.loads(config.read_text())['view']['single_click_open'] is False, invariant='keyboard toggle did not disable single-click opening')
    run('read', False, 'read-after-keyboard')
    for unit, phase in [('iec', 'write'), ('bytes', 'keyboard'), ('si', 'write')]:
        run(phase, False, 'units-' + unit, unit=unit)
        committed = config.read_bytes()
        doc = tomllib.loads(committed.decode())
        assert doc['view']['size_units'] == unit and doc['future']['option'] == 'untouched', doc
        run('read', False, 'reload-' + unit, unit=unit)
        assert config.read_bytes() == committed, f'reload modified {unit} policy'
    malformed = b'version = 999\n[view]\nsingle_click_open = true\n'
    for label, contents in [
        ('size-invalid', b'version=1\n[view]\nsize_units="unknown"'),
        ('scroll-overflow', b'version=1\n[interaction]\nautoscroll_max_px_s=2001'),
        ('scroll-negative', b'version=1\n[interaction]\nautoscroll_max_px_s=-1'),
        ('syntax', b'version=1\n[view'),
        ('ttl', b'version=1\n"org.hics.files.thumbs.fail_ttl_days"=-1'),
        ('classes', b'version=1\n"org.hics.files.thumbs.write_all_classes"=55')
    ]:
        config.write_bytes(contents)
        run('read', False, label, 'invalid')
        assert config.read_bytes() == contents, f"{label}: read-only startup rewrote invalid input"
    config.write_bytes(malformed)
    run('read', False, 'unsupported-version', 'version')
    fixture_check(config.read_bytes() == config.with_suffix('.toml.bak').read_bytes() == malformed, invariant="unsupported config must survive in backup byte-for-byte")
    run('write', False, 'repair', 'version')
    fixture_check(config.with_suffix('.toml.bak').read_bytes() == malformed, invariant="unsupported config must survive in backup byte-for-byte")
    fixture_check(tomllib.loads(config.read_text())['view']['single_click_open'] is True, invariant='explicit repair did not enable single-click opening')
    # Unreadable-as-TOML destination cannot be silently replaced by a save.
    config.unlink()
    config.mkdir()
    before_failure = {p.name for p in config.parent.iterdir()}
    assert before_failure <= {'config.toml', 'config.toml.bak', 'views.json'}, before_failure
    backup = config.with_suffix('.toml.bak').read_bytes()
    run('failure', False)
    run('failure', False, 'unit-failure', unit='bytes')
    fixture_check(config.is_dir() and not list(config.iterdir()), invariant='failed save mutated the foreign destination')
    fixture_check(config.with_suffix('.toml.bak').read_bytes() == backup, invariant="failed save changed the existing backup")
    fixture_check({p.name for p in config.parent.iterdir()} == before_failure, invariant='failed save leaked temporary/backup files')
    result['status'] = 'passed'
    print('PASS: real menu persistence, split policy, restart reload and visible failed-save state; language='+a.language)
except BaseException as error:
    result['status'] = 'failed'
    result['error'] = dict(type=type(error).__name__, message=str(error))
    raise
finally:
    (output/'result.json').write_text(json.dumps(result, indent=2)+'\n')
