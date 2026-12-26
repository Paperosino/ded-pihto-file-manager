#!/usr/bin/env python3
"""Tree mixed-parent operations through actual input and independent disk oracles."""
from fixture_checks import fixture_check
import argparse
import hashlib
import json
import os
import stat
from pathlib import Path
import subprocess
from fixture_inventory import inventory

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('--binary', type=Path, required=True)
parser.add_argument('--output', type=Path, required=True)
parser.add_argument('--narrow', action='store_true')
parser.add_argument('--language', choices=('ru', 'en'), default='ru')
parser.add_argument('--reduced', action='store_true')
parser.add_argument('--renderer', choices=('software', 'opengl'), default='software')
a = parser.parse_args()
output = a.output.resolve()
if not str(output).startswith('/var/tmp/dpfm/') or output.exists():
    parser.error('output must be fresh below /var/tmp/dpfm/')
output.mkdir(mode=0o700)
binary = a.binary.resolve(strict=True)
result = dict(status='running', appSha256=hashlib.sha256(binary.read_bytes()).hexdigest(),
              language=a.language, narrow=a.narrow, reduced=a.reduced, renderer=a.renderer, cases=[])
base = {k: v for k, v in os.environ.items() if not k.startswith('HICS_FM_')}
try:
    for kind, mouse in [('move', True), ('delete', False), ('delete', True)]:
        name = kind + ('-mouse' if mouse else '-keyboard')
        case = output / name
        home = case / 'home'
        for folder in ('one', 'two', 'destination'):
            (home / folder).mkdir(parents=True)
        (case / 'tree-destructive-fixture').write_text('owned tree operation fixture\n')
        (home / 'one/a.txt').write_bytes(b'first nested source')
        (home / 'two/b.txt').write_bytes(b'second nested source')
        (home / 'two/keep.txt').write_bytes(b'never selected')
        # Unselected links include a dangling link. The oracle records their own
        # inode and raw link target, rather than following them or touching referents.
        (home / 'one/dangling').symlink_to('missing')
        (home / 'two/keep-link').symlink_to('keep.txt')
        other_name = case / "unselected-hardlink"
        linked = kind == "delete" and mouse
        if linked:
            os.link(home / "two/b.txt", other_name)
            fixture_check(other_name.stat().st_nlink, "==", 2)
        before = inventory(home)
        fixture_check(before[b'one/a.txt'][-1], '==', b'first nested source')
        fixture_check(before[b'two/b.txt'][-1], '==', b'second nested source')
        fixture_check(before[b'two/keep.txt'][-1], '==', b'never selected')
        for link, target in [(b'one/dangling', b'missing'), (b'two/keep-link', b'keep.txt')]:
            assert stat.S_ISLNK(before[link][0]) and before[link][-1] == target, before[link]
        env = base | dict(CUDA_CACHE_PATH=str(case / 'cuda-cache'), HOME=str(home), XDG_CONFIG_HOME=str(case / 'config'),
            XDG_STATE_HOME=str(case / 'state'), XDG_DATA_HOME=str(case / 'data'),
            XDG_CACHE_HOME=str(case / 'cache'), TMPDIR='/var/tmp/dpfm/tmp',
            QT_QPA_PLATFORM='offscreen', QT_QUICK_BACKEND='software',
            QT_FORCE_STDERR_LOGGING='1',
            LANGUAGE=a.language, LANG=a.language + '_' + ('RU' if a.language == 'ru' else 'US') + '.UTF-8',
            DBUS_SESSION_BUS_ADDRESS='unix:path=' + str(case / 'absent-bus'),
            HICS_FM_SMOKE_TREE_DESTRUCTIVE='1', HICS_FM_EXPECTED_ROWS='3',
            HICS_FM_TEST_TREE_DESTRUCTIVE_KIND=kind, HICS_FM_TEST_TREE_DELETE_MOUSE=str(int(mouse)),
            HICS_FM_SMOKE_OUTPUT=str(case / 'result.png'))
        env['LC_ALL'] = env['LANG']
        if a.narrow:
            env['HICS_FM_SMOKE_NARROW'] = '1'
        if a.reduced:
            env['HICS_FM_REDUCED_MOTION'] = '1'
        if a.renderer == 'opengl':
            env.update(QT_QUICK_BACKEND='rhi', EGL_PLATFORM='surfaceless', QSG_RHI_BACKEND='opengl',
                       QSG_INFO='1', HICS_FM_SMOKE_GPU='1')
        completed = subprocess.run([str(binary), '--smoke-test'], env=env, capture_output=True, text=True, timeout=40)
        text = completed.stdout + completed.stderr
        (case / 'app.log').write_text(text)
        assert completed.returncode == 0, (name, completed.returncode, text[-6000:])
        if a.renderer == 'opengl':
            assert 'Creating QRhi with backend OpenGL' in text and 'Created OpenGL context' in text, text
        assert 'PASS: tree mixed-parent ' + kind in text, text
        assert not any(error in text for error in ('hics-fm-qml:', 'ReferenceError:', 'TypeError:')), text
        fixture_check((case / 'result.png').read_bytes().startswith(b'\x89PNG\r\n\x1a\n'))
        fixture_check((case / 'result.png.confirmation.png').read_bytes().startswith(b'\x89PNG\r\n\x1a\n'))
        if mouse:
            fixture_check((case / 'result.png.context.png').read_bytes().startswith(b'\x89PNG\r\n\x1a\n'))
        expected = dict(before)
        for source in (b'one/a.txt', b'two/b.txt'):
            captured = expected.pop(source)
            if kind == 'move':
                expected[b'destination/' + source.rsplit(b'/', 1)[-1]] = captured
        assert inventory(home) == expected, (name, before, inventory(home))
        if linked:
            fixture_check(other_name.read_bytes(), "==", b"second nested source")
            fixture_check(other_name.stat().st_nlink, "==", 1)
        journal = case / 'state/hics-fm/undo.jsonl'
        records = [json.loads(line) for line in journal.read_text().splitlines()] if journal.exists() else []
        groups = {}
        for record in records:
            groups.setdefault(record['op'], []).append(record)
        fixture_check(len(groups), '==', 1 if kind == 'move' else 2)
        observed = set()
        for group in groups.values():
            if kind == 'move':
                fixture_check([r['k'] for r in group], '==',
                              ['batch.begin', 'batch.plan', 'batch.plan', 'batch.ready',
                               *(['step.done'] * 4), 'op.commit'])
                fixture_check(group[0]['count'], '==', 2)
                fixture_check(group[-1]['items'], '==', 2)
                inodes = {(home / os.fsdecode(path)).as_uri(): before[path][2]
                          for path in (b'one/a.txt', b'two/b.txt')}
                for index, plan in enumerate(group[1:3]):
                    fixture_check(plan['index'], '==', index)
                    entry = plan['entry']
                    observed.add((entry['source'], entry['target']))
                    inode = inodes[entry['source']]
                    fixture_check(entry['identity']['object']['inode'], '==', inode)
                    for n, field in ((index, 'staging'), (index + 2, 'target')):
                        step = group[4 + n]
                        fixture_check(step['step'], '==', n)
                        fixture_check(step['created'], '==', entry[field])
                        fixture_check(step['observed']['inode'], '==', inode)
                continue
            fixture_check([record['k'] for record in group], '==', ['op.begin', 'step.done', 'op.commit'])
            begin, step, commit = group
            if kind == 'delete':
                fixture_check(begin['kind'], '==', 'delete_permanent')
                fixture_check(begin['observed'] and 'move_parents' not in begin)
                fixture_check(step.get('created') is None and step.get('observed') is None)
                fixture_check(commit['bytes'], '==', 0)
                fixture_check(commit['items'], '==', 1)
            observed.add((begin['source'], begin['target']))
        expected_pairs = set()
        for source in ('one/a.txt', 'two/b.txt'):
            target = home / source if kind == 'delete' else home / 'destination' / Path(source).name
            expected_pairs.add(((home / source).as_uri(), target.as_uri()))
        fixture_check(observed, '==', expected_pairs)
        result['cases'].append(dict(name=name, passed=True))
        print('PASS independent link-safe inventory/inode/journal:', name, flush=True)
    result['status'] = 'passed'
except BaseException as error:
    result['status'] = 'failed'
    result['error'] = dict(type=type(error).__name__, message=str(error))
    raise
finally:
    (output / 'result.json').write_text(json.dumps(result, indent=2) + '\n')
