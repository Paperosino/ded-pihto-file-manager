#!/usr/bin/env python3
"""Stable pane identities through actual close/reopen input, private disk fixtures."""
from fixture_checks import fixture_check
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
from fixture_inventory import inventory

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('--binary', type=Path, required=True)
parser.add_argument('--output', type=Path, required=True)
parser.add_argument('--language', choices=('en', 'ru'), default='en')
parser.add_argument('--narrow', action='store_true')
parser.add_argument('--reduced', action='store_true')
a = parser.parse_args()
output = a.output.resolve()
if not str(output).startswith('/var/tmp/dpfm/') or output.exists():
    parser.error('output must be fresh below /var/tmp/dpfm/')
filesystem = subprocess.check_output(['findmnt', '-n', '-o', 'FSTYPE', '-T', str(output.parent)], text=True).strip()
if filesystem in ('tmpfs', 'ramfs'):
    parser.error('fixtures must reside on disk, not tmpfs/ramfs')
output.mkdir(mode=0o700)
binary = a.binary.resolve(strict=True)
manifest = dict(status='running', appSha256=hashlib.sha256(binary.read_bytes()).hexdigest(),
                language=a.language, narrow=a.narrow, reduced=a.reduced, cases=[])
base = {k: v for k, v in os.environ.items() if not k.startswith('HICS_FM_')}
try:
    for name, primary, columns in [('secondary-list', False, False), ('primary-list', True, False), ('secondary-columns', False, True)]:
        case = output / name
        home = case / 'home'
        for directory in ('primary-a', 'primary-b', 'secondary-a', 'secondary-b'):
            folder = home / directory
            (folder / 'child').mkdir(parents=True)
            (folder / 'child/leaf.txt').write_bytes(b'child payload')
            for index in range(96):
                (folder / f'keep-{index:03d}.txt').write_bytes((directory + str(index)).encode())
        (case / 'split-retention-fixture').write_text('owned pane retention fixture\n')
        before = inventory(home)
        env = base | dict(HOME=str(home), XDG_CONFIG_HOME=str(case / 'config'),
            XDG_STATE_HOME=str(case / 'state'), XDG_DATA_HOME=str(case / 'data'),
            XDG_CACHE_HOME=str(case / 'cache'), TMPDIR='/var/tmp/dpfm/tmp',
            QT_QPA_PLATFORM='offscreen', QT_QUICK_BACKEND='software', QT_FORCE_STDERR_LOGGING='1',
            LANGUAGE=a.language, LANG=('ru_RU.UTF-8' if a.language == 'ru' else 'en_US.UTF-8'),
            DBUS_SESSION_BUS_ADDRESS='unix:path=' + str(case / 'absent-bus'), HICS_FM_EXPECTED_ROWS='4',
            HICS_FM_SMOKE_SPLIT_RETENTION='1', HICS_FM_SMOKE_SPLIT_RETENTION_PRIMARY=str(int(primary)),
            HICS_FM_SMOKE_SPLIT_RETENTION_COLUMNS=str(int(columns)), HICS_FM_SMOKE_OUTPUT=str(case / 'result.png'))
        env['LC_ALL'] = env['LANG']
        if a.narrow:
            env['HICS_FM_SMOKE_NARROW'] = '1'
        if a.reduced:
            env['HICS_FM_REDUCED_MOTION'] = '1'
        completed = subprocess.run([str(binary), '--smoke-test'], env=env, capture_output=True, text=True, timeout=45)
        text = completed.stdout + completed.stderr
        (case / 'app.log').write_text(text)
        assert completed.returncode == 0, (name, completed.returncode, text[-6000:])
        assert 'PASS split-retention: physical split/close/reopen' in text, text
        assert f'pane={"primary" if primary else "secondary"} mode={"columns" if columns else "list"}' in text, text
        assert not any(error in text for error in ('hics-fm-qml:', 'ReferenceError:', 'TypeError:')), text
        for suffix in ('.single.png', '.reopened.png'):
            fixture_check((case / ('result.png' + suffix)).read_bytes().startswith(b'\x89PNG\r\n\x1a\n'))
        fixture_check(inventory(home) == before, invariant='pane navigation mutated fixture files')
        journal = case / 'state/hics-fm/undo.jsonl'
        fixture_check(not journal.exists() or not journal.read_bytes(), invariant='read-only retention scenario wrote operations')
        manifest['cases'].append(dict(name=name, passed=True))
        print('PASS independent read-only inventory and stable pane acceptance:', name, flush=True)
    manifest['status'] = 'passed'
except BaseException as error:
    manifest['status'] = 'failed'
    manifest['error'] = dict(type=type(error).__name__, message=str(error))
    raise
finally:
    (output / 'result.json').write_text(json.dumps(manifest, indent=2) + '\n')
