#!/usr/bin/env python3
"""Controlled real mkdir Enter and newer filter click; independent disk/journal oracle."""
from fixture_checks import fixture_check
import argparse
import hashlib
import json
import os
from pathlib import Path
import stat
import subprocess

from fixture_inventory import inventory

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('--binary', type=Path, required=True)
parser.add_argument('--output', type=Path, required=True)
parser.add_argument('--case', choices=('normal', 'latest-pointer'))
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
              unproved=['other representations', 'pane/menu switching during mkdir', 'physical compositor input'])
base = {key: value for key, value in os.environ.items() if not key.startswith('HICS_FM_')}
try:
    for scenario in (a.case,) if a.case else ('normal', 'latest-pointer'):
        case = output / scenario
        home = case / 'home'
        runtime = case / 'run'
        home.mkdir(parents=True)
        runtime.mkdir(mode=0o700)
        (case / 'entry-completion-fixture').write_text('owned mkdir completion fixture\n')
        for name in ('a.txt', 'b.txt', 'c.txt'):
            (home / name).write_bytes(('unique ' + name).encode())
        before = inventory(home)
        target = home / 'created-folder'
        env = base | dict(HOME=str(home), XDG_CONFIG_HOME=str(case / 'config'),
            XDG_DATA_HOME=str(case / 'data'), XDG_STATE_HOME=str(case / 'state'),
            XDG_CACHE_HOME=str(case / 'cache'), XDG_RUNTIME_DIR=str(runtime), TMPDIR=str(scratch),
            DBUS_SESSION_BUS_ADDRESS='unix:path=' + str(case / 'absent-bus'),
            QT_QPA_PLATFORM='offscreen', QT_QUICK_BACKEND='software', QT_FORCE_STDERR_LOGGING='1',
            LANGUAGE='en', LANG='en_US.UTF-8', LC_ALL='en_US.UTF-8',
            HICS_FM_SMOKE_ENTRY_COMPLETION='1', HICS_FM_EXPECTED_ROWS='3',
            HICS_FM_TEST_ENTRY_COMPLETION_CASE=scenario,
            HICS_FM_TEST_ENTRY_COMPLETION_TARGET=target.as_uri(), HICS_FM_SMOKE_OUTPUT=str(case / 'frame'))
        completed = subprocess.run([str(binary), '--smoke-test'], env=env, capture_output=True, text=True, timeout=40)
        log = completed.stdout + completed.stderr
        (case / 'app.log').write_text(log)
        assert completed.returncode == 0, (scenario, completed.returncode, log[-6000:])
        assert 'PASS: mkdir entry completion real Enter preserves intended focus and published identity' in log, log
        assert not any(error in log for error in ('hics-fm-qml:', 'ReferenceError:', 'TypeError:')), log
        marker = ' then actual filter click' if scenario == 'latest-pointer' else ' without newer input'
        assert 'CONTROLLED MKDIR: real Enter creating=true' + marker + ' in same dispatch' in log, log
        evidence = json.loads((case / 'frame.json').read_text())
        admission, first, final = evidence['admission'], evidence['firstTerminalFrame'], evidence['finalFocus']
        assert admission['creatingDirectory'] and admission['ownerUnchanged'] and admission['draft'] == 'created-folder', evidence
        assert first['frame'] > first['completionBarrier'] and first['ownerUnchanged'] and not first['creatingDirectory'], evidence
        assert not first['editorOpen'] and not final['editorOpen'] and final['ownerUnchanged'], evidence
        assert admission['inputRevision'] == first['inputRevision'] == final['inputRevision'], evidence
        focus = 'filterFocus' if scenario == 'latest-pointer' else 'contentFocus'
        assert first[focus] and final[focus], evidence
        if scenario == 'latest-pointer':
            assert admission['filterFocus'], evidence
        assert evidence['currentUri'] == target.as_uri() and len(evidence['selected']) == 1, evidence
        selected = evidence['selected'][0]
        assert selected['uri'] == target.as_uri() and selected['identity'], evidence
        after = inventory(home)
        created = after.pop(b'created-folder')
        assert created[0] == stat.S_IFDIR and created[3] is None and after == before, (scenario, after)
        assert selected['identity']['inode'] == str(created[2]), evidence
        assert selected['identity']['deviceMajor'] == os.major(created[1]), evidence
        assert selected['identity']['deviceMinor'] == os.minor(created[1]), evidence
        records = [json.loads(line) for line in (case / 'state/hics-fm/undo.jsonl').read_text().splitlines()]
        assert [record['k'] for record in records] == ['op.begin', 'step.done', 'op.commit'], records
        assert len({record['op'] for record in records}) == 1, records
        assert records[0]['kind'] == 'mkdir' and records[0]['target'] == target.as_uri(), records
        assert records[1]['created'] == target.as_uri(), records
        png = (case / 'frame.png').read_bytes()
        fixture_check(len(png) > 8 and png.startswith(b'\x89PNG\r\n\x1a\n'))
        result['cases'].append(dict(case=scenario, passed=True, firstTerminalFreshFrame=True,
                                   independentNamespaceInodeBytesJournal=True))
        print('PASS independent mkdir completion focus/namespace/inode/bytes/journal:', scenario, flush=True)
    result['status'] = 'passed'
except BaseException as error:
    result['status'] = 'failed'
    result['error'] = dict(type=type(error).__name__, message=str(error))
    raise
finally:
    (output / 'result.json').write_text(json.dumps(result, indent=2) + '\n')
