#!/usr/bin/env python3
"""Real menu -> shared policy -> atomic config -> new-process reload, private disk only."""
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
(home/'file2.txt').write_bytes(b'file two')
(home/'file10.txt').write_bytes(b'file ten')
config = output/'config/hics-fm/config.toml'
config.parent.mkdir(parents=True)
config.write_text('# preserve my comment\nversion = 1\n[view]\nsingle_click_open = false\n[future]\noption = "untouched"\n')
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
    if key.startswith('HICS_FM_SMOKE_') or key in ('HICS_FM_SINGLE_CLICK_OPEN', 'HICS_FM_PSEUDOLOCALE'):
        del env[key]
result = dict(status='running', language=a.language, narrow=a.narrow, appSha256=hashlib.sha256(binary.read_bytes()).hexdigest(), phases=[])
def run(phase, expected, label=None, error=""):
    label = label or phase
    frame = output/(label+'.png')
    environment = dict(env, HICS_FM_PREF_EXPECT_ERROR=error, HICS_FM_SMOKE_PREFERENCES=phase, HICS_FM_PREF_EXPECTED=str(int(expected)), HICS_FM_SMOKE_OUTPUT=str(frame))
    if a.narrow:
        environment['HICS_FM_SMOKE_NARROW'] = '1'
    with (output/(label+'.log')).open('w') as log:
        completed = subprocess.run([str(binary), '--smoke-test'], env=environment, stdout=log, stderr=log, timeout=18)
    text = (output/(label+'.log')).read_text()
    assert completed.returncode == 0, (phase, completed.returncode, text[-3000:])
    assert 'PASS: preferences '+phase+' through real menu and shared split views' in text, text
    assert 'hics-fm-qml:' not in text and 'ReferenceError:' not in text and 'TypeError:' not in text, text
    if error:
        assert 'hics preferences '+error+':' in text, text
    assert frame.read_bytes().startswith(b'\x89PNG\r\n\x1a\n')
    result['phases'].append(dict(phase=label, returncode=0, frameSha256=hashlib.sha256(frame.read_bytes()).hexdigest()))
try:
    run('write', False)
    document = tomllib.loads(config.read_text())
    assert document['view']['single_click_open'] is True and document['future']['option'] == 'untouched'
    assert '# preserve my comment' in config.read_text()
    committed = config.read_bytes()
    run('read', True)
    assert config.read_bytes() == committed, 'read-only new process changed config'
    run('keyboard', True)
    assert tomllib.loads(config.read_text())['view']['single_click_open'] is False
    run('read', False, 'read-after-keyboard')
    malformed = b'version = 999\n[view]\nsingle_click_open = true\n'
    for label, contents in [
        ('scroll-overflow', b'version=1\n[interaction]\nautoscroll_max_px_s=2001'),
        ('scroll-negative', b'version=1\n[interaction]\nautoscroll_max_px_s=-1'),
        ('syntax', b'version=1\n[view'),
        ('ttl', b'version=1\n"org.hics.files.thumbs.fail_ttl_days"=-1'),
        ('classes', b'version=1\n"org.hics.files.thumbs.write_all_classes"=55')
    ]:
        config.write_bytes(contents)
        run('read', False, label, 'invalid')
        assert config.read_bytes() == contents
    config.write_bytes(malformed)
    run('read', False, 'unsupported-version', 'version')
    assert config.read_bytes() == config.with_suffix('.toml.bak').read_bytes() == malformed
    run('write', False, 'repair', 'version')
    assert config.with_suffix('.toml.bak').read_bytes() == malformed
    assert tomllib.loads(config.read_text())['view']['single_click_open'] is True
    # Unreadable-as-TOML destination cannot be silently replaced by a save.
    config.unlink()
    config.mkdir()
    before_failure = {p.name for p in config.parent.iterdir()}
    assert before_failure <= {'config.toml', 'config.toml.bak', 'views.json'}, before_failure
    backup = config.with_suffix('.toml.bak').read_bytes()
    run('failure', False)
    assert config.is_dir() and not list(config.iterdir()), 'failed save mutated the foreign destination'
    assert config.with_suffix('.toml.bak').read_bytes() == backup
    assert {p.name for p in config.parent.iterdir()} == before_failure, 'failed save leaked temporary/backup files'
    result['status'] = 'passed'
    print('PASS: real menu persistence, split policy, restart reload and visible failed-save state; language='+a.language)
except BaseException as error:
    result['status'] = 'failed'
    result['error'] = dict(type=type(error).__name__, message=str(error))
    raise
finally:
    (output/'result.json').write_text(json.dumps(result, indent=2)+'\n')
