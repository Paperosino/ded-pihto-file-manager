#!/usr/bin/env python3
"""Real Tree Delete/context Trash input with independent no-follow disk oracles."""
from fixture_checks import fixture_check
import argparse
import hashlib
import json
import os
import re
from pathlib import Path
import stat
import subprocess
from urllib.parse import unquote_to_bytes
from fixture_inventory import inventory

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('--binary', type=Path, required=True)
parser.add_argument('--output', type=Path, required=True)
parser.add_argument('--narrow', action='store_true')
parser.add_argument('--language', choices=('ru', 'en'), default='ru')
parser.add_argument('--reduced', action='store_true')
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


def identity_matches(record, path):
    actual = path.lstat()
    return (record['device_major'], record['device_minor'], record['inode']) == (
        os.major(actual.st_dev), os.minor(actual.st_dev), actual.st_ino)


def verify_journal(journal, prefix, receipts):
    data = journal.read_bytes()
    fixture_check(data.startswith(prefix), invariant='existing journal changed')
    rows = [json.loads(line) for line in data[len(prefix):].splitlines()]
    assert len(rows) == 3 * len(receipts), (journal, rows)
    remaining = dict(receipts)
    seen = set()
    for start in range(0, len(rows), 3):
        begin, step, commit = rows[start:start+3]
        op = begin['op']
        assert re.fullmatch('[0-7][0-9A-HJKMNP-TV-Z]{25}', op) and op not in seen, op
        seen.add(op)
        assert [begin['k'], step['k'], commit['k']] == ['op.begin', 'step.done', 'op.commit'], op
        assert step['op'] == commit['op'] == op and step['step'] == 0 and commit['items'] == 1, op
        assert begin['kind'] == 'trash' and begin['source'] in remaining, begin
        parent, payload, info = remaining.pop(begin['source'])
        assert step['created'] == payload.as_uri() and step['tmp'] is None, step
        assert begin['observed'] == step['observed'] and identity_matches(step['observed'], payload), step
        for anchor, path in zip(step['trash_anchors'], (parent, payload.parent, info), strict=True):
            assert identity_matches(anchor, path), (op, anchor, path)
    assert not remaining, remaining


output = disk_path(a.output)
binary = disk_path(a.binary).resolve(strict=True)
disk_path(Path('/var/tmp/dpfm/tmp')).mkdir(exist_ok=True)
if output.exists():
    parser.error('output must be fresh')
output.mkdir(mode=0o700)
result = dict(status='running', appSha256=hashlib.sha256(binary.read_bytes()).hexdigest(),
              language=a.language, narrow=a.narrow, reduced=a.reduced, cases=[])
base = {k: v for k, v in os.environ.items() if not k.startswith('HICS_FM_')}
try:
    for kind in ('files', 'links', 'directories', 'parent-child'):
        for mouse in (False, True):
            name = kind + ('-mouse' if mouse else '-keyboard')
            case = output / name
            home = case / 'home'
            for folder in ('one', 'two'):
                (home / folder).mkdir(parents=True)
            (case / 'tree-trash-fixture').write_text('owned Tree Trash fixture\n')
            # The same basename is deliberately selected in two different parents.
            sources = (b'one/a.txt', b'two/a.txt')
            external = case / 'referents'
            external.mkdir()
            (external / 'live').write_bytes(b'outside HOME: must never be followed or removed')
            if kind == 'files':
                (home / 'one/a.txt').write_bytes(b'first nested source')
                (home / 'two/a.txt').write_bytes(b'second nested source')
            elif kind == 'links':
                (home / 'one/a.txt').symlink_to(external / 'live')
                (home / 'two/a.txt').symlink_to(external / 'missing')
            elif kind == 'directories':
                for folder in ('one', 'two'):
                    directory = home / folder / 'a.txt'
                    directory.mkdir()
                    (directory / '.hidden').write_bytes(folder.encode() + b' hidden child')
                    (directory / 'dangling').symlink_to('absent')
            else:
                directory = home / 'one/a.txt'
                directory.mkdir()
                (directory / 'child.txt').write_bytes(b'selected child remains inside parent')
                (directory / '.hidden').write_bytes(b'unselected child travels with parent')
                (directory / 'dangling').symlink_to('absent')
                (home / 'one/keep.txt').write_bytes(b'parent successor')
                sources = (b'one/a.txt',)
            (home / 'two/keep.txt').write_bytes(b'never selected successor')
            (home / 'one/.hidden-keep').write_bytes(b'unselected hidden bytes')
            (home / 'one/dangling').symlink_to('missing')
            (home / 'two/keep-link').symlink_to('keep.txt')
            before, outside_before = inventory(home), inventory(external)
            for source in sources:
                entry = before[source]
                fixture_check(stat.S_ISREG(entry[0]) if kind == 'files' else stat.S_ISLNK(entry[0]) if kind == 'links' else stat.S_ISDIR(entry[0]))
            if kind == 'links':
                fixture_check(before[sources[0]][-1], '==', os.fsencode(external / 'live'))
                fixture_check(before[sources[1]][-1], '==', os.fsencode(external / 'missing'))
            data, state = case / 'data', case / 'state'
            trash = data / 'Trash'
            (trash / 'files').mkdir(parents=True)
            (trash / 'info').mkdir()
            # Private Trash is the only permitted target; existing entries survive.
            (trash / 'files/keep').write_bytes(b'preexisting Trash entry')
            (trash / 'info/keep.trashinfo').write_text('[Trash Info]\nPath=/sentinel\nDeletionDate=2000-01-01T00:00:00\n')
            trash_before = inventory(trash)
            journal = state / 'hics-fm/undo.jsonl'
            journal_before = journal.read_bytes() if journal.exists() else None
            env = base | dict(HOME=str(home), XDG_CONFIG_HOME=str(case / 'config'),
                XDG_STATE_HOME=str(state), XDG_DATA_HOME=str(data), XDG_CACHE_HOME=str(case / 'cache'),
                TMPDIR='/var/tmp/dpfm/tmp', QT_QPA_PLATFORM='offscreen', QT_QUICK_BACKEND='software',
                QT_FORCE_STDERR_LOGGING='1', LANGUAGE=a.language,
                LANG=a.language + '_' + ('RU' if a.language == 'ru' else 'US') + '.UTF-8',
                DBUS_SESSION_BUS_ADDRESS='unix:path=' + str(case / 'absent-bus'),
                HICS_FM_SMOKE_TREE_TRASH='1', HICS_FM_EXPECTED_ROWS='2',
                HICS_FM_TEST_TREE_TRASH_MOUSE=str(int(mouse)),
                HICS_FM_TEST_TREE_TRASH_COVERED_CHILD=str(int(kind == 'parent-child')), HICS_FM_SMOKE_OUTPUT=str(case / 'result.png'))
            env['LC_ALL'] = env['LANG']
            if a.narrow:
                env['HICS_FM_SMOKE_NARROW'] = '1'
            if a.reduced:
                env['HICS_FM_REDUCED_MOTION'] = '1'
            completed = subprocess.run([str(binary), '--smoke-test'], env=env, capture_output=True, text=True, timeout=40)
            log = completed.stdout + completed.stderr
            (case / 'app.log').write_text(log)
            assert completed.returncode == 0, (name, completed.returncode, log[-6000:])
            assert 'PASS: tree mixed-parent trash via ' + ('context mouse' if mouse else 'Delete') in log, log
            assert 'PASS: Tree deletion focuses the next surviving row from the original projection' in log, log
            assert not any(error in log for error in ('hics-fm-qml:', 'ReferenceError:', 'TypeError:')), log
            for screenshot in ['result.png'] + (['result.png.context.png'] if mouse else []):
                fixture_check((case / screenshot).read_bytes().startswith(b'\x89PNG\r\n\x1a\n'))
            expected = {path: entry for path, entry in before.items()
                        if not any(path == source or path.startswith(source + b'/') for source in sources)}
            assert inventory(home) == expected, (name, expected, inventory(home))
            assert inventory(external) == outside_before, (name, 'symlink referent changed')
            after = inventory(trash)
            fixture_check(all(after.get(path) == entry for path, entry in trash_before.items()), invariant='existing Trash changed')
            added = set(after) - set(trash_before)
            info_paths = {path for path in added if path.startswith(b'info/')}
            assert len(info_paths) == len(sources), (name, added)
            observed, expected_added, expected_cache = set(), set(), {}
            receipts = {}
            for info in info_paths:
                assert stat.S_ISREG(after[info][0]), after[info]
                lines = after[info][-1].splitlines()
                assert lines[0] == b'[Trash Info]', lines
                fields = dict(line.split(b'=', 1) for line in lines[1:] if b'=' in line)
                original = unquote_to_bytes(fields[b'Path'])
                assert fields[b'DeletionDate'], fields
                source = next((source for source in sources if original == os.fsencode(home) + b'/' + source), None)
                assert source is not None and source not in observed, (original, observed)
                observed.add(source)
                target = b'files/' + info[len(b'info/'):-len(b'.trashinfo')]
                source_path = home / os.fsdecode(source)
                receipts[source_path.as_uri()] = (source_path.parent, trash / os.fsdecode(target), trash / os.fsdecode(info))
                expected_added.add(info)
                if stat.S_ISDIR(before[source][0]):
                    # Independently walk actual objects with lstat; links contribute
                    # their own allocated blocks and never their referent's data.
                    def allocated_bytes(path):
                        metadata = os.lstat(path)
                        total = metadata.st_blocks * 512
                        if stat.S_ISDIR(metadata.st_mode):
                            with os.scandir(path) as children:
                                total += sum(allocated_bytes(child.path) for child in children)
                        return total

                    target_path = os.fsencode(trash) + b'/' + target
                    info_path = os.fsencode(trash) + b'/' + info
                    expected_cache[target[len(b'files/'):]] = (
                        allocated_bytes(target_path), os.lstat(info_path).st_mtime_ns // 1_000_000_000)
                for path, entry in before.items():
                    if path == source or path.startswith(source + b'/'):
                        relocated = target + path[len(source):]
                        assert after.get(relocated) == entry, (name, source, relocated, entry, after.get(relocated))
                        expected_added.add(relocated)
            cache = after.get(b'directorysizes')
            assert cache is not None and stat.S_ISREG(cache[0]), (name, 'missing/nonregular directorysizes', cache)
            observed_cache = {}
            for line in cache[-1].splitlines():
                fields = line.split(b' ', 2)
                assert len(fields) == 3 and fields[0].isdigit() and fields[1].isdigit(), (name, line)
                encoded = fields[2]
                assert encoded and not re.search(br'%(?![0-9A-Fa-f]{2})', encoded), (name, line)
                decoded = unquote_to_bytes(encoded)
                assert decoded not in (b'', b'.', b'..') and b'/' not in decoded and b'\0' not in decoded, (name, line)
                assert decoded not in observed_cache, (name, 'duplicate directorysizes entry', decoded)
                observed_cache[decoded] = (int(fields[0]), int(fields[1]))
            assert observed_cache == expected_cache, (name, 'directorysizes mismatch', observed_cache, expected_cache)
            expected_added.add(b'directorysizes')
            assert observed == set(sources) and added == expected_added, (name, added, expected_added)
            verify_journal(journal, journal_before or b'', receipts)
            result['cases'].append(dict(name=name, passed=True))
            print('PASS independent private Trash original-path/inode/link-safe bytes/namespace/journal:', name, flush=True)
    result['status'] = 'passed'
except BaseException as error:
    result['status'] = 'failed'
    result['error'] = dict(type=type(error).__name__, message=str(error))
    raise
finally:
    (output / 'result.json').write_text(json.dumps(result, indent=2) + '\n')
