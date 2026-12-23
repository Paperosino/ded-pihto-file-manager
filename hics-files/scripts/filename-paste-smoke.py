#!/usr/bin/env python3
"""Actual-app filename paste through F2/keys/menu, with an external precommit oracle.

Run under the existing root-owned shared lease:
  flock -n /var/tmp/dpfm/qa.lock python3 scripts/filename-paste-smoke.py ...
Controlled offscreen input is not physical compositor/PRIMARY/IME coverage.
"""
from fixture_checks import fixture_check
import argparse
import hashlib
import json
import os
from pathlib import Path
import signal
import subprocess
import time
from urllib.parse import quote_from_bytes
from fixture_inventory import inventory

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('--binary', type=Path, required=True)
parser.add_argument('--output', type=Path, required=True)
parser.add_argument('--view', choices=('icons', 'details'), default='details')
parser.add_argument('--case', choices=('newline-ctrlv', 'cap-shift-insert', 'raw-menu'))
parser.add_argument('--pending-pointer', action='store_true', help='same-stack raw click on disabled confirmation during clipboard read')
a = parser.parse_args()


def disk_path(path):
    path = path.resolve()
    if not path.is_relative_to('/var/tmp/dpfm'):
        parser.error('binary/output/scratch must be below /var/tmp/dpfm, never /tmp or /dev/shm')
    parent = path
    while not parent.exists():
        parent = parent.parent
    fs = subprocess.check_output(['findmnt', '-n', '-o', 'FSTYPE', '-T', str(parent)], text=True).strip()
    if not fs or fs in ('tmpfs', 'ramfs'):
        parser.error('fixture paths must be disk-backed (checked before mkdir)')
    return path


def save_inventory(path, entries):
    path.write_text(json.dumps({name.hex(): [*value[:3], value[3].hex() if isinstance(value[3], bytes)
                                           else value[3]] for name, value in entries.items()}, indent=2) + '\n')


binary = disk_path(a.binary).resolve(strict=True)
output = disk_path(a.output)
if output.exists():
    parser.error('output must be fresh')
output.mkdir(mode=0o700)
result = dict(status='running', view=a.view, pendingPointer=a.pending_pointer, appSha256=hashlib.sha256(binary.read_bytes()).hexdigest(), cases=[],
              unproved=['physical Wayland/X11 input', 'PRIMARY', 'IME/platform clipboard manager',
                        'screen-reader behavior', 'Tree/Columns/Gallery and other locales', 'bounded asynchronous foreign clipboard acquisition'])
base = {key: value for key, value in os.environ.items() if not key.startswith('HICS_FM_')}
cases = ('newline-ctrlv', 'cap-shift-insert', 'raw-menu')
try:
    for scenario in (a.case,) if a.case else cases:
        case = output / scenario
        home, runtime, temporary = case / 'home', case / 'run', case / 'tmp'
        for path in (home, runtime, temporary):
            disk_path(path).mkdir(parents=True, mode=0o700)
        (case / 'filename-paste-fixture').write_text('owned application paste fixture\n')
        names = (b'a.txt', b'b-\xff.txt', b'c.txt', b'.hidden')
        for index, name in enumerate(names):
            with open(os.fsencode(home) + b'/' + name, 'wb') as stream:
                stream.write(f'unique payload {index}\n'.encode())
        os.link(os.fsencode(home) + b'/a.txt', os.fsencode(home) + b'/x-hardlink')
        os.symlink(b'missing-target', os.fsencode(home) + b'/y-symlink')
        before = inventory(home)
        fixture_check(len(before) == 6 and before[b'y-symlink'][3] == b'missing-target')
        fixture_check(before[b'a.txt'][1:3], '==', before[b'x-hardlink'][1:3])
        save_inventory(case / 'inventory-before.json', before)
        if scenario == 'newline-ctrlv':
            source = b'a.txt'
            payload = 'line1\r\nline2\nline3'
            expected_text = 'line1 line2 line3.txt'
            target = expected_text.encode()
        elif scenario == 'cap-shift-insert':
            source = b'a.txt'
            payload = 'a' * 249 + 'e\u0301' + 'q' * 50
            expected_text = 'a' * 249 + '.txt'
            target = expected_text.encode()
            fixture_check(len(target) <= 255 and len((payload + '.txt').encode()) > 255)
        else:
            source = b'b-\xff.txt'
            payload = 'r-\\xFE\\n\\\\'
            expected_text = payload + '.txt'
            target = b'r-\xfe\n\\.txt'
        fixture_check(source in before and target not in before)

        def uri(name):
            return 'file://' + quote_from_bytes(os.fsencode(home) + b'/' + name, safe='/')

        env = base | dict(CUDA_CACHE_PATH=str(case / 'cuda-cache'), HICS_FM_TEST_FILENAME_PENDING_POINTER='1' if a.pending_pointer else '0', HOME=str(home), XDG_RUNTIME_DIR=str(runtime), TMPDIR=str(temporary),
            XDG_CONFIG_HOME=str(case / 'config'), XDG_DATA_HOME=str(case / 'data'),
            XDG_STATE_HOME=str(case / 'state'), XDG_CACHE_HOME=str(case / 'cache'),
            DBUS_SESSION_BUS_ADDRESS='unix:path=' + str(case / 'absent-bus'),
            QT_QPA_PLATFORM='offscreen', QT_QUICK_BACKEND='software', QT_FORCE_STDERR_LOGGING='1',
            LANGUAGE='en', LANG='en_US.UTF-8', LC_ALL='en_US.UTF-8',
            HICS_FM_SMOKE_FILENAME_PASTE='1', HICS_FM_EXPECTED_ROWS='5',
            HICS_FM_TEST_FILENAME_PASTE_VIEW=a.view, HICS_FM_TEST_FILENAME_PASTE_CASE=scenario, HICS_FM_TEST_FILENAME_PASTE_SOURCE=uri(source),
            HICS_FM_TEST_FILENAME_PASTE_TARGET=uri(target), HICS_FM_TEST_FILENAME_PASTE_PAYLOAD=payload,
            HICS_FM_TEST_FILENAME_PASTE_EXPECTED=expected_text, HICS_FM_SMOKE_OUTPUT=str(case / 'frame'))
        journal = case / 'state/hics-fm/undo.jsonl'

        def app_failure(reason, status=None):
            log = (case / 'app.log').read_text(errors='replace')
            lines = log.splitlines()
            first = next((index for index, line in enumerate(lines) if 'filename-paste stage' in line), None)
            first_failure = '\n'.join(lines[max(0, first - 2):first + 5]) if first is not None else '(no fixture failure marker)'
            return AssertionError(f'{reason}; app status={status}; log={case / "app.log"}\n'
                                  f'FIRST APP FAILURE:\n{first_failure}\nLOG TAIL:\n{log[-6000:]}')

        process = None
        with (case / 'app.log').open('w') as log_file:
            try:
                process = subprocess.Popen([str(binary), '--smoke-test'], env=env, stdout=log_file,
                                           stderr=subprocess.STDOUT, start_new_session=True)
                deadline = time.monotonic() + 34
                precommit = None
                while time.monotonic() < deadline:
                    if process.poll() is not None:
                        raise app_failure('application exited before external confirmation', process.returncode)
                    try:
                        precommit = json.loads((case / 'frame.precommit.json').read_text())
                        break
                    except (FileNotFoundError, json.JSONDecodeError):
                        time.sleep(0.02)  # Bounded fixture gate observation, never production synchronization.
                if precommit is None:
                    raise app_failure('external precommit gate deadline', process.poll())
                fixture_check(inventory(home) == before, invariant='namespace changed before actual Enter confirmation')
                fixture_check(not journal.exists() or not journal.read_text().strip(), invariant='journal mutation before actual confirmation')
                assert precommit['view'] == a.view and precommit['mode'] == ('icons' if a.view == 'icons' else 'list'), precommit
                receipt = precommit['sourceReceipt']
                assert len(receipt) == 1 and receipt[0]['uri'] == uri(source) and receipt[0]['identity'], precommit
                snap = precommit['snapshot']
                assert snap['sourceReceipt'] == snap['frozenReceipt'] == receipt, precommit
                assert snap['editorOpen'] and snap['target'] == snap['currentUri'] == uri(source) and snap['text'] == expected_text, precommit
                assert not snap['error'] and not snap['pasteRejected'] and not snap['readOnly'], precommit
                steps = precommit['steps']
                assert [step['label'] for step in steps] == (['initial F2', 'malformed menu paste refused'] if scenario == 'raw-menu'
                                                           else ['initial F2', 'pending paste confirmations refused']) + ['paste result', 'Undo', 'Redo'], steps
                for step in steps:
                    assert step['paneCurrentIndex'] == step['viewportCurrentIndex'] >= 0, step
                    assert step['mode'] == ('icons' if a.view == 'icons' else 'list'), step
                    assert not step['preparationError'] and not step['portalError'] and not step['activationOwnerPresent'], step
                    assert step['sourceReceipt'] == step['frozenReceipt'] == receipt and step['target'] == uri(source), step
                assert steps[-2]['text'] == steps[0]['text'] and steps[-1]['text'] == expected_text, steps
                for suffix in ('precommit', 'invalid') if scenario == 'raw-menu' else ('precommit',):
                    image = (case / f'frame.{suffix}.png').read_bytes()
                    fixture_check(image.startswith(b'\x89PNG\r\n\x1a\n') and len(image) > 8)
                save_inventory(case / 'inventory-precommit.json', inventory(home))
                (case / 'precommit-oracle.json').write_text(json.dumps(dict(namespaceUnchanged=True,
                    journalEmpty=True, sourceReceipt=receipt), indent=2) + '\n')
                # Only this completed independent oracle releases the application's
                # real Enter key; the driver never performs the rename itself.
                (case / 'frame.confirm').write_text('external namespace/journal oracle passed\n')
                try:
                    process.wait(timeout=max(1, deadline - time.monotonic()))
                except subprocess.TimeoutExpired:
                    raise app_failure('application deadline after actual confirmation', process.poll())
                if process.returncode != 0:
                    raise app_failure('application failed after actual confirmation', process.returncode)
            finally:
                if process is not None and process.poll() is None:
                    os.killpg(process.pid, signal.SIGTERM)
                    try:
                        process.wait(timeout=2)
                    except subprocess.TimeoutExpired:
                        os.killpg(process.pid, signal.SIGKILL)
                        process.wait(timeout=2)
        log = (case / 'app.log').read_text()
        assert f'PASS: filename paste case={scenario} ' in log, log[-6000:]
        assert not any(error in log for error in ('hics-fm-qml:', 'ReferenceError:', 'TypeError:')), log
        evidence = json.loads((case / 'frame.json').read_text())
        assert evidence['view'] == a.view and evidence['mode'] == ('icons' if a.view == 'icons' else 'list'), evidence
        assert evidence['paneCurrentIndex'] == evidence['viewportCurrentIndex'] >= 0 and evidence['currentUri'] == uri(target), evidence
        assert evidence['confirmed'] and not evidence['editorOpen'] and evidence['sourceReceipt'] == receipt, evidence
        assert len(evidence['selected']) == 1 and evidence['selected'][0]['uri'] == uri(target), evidence
        assert evidence['selected'][0]['identity'] == receipt[0]['identity'], evidence
        expected = dict(before)
        expected[target] = expected.pop(source)
        after = inventory(home)
        save_inventory(case / 'inventory-after.json', after)
        fixture_check(after == expected, invariant='full byte-preserving no-follow namespace differs after confirmation')
        records = [json.loads(line) for line in journal.read_text().splitlines()]
        assert [record['k'] for record in records] == ['op.begin', 'step.done', 'op.commit'], records
        assert len({record['op'] for record in records}) == 1 and records[0]['kind'] == 'rename', records
        assert records[0]['source'] == uri(source) and records[0]['target'] == uri(target), records
        assert records[1]['created'] == uri(target), records
        image = (case / 'frame.result.png').read_bytes()
        fixture_check(image.startswith(b'\x89PNG\r\n\x1a\n') and len(image) > 8)
        result['cases'].append(dict(case=scenario, status='pass', precommitOracle=True,
                                    sourceHex=source.hex(), targetHex=target.hex()))
    result['status'] = 'pass'
except BaseException as error:
    result['status'] = 'failed'
    result['error'] = repr(error)
    raise
finally:
    (output / 'result.json').write_text(json.dumps(result, indent=2) + '\n')
print(json.dumps(result, indent=2))
