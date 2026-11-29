#!/usr/bin/env python3
"""Actual header input -> immediate normal exit -> independent disk read -> new UI."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('--binary', type=Path, required=True)
parser.add_argument('--output', type=Path, required=True)
a = parser.parse_args()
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
env = dict(os.environ, HOME=str(home), XDG_CONFIG_HOME=str(output/'config'),
           XDG_STATE_HOME=str(output/'state'), XDG_DATA_HOME=str(output/'data'),
           XDG_CACHE_HOME=str(output/'cache'), TMPDIR='/var/tmp/dpfm/tmp',
           QT_QPA_PLATFORM='offscreen', QT_QUICK_BACKEND='software',
           QT_FORCE_STDERR_LOGGING='1', DBUS_SESSION_BUS_ADDRESS='unix:path='+str(output/'absent-bus'),
           HICS_FM_EXPECTED_ROWS='3', LANGUAGE='en', LANG='en_US.UTF-8', LC_ALL='en_US.UTF-8')
for key in list(env):
    if key.startswith('HICS_FM_SMOKE_') or key in ('HICS_FM_SINGLE_CLICK_OPEN', 'HICS_FM_PSEUDOLOCALE'):
        del env[key]
result = dict(status='running', appSha256=hashlib.sha256(binary.read_bytes()).hexdigest(), phases=[])
config = output/'config/hics-fm/views.json'

def run(phase, label, initial=90, target=137):
    log_path = output/(label+'.log')
    with log_path.open('w') as log:
        completed = subprocess.run([str(binary), '--smoke-test'], env=dict(env,
            HICS_FM_SMOKE_VIEW_FLUSH=phase, HICS_FM_SMOKE_OUTPUT=str(output/(label+'.png')),
            HICS_FM_VIEW_INITIAL_WIDTH=str(initial), HICS_FM_VIEW_FINAL_WIDTH=str(target)),
            stdout=log, stderr=log, timeout=20)
    text = log_path.read_text()
    assert completed.returncode == 0, (label, completed.returncode, text[-3000:])
    assert 'PASS: view-flush '+phase+' width='+str(target) in text, text
    assert not any(error in text for error in ('hics-fm-qml:', 'ReferenceError:', 'TypeError:')), text
    result['phases'].append(dict(phase=label, returncode=0))
    return text

try:
    run('write', 'write-immediate-exit')
    document = json.loads(config.read_bytes())
    assert document['views'][home.as_uri()]['widths'][1] == 137, document
    committed = config.read_bytes()
    run('read', 'read-new-process')
    assert config.read_bytes() == committed, 'read-only process rewrote preferences'
    corrupt = b'{this must remain byte-identical\n'
    config.write_bytes(corrupt)
    log = run('write', 'corrupt-source-exit')
    assert 'preference persistence disabled' in log, log
    assert config.read_bytes() == corrupt, 'failed initialization overwrote original file'
    config.write_bytes(committed)  # fixture recovery only; never a product repair claim
    run('read', 'read-after-fixture-recovery')
    assert config.read_bytes() == committed
    malformed = [
        ('wrong-schema', {'global': [], 'views': []}),
        ('mixed-record-types', dict(document, views=dict(document['views'], **{(home/'folder').as_uri(): []}))),
        ('unsupported-version', dict(document, version=999)),
        ('wrong-global-field', dict(document, **{'global': dict(document['global'], widths='not an array')})),
    ]
    for label, value in malformed:
        source = (json.dumps(value, ensure_ascii=False, indent=2)+'\n').encode()
        config.write_bytes(source)
        log = run('write', label)
        assert 'preference persistence disabled' in log, (label, log)
        assert config.read_bytes() == source, label+' was overwritten after failed initialization'
        assert sorted(p.name for p in config.parent.iterdir()) == ['views.json'], 'rejected source left extra files'
    unknown_root = {'array': [1, None, {'x': True}], 'text': 'future value', 'counter': (1 << 100) + 1}
    unknown_state = {'widths': [0, 190, 0, 0], 'zoom': 16, 'mode': 'future-nested-mode'}
    document['future-root'] = unknown_root
    document['global']['a-future-global'] = unknown_state
    document['views'][home.as_uri()]['a-future-folder'] = unknown_state
    config.write_text(json.dumps(document, ensure_ascii=False, indent=2)+'\n')
    before = config.read_bytes()
    run('read', 'nested-fields-do-not-shadow')
    assert config.read_bytes() == before
    run('write', 'preserve-unknown-on-edit', initial=137, target=184)
    edited = json.loads(config.read_bytes())
    assert edited['future-root'] == unknown_root
    assert edited['global']['a-future-global'] == unknown_state
    assert edited['views'][home.as_uri()]['a-future-folder'] == unknown_state
    assert edited['views'][home.as_uri()]['widths'][1] == 184
    run('read', 'read-edited-unknown-document', target=184)
    result['status'] = 'passed'
    print('PASS: immediate-exit persistence, new-process UI, schema/version refusal, unknown-field preservation')
except BaseException as error:
    result['status'] = 'failed'
    result['error'] = dict(type=type(error).__name__, message=str(error))
    raise
finally:
    (output/'result.json').write_text(json.dumps(result, indent=2)+'\n')
