#!/usr/bin/env python3
"""Real Tree F2/context rename input with independent no-follow disk oracles."""
from fixture_checks import fixture_check
import argparse
import hashlib
import json
import os
from pathlib import Path
import stat
import subprocess
from urllib.parse import quote_from_bytes
from fixture_inventory import inventory

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('--binary', type=Path, required=True)
parser.add_argument('--output', type=Path, required=True)
parser.add_argument('--narrow', action='store_true')
parser.add_argument('--language', choices=('ru', 'en'), default='ru')
parser.add_argument('--reduced', action='store_true')
case_routes = [('file', False), ('file', True), ('directory', True), ('directory-refresh', True),
               ('directory-retained', False), ('directory-retained', True), ('bytes', False),
               ('conflict', True), ('escape', False), ('swap', False)]
case_names = [kind + ('-menu' if mouse else '-F2') for kind, mouse in case_routes]
parser.add_argument('--case', choices=case_names, help='run exactly one named case; default runs all ten')
a = parser.parse_args()


def disk_path(path):
    path = path.resolve()
    if not str(path).startswith('/var/tmp/dpfm/'):
        parser.error('binary, output and scratch must be below /var/tmp/dpfm/')
    existing = path
    while not existing.exists():
        existing = existing.parent
    filesystem = subprocess.check_output(['findmnt', '-n', '-o', 'FSTYPE', '-T', str(existing)], text=True).strip()
    if filesystem in ('tmpfs', 'ramfs') or not filesystem:
        parser.error('disk-backed paths are required')
    return path


output = disk_path(a.output)
binary = disk_path(a.binary).resolve(strict=True)
disk_path(Path('/var/tmp/dpfm/tmp')).mkdir(exist_ok=True)
if output.exists():
    parser.error('output must be fresh')
output.mkdir(mode=0o700)
result = dict(status='running', appSha256=hashlib.sha256(binary.read_bytes()).hexdigest(),
              language=a.language, narrow=a.narrow, reduced=a.reduced, selectedCase=a.case,
              selectedCases=[a.case] if a.case else case_names, cases=[])
base = {k: v for k, v in os.environ.items() if not k.startswith('HICS_FM_')}
try:
    for kind, mouse in case_routes:
        name = kind + ('-menu' if mouse else '-F2')
        if a.case and name != a.case:
            continue
        case = output / name
        home = case / 'home'
        runtime = case / 'run'
        runtime.mkdir(parents=True, mode=0o700)
        for folder in ('one', 'two'):
            (home / folder).mkdir(parents=True)
        (case / 'tree-rename-fixture').write_text('owned Tree rename fixture\n')
        raw_name = b'bad-\xff.txt' if kind == 'bytes' else b'a.txt'
        source = b'one/' + raw_name
        target = b'one/' + (b'new-\xff.txt' if kind == 'bytes' else b'renamed.txt')
        source_path = os.fsencode(home) + b'/' + source
        if kind in ('directory', 'directory-refresh', 'directory-retained'):
            os.mkdir(source_path)
            with open(source_path + b'/.hidden', 'wb') as f:
                f.write(b'directory payload')
            os.symlink(b'absent', source_path + b'/dangling')
            # Component-boundary sibling must not follow a lexical prefix rename.
            os.mkdir(source_path + b'-sibling')
            with open(source_path + b'-sibling/keep.txt', 'wb') as f:
                f.write(b'unselected prefix sibling')
        else:
            with open(source_path, 'wb') as f:
                f.write(b'original nested bytes')
        (home / 'two/a.txt').write_bytes(b'unselected same basename')
        (home / 'one/keep.txt').write_bytes(b'untouched sibling')
        if kind == 'conflict':
            (home / 'one/renamed.txt').write_bytes(b'occupied target')
        before = inventory(home)
        def uri(relative):
            return 'file://' + quote_from_bytes(os.fsencode(home) + b'/' + relative, safe='/')
        env = base | dict(HOME=str(home), XDG_CONFIG_HOME=str(case / 'config'),
            XDG_STATE_HOME=str(case / 'state'), XDG_DATA_HOME=str(case / 'data'),
            XDG_CACHE_HOME=str(case / 'cache'), XDG_RUNTIME_DIR=str(runtime), TMPDIR='/var/tmp/dpfm/tmp',
            QT_QPA_PLATFORM='offscreen', QT_QUICK_BACKEND='software', QT_FORCE_STDERR_LOGGING='1',
            LANGUAGE=a.language, LANG=a.language + '_' + ('RU' if a.language == 'ru' else 'US') + '.UTF-8',
            DBUS_SESSION_BUS_ADDRESS='unix:path=' + str(case / 'absent-bus'),
            HICS_FM_SMOKE_TREE_RENAME='1', HICS_FM_EXPECTED_ROWS='2',
            HICS_FM_TEST_TREE_RENAME_MOUSE=str(int(mouse)), HICS_FM_TEST_TREE_RENAME_CASE=kind,
            HICS_FM_TEST_TREE_RENAME_SOURCE=uri(source), HICS_FM_TEST_TREE_RENAME_TARGET=uri(target),
            HICS_FM_TEST_TREE_RENAME_TYPED=r'new-\xFF.txt' if kind == 'bytes' else 'renamed.txt',
            HICS_FM_SMOKE_OUTPUT=str(case / 'frame'))
        env['LC_ALL'] = env['LANG']
        if a.narrow:
            env['HICS_FM_SMOKE_NARROW'] = '1'
        if a.reduced:
            env['HICS_FM_REDUCED_MOTION'] = '1'
        completed = subprocess.run([str(binary), '--smoke-test'], env=env, capture_output=True, text=True, timeout=40)
        log = completed.stdout + completed.stderr
        (case / 'app.log').write_text(log)
        assert completed.returncode == 0, (name, completed.returncode, log[-6000:])
        assert 'PASS: Tree rename real input case=' + kind in log, log
        if kind in ('directory', 'directory-refresh'):
            assert 'PASS: Tree rename preserves physical directory expansion and visible dangling child at new URI' in log, log
        assert not any(error in log for error in ('hics-fm-qml:', 'ReferenceError:', 'TypeError:')), log
        screenshots = ['editor', 'result'] + (['context'] if mouse else []) + (['error'] if kind in ('conflict', 'swap') else [])
        for suffix in screenshots:
            fixture_check((case / ('frame.' + suffix + '.png')).read_bytes().startswith(b'\x89PNG\r\n\x1a\n'))
        support_tail_scrolled = 'PASS: Tree rename overflowing error tail reached by real wheel with anchored field and retained draft' in log
        if support_tail_scrolled:
            fixture_check((case / 'frame.error-tail.png').read_bytes().startswith(b'\x89PNG\r\n\x1a\n'))
        if kind == 'directory-refresh':
            assert 'PASS: controlled read refresh retained typed Tree rename draft before checked submit' in log, log
        if kind == 'directory-retained':
            assert 'PASS: Tree rename retained hidden descendant original identity, parent lead and cursor after physical expansion' in log, log
            captured = json.loads(next(line.split('=', 1)[1] for line in log.splitlines() if line.startswith('TREE_RENAME_RETAINED_BEFORE=')))
            restored = json.loads(next(line.split('=', 1)[1] for line in log.splitlines() if line.startswith('TREE_RENAME_RETAINED_AFTER=')))
            assert len(captured) == 1 and captured[0]['uri'] == uri(source + b'/dangling'), captured
            child_identity = captured[0]['identity']
            child_stat = before[source + b'/dangling']
            assert (child_identity['deviceMajor'], child_identity['deviceMinor'], int(child_identity['inode'])) == (os.major(child_stat[1]), os.minor(child_stat[1]), child_stat[2]), captured
            assert len(restored) == 2 and {r['uri'] for r in restored} == {uri(target), uri(target + b'/dangling')}, restored
            assert next(r['identity'] for r in restored if r['uri'] == uri(target + b'/dangling')) == child_identity, restored
        after = inventory(home)
        expected = dict(before)
        success = kind not in ('conflict', 'escape', 'swap')
        if success:
            for path in before:
                if path == source or path.startswith(source + b'/'):
                    expected[target + path[len(source):]] = expected.pop(path)
        elif kind == 'swap':
            expected[b'one/original.saved'] = expected[source]
            replacement = after[source]
            fixture_check(replacement[:1] == before[source][:1] and replacement[2] != before[source][2] and replacement[-1] == b'replacement')
            expected[source] = replacement
        assert after == expected, (name, expected, after)
        journal = case / 'state/hics-fm/undo.jsonl'
        records = [json.loads(line) for line in journal.read_text().splitlines()] if journal.exists() else []
        if success:
            assert [record['k'] for record in records] == ['op.begin', 'step.done', 'op.commit'], records
            assert len({record['op'] for record in records}) == 1, records
            assert records[0]['kind'] == 'rename' and records[0]['source'] == uri(source) and records[0]['target'] == uri(target), records
            assert records[1]['created'] == uri(target), records
        elif kind == 'escape':
            assert records == [], records
        else:
            assert all(record['k'] not in ('step.done', 'op.commit') for record in records), records
            assert all(record.get('source', uri(source)) == uri(source) and record.get('target', uri(target)) == uri(target) for record in records), records
        result['cases'].append(dict(name=name, passed=True, controlledSwap=kind == 'swap', controlledReadRefresh=kind == 'directory-refresh', retainedHiddenDescendant=kind == 'directory-retained', supportTailScrolled=support_tail_scrolled))
        print('PASS independent Tree rename inode/bytes/namespace/journal:', name, flush=True)
    result['status'] = 'passed'
except BaseException as error:
    result['status'] = 'failed'
    result['error'] = dict(type=type(error).__name__, message=str(error))
    raise
finally:
    (output / 'result.json').write_text(json.dumps(result, indent=2) + '\n')
