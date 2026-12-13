#!/usr/bin/env python3
"""Real batch rename and undo acceptance with independent raw-byte disk oracle."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import time

from fixture_inventory import inventory

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('--binary', type=Path, required=True)
parser.add_argument('--output', type=Path, required=True)
parser.add_argument('--locale', choices=('en', 'ru'), default='en')
parser.add_argument('--key-undo', action='store_true')
a = parser.parse_args()


def disk_path(path):
    path = path.resolve()
    if not path.is_relative_to('/var/tmp/dpfm'):
        parser.error('binary/output/scratch must be below /var/tmp/dpfm')
    parent = path
    while not parent.exists():
        parent = parent.parent
    fs = subprocess.check_output(['findmnt', '-n', '-o', 'FSTYPE', '-T', str(parent)], text=True).strip()
    if not fs or fs in ('tmpfs', 'ramfs'):
        parser.error('disk-backed paths required')
    return path


binary = disk_path(a.binary).resolve(strict=True)
output = disk_path(a.output)
scratch = disk_path(Path('/var/tmp/dpfm/tmp'))
scratch.mkdir(exist_ok=True)
if output.exists():
    parser.error('output must be fresh')
output.mkdir(mode=0o700)
result = dict(status='running', appSha256=hashlib.sha256(binary.read_bytes()).hexdigest(), locale=a.locale)
base = {key: value for key, value in os.environ.items() if not key.startswith('HICS_FM_')}


def check_batch(records, undo_of):
    kinds = [r['k'] for r in records]
    assert kinds[:5] == ['batch.begin'] + ['batch.plan'] * 3 + ['batch.ready'], records
    assert kinds[-1] == 'op.commit' and records[-1]['items'] == 3, records
    assert all(k == 'step.done' for k in kinds[5:-1]), records
    op = records[0]['op']
    assert op is not None and op != undo_of and all(r['op'] == op for r in records), records
    assert records[0]['count'] == 3 and records[0]['undo_of'] == undo_of, records
    return op


try:
    case = output / 'case'
    case.mkdir(mode=0o700)
    private = {}
    for name in ('home', 'run', 'config', 'data', 'state', 'cache'):
        private[name] = case / name
        private[name].mkdir(mode=0o700)
    home = private['home']
    (case / 'batch-fixture').write_text('owned batch rename acceptance fixture\n')
    names = ('a.txt', 'b.txt', 'c.txt')
    for name in names:
        (home / name).write_bytes(name.encode() + b'\x00\xff')
    (home / '.hidden').symlink_to('missing-destination')
    before = inventory(home)
    renamed = {f'doc-{i:02}.txt'.encode(): before[name.encode()] for i, name in enumerate(names, 1)}
    renamed[b'.hidden'] = before[b'.hidden']
    journal = private['state'] / 'hics-fm/undo.jsonl'
    env = base | dict(HICS_FM_TEST_BATCH_KEY_UNDO=str(int(a.key_undo)), HOME=str(home), XDG_CONFIG_HOME=str(private['config']),
        XDG_DATA_HOME=str(private['data']), XDG_STATE_HOME=str(private['state']),
        XDG_CACHE_HOME=str(private['cache']), XDG_RUNTIME_DIR=str(private['run']), TMPDIR=str(scratch),
        DBUS_SESSION_BUS_ADDRESS='unix:path=' + str(case / 'absent-session-bus'),
        DBUS_SYSTEM_BUS_ADDRESS='unix:path=' + str(case / 'absent-system-bus'),
        QT_QPA_PLATFORM='offscreen', QT_QUICK_BACKEND='software', QT_FORCE_STDERR_LOGGING='1',
        LANGUAGE=a.locale, LANG=a.locale + '_RU.UTF-8' if a.locale == 'ru' else 'en_US.UTF-8',
        LC_ALL='ru_RU.UTF-8' if a.locale == 'ru' else 'en_US.UTF-8', HICS_FM_UI_LANGUAGE=a.locale, HICS_FM_SMOKE_BATCH_RENAME='1',
        HICS_FM_EXPECTED_ROWS='3', HICS_FM_SMOKE_OUTPUT=str(case / 'frame'))
    with (case / 'app.log').open('w') as app_log:
        process = subprocess.Popen([str(binary), '--smoke-test'], env=env, stdout=app_log,
                                   stderr=subprocess.STDOUT)
        try:
            for stage, expected in [('preview', before), ('applied', renamed)]:
                checkpoint = case / f'frame.{stage}'
                deadline = time.monotonic() + 30
                while not checkpoint.exists() and process.poll() is None and time.monotonic() < deadline:
                    time.sleep(0.02)
                assert checkpoint.exists(), f'missing {stage} checkpoint, see {case / "app.log"}'
                actual = inventory(home)
                assert actual == expected, (stage, actual, expected)
                if stage == 'preview':
                    assert not journal.exists() or not journal.read_bytes(), 'preview wrote journal'
                else:
                    forward = [json.loads(line) for line in journal.read_bytes().splitlines()]
                    original = check_batch(forward, None)
                (case / f'frame.{stage}-ok').write_text('verified\n')
            returncode = process.wait(timeout=40)
        finally:
            if process.poll() is None:
                process.kill()
                process.wait()
    log = (case / 'app.log').read_text(errors='replace')
    assert returncode == 0 and 'PASS: batch rename and undo' in log, log[-6000:]
    assert not any(error in log for error in ('hics-fm-qml:', 'ReferenceError:', 'TypeError:')), log
    restored = inventory(home)
    assert restored == before, (restored, before)
    records = [json.loads(line) for line in journal.read_bytes().splitlines()]
    assert records[:len(forward)] == forward, records
    check_batch(records[len(forward):], original)
    print('PASS: batch rename and undo')
    result['status'] = 'passed'
except BaseException as error:
    result['status'] = 'failed'
    result['error'] = dict(type=type(error).__name__, message=str(error))
    raise
finally:
    (output / 'result.json').write_text(json.dumps(result, indent=2) + '\n')
