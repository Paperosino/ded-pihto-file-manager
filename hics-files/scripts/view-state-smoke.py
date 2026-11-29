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

def run(phase, label):
    log_path = output/(label+'.log')
    with log_path.open('w') as log:
        completed = subprocess.run([str(binary), '--smoke-test'], env=dict(env,
            HICS_FM_SMOKE_VIEW_FLUSH=phase, HICS_FM_SMOKE_OUTPUT=str(output/(label+'.png'))),
            stdout=log, stderr=log, timeout=20)
    text = log_path.read_text()
    assert completed.returncode == 0, (label, completed.returncode, text[-3000:])
    assert 'PASS: view-flush '+phase+' width=137' in text, text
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
    result['status'] = 'passed'
    print('PASS: immediate-exit disk persistence, new-process UI restoration, corrupt-source preservation')
except BaseException as error:
    result['status'] = 'failed'
    result['error'] = dict(type=type(error).__name__, message=str(error))
    raise
finally:
    (output/'result.json').write_text(json.dumps(result, indent=2)+'\n')
