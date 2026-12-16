#!/usr/bin/env python3
"""Real create-file shortcut/menu acceptance with independent raw-byte disk oracle."""
from fixture_checks import fixture_check
import argparse
import hashlib
import json
import os
from pathlib import Path
import stat
import subprocess
import time

from fixture_inventory import inventory

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('--binary', type=Path, required=True)
parser.add_argument('--output', type=Path, required=True)
parser.add_argument('--case', choices=('keyboard', 'menu-errors'))
parser.add_argument('--portable', action='store_true')
parser.add_argument('--narrow', action='store_true')
parser.add_argument('--locale', choices=('en', 'ru'), default='en')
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
result = dict(status='running', appSha256=hashlib.sha256(binary.read_bytes()).hexdigest(), cases=[],
              unproved=['physical compositor input', 'IME', 'other representations', 'parent path with undecodable bytes'])
base = {key: value for key, value in os.environ.items() if not key.startswith('HICS_FM_')}
try:
    for scenario in (a.case,) if a.case else ('keyboard', 'menu-errors'):
        case = output / scenario
        case.mkdir(mode=0o700)
        private = {}
        for name in ('home', 'run', 'config', 'data', 'state', 'cache'):
            private[name] = case / name
            private[name].mkdir(mode=0o700)
        home = private['home']
        (case / 'create-file-fixture').write_text('owned create-file acceptance fixture\n')
        (home / 'occupied.txt').write_bytes(b'preserve existing bytes\x00\xff\n')
        (home / 'occupied-dir').mkdir()
        (home / 'occupied-dir' / 'child').write_bytes(b'preserve nested child')
        (home / 'dangling').symlink_to('missing-destination')
        # Ensure the independent inventory preserves names that QString cannot represent.
        raw = os.fsencode(home) + b'/raw-\xff.bin'
        with open(raw, 'wb') as stream:
            stream.write(b'raw-name payload\xfe')
        before = inventory(home)
        target = home / 'created-file.txt'
        env = base | dict(HOME=str(home), XDG_CONFIG_HOME=str(private['config']),
            XDG_DATA_HOME=str(private['data']), XDG_STATE_HOME=str(private['state']),
            XDG_CACHE_HOME=str(private['cache']), XDG_RUNTIME_DIR=str(private['run']), TMPDIR=str(scratch),
            DBUS_SESSION_BUS_ADDRESS='unix:path=' + str(case / 'absent-session-bus'),
            DBUS_SYSTEM_BUS_ADDRESS='unix:path=' + str(case / 'absent-system-bus'),
            QT_QPA_PLATFORM='offscreen', QT_QUICK_BACKEND='software', QT_FORCE_STDERR_LOGGING='1',
            LANGUAGE=a.locale, LANG=a.locale + '_RU.UTF-8' if a.locale == 'ru' else 'en_US.UTF-8',
            LC_ALL='ru_RU.UTF-8' if a.locale == 'ru' else 'en_US.UTF-8', HICS_FM_UI_LANGUAGE=a.locale, HICS_FM_SMOKE_CREATE_FILE='1', HICS_FM_EXPECTED_ROWS='4',
            HICS_FM_TEST_CREATE_FILE_CASE=scenario, HICS_FM_TEST_CREATE_FILE_NARROW=str(int(a.narrow)),
            HICS_FM_TEST_CREATE_FILE_TARGET=target.as_uri(), HICS_FM_SMOKE_OUTPUT=str(case / 'frame'))
        if a.portable and scenario == 'keyboard':
            config = private['config'] / 'hics-fm'
            config.mkdir()
            (config / 'config.toml').write_text('version = 1\n[kbd.bindings]\n"view.new_file" = ["Ctrl+Alt+F11", "Ctrl+Alt+F12"]\n')
            env['HICS_FM_TEST_PORTABLE_KEYS'] = '1'
        # File-backed logs avoid a full output pipe blocking the cancellation barrier.
        with (case / 'app.log').open('w') as app_log:
            process = subprocess.Popen([str(binary), '--smoke-test'], env=env, stdout=app_log,
                                       stderr=subprocess.STDOUT, umask=0o027)
            try:
                if scenario == 'menu-errors':
                    deadline = time.monotonic() + 30
                    checkpoint = case / 'frame.cancel-ready'
                    while not checkpoint.exists() and process.poll() is None and time.monotonic() < deadline:
                        time.sleep(0.02)  # Bounded observation tick; the file is the synchronization barrier.
                    fixture_check(checkpoint.exists(), invariant='application did not publish cancellation checkpoint')
                    fixture_check(inventory(home) == before, invariant='Escape changed namespace, bytes or identity')
                    journal = private['state'] / 'hics-fm/undo.jsonl'
                    fixture_check(not journal.exists() or journal.read_bytes() == b'', invariant='Escape wrote undo records')
                    (case / 'frame.cancel-continue').write_text('independent cancellation oracle passed\n')
                returncode = process.wait(timeout=40)
            finally:
                if process.poll() is None:
                    process.kill()
                    process.wait()
        log = (case / 'app.log').read_text(errors='replace')
        assert returncode == 0, (scenario, returncode, log[-6000:])
        assert 'PASS: create-file actual input and fresh selected identity' in log, log
        assert not any(error in log for error in ('hics-fm-qml:', 'ReferenceError:', 'TypeError:')), log
        evidence = json.loads((case / 'frame.json').read_text())
        assert evidence['ownerUnchanged'] and not evidence['editorOpen'] and evidence['modelCount'] == 5, evidence
        assert evidence['currentUri'] == target.as_uri() and len(evidence['selected']) == 1, evidence
        selected = evidence['selected'][0]
        assert selected['uri'] == target.as_uri() and selected['identity'], evidence
        after = inventory(home)
        created = after.pop(b'created-file.txt')
        assert created[0] == stat.S_IFREG and created[3] == b'' and after == before, (scenario, after)
        assert stat.S_IMODE(target.stat().st_mode) == 0o640, oct(target.stat().st_mode)
        assert selected['identity']['inode'] == str(created[2]), evidence
        assert selected['identity']['deviceMajor'] == os.major(created[1]), evidence
        assert selected['identity']['deviceMinor'] == os.minor(created[1]), evidence
        records = [json.loads(line) for line in (private['state'] / 'hics-fm/undo.jsonl').read_text().splitlines()]
        operations = {}
        for record in records:
            operations.setdefault(record['op'], []).append(record)
        successes = []
        rejected_targets = []
        for operation in operations.values():
            kinds = [record['k'] for record in operation]
            assert operation[0]['kind'] == 'create_file' and operation[0]['source'] is None, operation
            if kinds == ['op.begin', 'step.done', 'op.commit']:
                successes.append(operation)
            else:
                assert scenario == 'menu-errors' and kinds == ['op.begin', 'op.abort'], operation
                assert isinstance(operation[1]['reason'], str) and operation[1]['reason'], operation
                rejected_targets.append(operation[0]['target'])
        assert len(successes) == 1, records
        assert successes[0][0]['target'] == target.as_uri(), records
        assert successes[0][1]['created'] == target.as_uri() and successes[0][1]['step'] == 0, records
        assert successes[0][2]['items'] == 1 and successes[0][2]['bytes'] == 0, records
        allowed_rejections = {(home / name).as_uri() for name in ('occupied.txt', 'occupied-dir', 'dangling')}
        assert len(rejected_targets) == len(set(rejected_targets)), records
        assert set(rejected_targets).issubset(allowed_rejections), records
        if scenario == 'menu-errors':
            assert evidence['attempts'][0] == {'cancelled': True}, evidence
            assert [entry['name'] for entry in evidence['attempts'][1:]] == ['occupied.txt', 'occupied-dir', 'dangling'], evidence
            assert all(entry['rejected'] and entry['generation'] > 0 for entry in evidence['attempts'][1:]), evidence
        else:
            assert evidence['attempts'] == [], evidence
        fixture_check((case / 'frame.png').read_bytes().startswith(b'\x89PNG\r\n\x1a\n'))
        result['cases'].append(dict(case=scenario, passed=True, rawByteNamespaceIdentityContents=True,
                                   zeroByteRegularFile=True, umaskPreserved=True, singleCommittedCreateFileJournal=True))
        print('PASS independent create-file namespace/inode/bytes/journal:', scenario, flush=True)
    result['status'] = 'passed'
except BaseException as error:
    result['status'] = 'failed'
    result['error'] = dict(type=type(error).__name__, message=str(error))
    raise
finally:
    (output / 'result.json').write_text(json.dumps(result, indent=2) + '\n')
