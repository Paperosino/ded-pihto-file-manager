#!/usr/bin/env python3
"""Actual Ctrl1/3/5, F2/menu and wheel rename persistence in Icons/Columns/Gallery, independent disk+journal oracle.

Controlled refresh is deliberate instrumentation, not a naturally reproduced watcher race.
Filter changes, native IME and focus-loss policies remain outside this probe.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
from urllib.parse import quote_from_bytes
from fixture_inventory import inventory

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('--binary', type=Path, required=True)
parser.add_argument('--output', type=Path, required=True)
parser.add_argument('--view', choices=('icons','columns','gallery'))
parser.add_argument('--case', choices=('commit','cancel','conflict'))
parser.add_argument('--narrow', action='store_true')
parser.add_argument('--language', choices=('en', 'ru'), default='en')
parser.add_argument('--reduced', action='store_true')
parser.add_argument('--skip-gallery-focus-seam', action='store_true',
                    help='additional natural menu path; omit only deliberate Gallery focus/Right seam')
parser.add_argument('--focus-supersession', action='store_true',
                    help='cancel-only: real filter click supersedes deferred rename/menu focus')
parser.add_argument('--gallery-anchor', choices=('right-edge', 'partial-card'),
                    help='Gallery cancel/F2 short a.txt on ninth card; controlled horizontal placement')
a = parser.parse_args()
if a.gallery_anchor and (a.view != 'gallery' or a.case != 'cancel' or a.focus_supersession):
    parser.error('--gallery-anchor requires --view gallery --case cancel without --focus-supersession')
if a.focus_supersession and a.case != 'cancel':
    parser.error('--focus-supersession requires --case cancel')


def disk_path(path):
    path = path.resolve()
    if not str(path).startswith('/var/tmp/dpfm/'):
        parser.error('binary, output and scratch must be below /var/tmp/dpfm/')
    existing = path
    while not existing.exists():
        existing = existing.parent
    fs = subprocess.check_output(['findmnt', '-n', '-o', 'FSTYPE', '-T', str(existing)], text=True).strip()
    if fs in ('tmpfs', 'ramfs') or not fs:
        parser.error('disk-backed paths are required')
    return path


output = disk_path(a.output)
binary = disk_path(a.binary).resolve(strict=True)
disk_path(Path('/var/tmp/dpfm/tmp')).mkdir(exist_ok=True)
if output.exists():
    parser.error('output must be fresh')
output.mkdir(mode=0o700)
result = dict(status='running', galleryAnchor=a.gallery_anchor, focusSupersession=a.focus_supersession,
              supersessionSetup='controlled FilterBar.open; empty text; later real filter click' if a.focus_supersession else None, skipGalleryFocusSeam=a.skip_gallery_focus_seam, language=a.language, narrow=a.narrow, reduced=a.reduced, appSha256=hashlib.sha256(binary.read_bytes()).hexdigest(), cases=[],
              unproved=['filter persistence', 'focus-loss policy', 'native IME/accessibility',
                        'structured conflict error classification: journal exposes textual reason only'])
if a.skip_gallery_focus_seam:
    result['unproved'].append('Gallery controlled focus/Right guard omitted in this run')
base = {k: v for k, v in os.environ.items() if not k.startswith('HICS_FM_')}
try:
    for mode, scenario in ((mode, scenario) for mode in ((a.view,) if a.view else ('icons','columns','gallery')) for scenario in ((a.case,) if a.case else ('commit','cancel','conflict'))):
        case = output / (mode + '-' + scenario)
        home = case / 'home'
        runtime = case / 'run'
        runtime.mkdir(parents=True, mode=0o700)
        home.mkdir(parents=True)
        (case / 'rename-projections-fixture').write_text('owned persistent inline rename fixture\n')
        for index in range(320):
            (home / f'entry-{index:04d}.txt').write_bytes(f'payload {index}\n'.encode())
        # The first source is invalid UTF-8; a display-name roundtrip must not retarget it.
        source, target = b'entry-0000-\xff.txt', b'renamed.txt'
        (home / 'entry-0000.txt').rename(os.fsdecode(os.fsencode(home) + b'/' + source))
        if a.gallery_anchor:
            # Eight names sort before a.txt: the source is deliberately not first.
            for index in range(8):
                old = source if index == 0 else f'entry-{index:04d}.txt'.encode()
                os.rename(os.fsencode(home) + b'/' + old, os.fsencode(home) + f'/00-before-{index}.txt'.encode())
            source = b'a.txt'
            (home / 'entry-0008.txt').rename(home / 'a.txt')
        if scenario == 'conflict':
            (home / 'renamed.txt').write_bytes(b'occupied destination\n')
        before = inventory(home)

        def uri(relative):
            return 'file://' + quote_from_bytes(os.fsencode(home) + b'/' + relative, safe='/')

        env = base | dict(HOME=str(home), XDG_CONFIG_HOME=str(case / 'config'),
            XDG_STATE_HOME=str(case / 'state'), XDG_DATA_HOME=str(case / 'data'),
            XDG_CACHE_HOME=str(case / 'cache'), XDG_RUNTIME_DIR=str(runtime), TMPDIR='/var/tmp/dpfm/tmp',
            QT_QPA_PLATFORM='offscreen', QT_QUICK_BACKEND='software', QT_FORCE_STDERR_LOGGING='1',
            LANGUAGE=a.language, LANG=a.language + '_' + ('RU' if a.language == 'ru' else 'US') + '.UTF-8',
            DBUS_SESSION_BUS_ADDRESS='unix:path=' + str(case / 'absent-bus'),
            HICS_FM_SMOKE_RENAME_PROJECTIONS='1', HICS_FM_EXPECTED_ROWS=str(321 if scenario == 'conflict' else 320),
            HICS_FM_TEST_RENAME_PROJECTION=mode, HICS_FM_TEST_RENAME_SOURCE=uri(source),
            HICS_FM_TEST_RENAME_TARGET=uri(target),
            HICS_FM_TEST_RENAME_CASE=scenario, HICS_FM_TEST_RENAME_START='menu' if scenario == 'cancel' else 'F2',
            HICS_FM_TEST_RENAME_ROUTE='mouse' if scenario == 'commit' else 'Enter',
            HICS_FM_TEST_RENAME_TYPED='renamed.txt', HICS_FM_SMOKE_OUTPUT=str(case / 'frame'))
        env['LC_ALL'] = env['LANG']
        if a.gallery_anchor:
            env['HICS_FM_TEST_GALLERY_ANCHOR'] = a.gallery_anchor
            env['HICS_FM_TEST_RENAME_START'] = 'F2'
        if a.focus_supersession:
            env['HICS_FM_TEST_FOCUS_SUPERSESSION'] = '1'
        if a.skip_gallery_focus_seam:
            env['HICS_FM_TEST_SKIP_GALLERY_FOCUS_SEAM'] = '1'
        if a.reduced:
            env['HICS_FM_REDUCED_MOTION'] = '1'
        if a.narrow:
            env['HICS_FM_SMOKE_NARROW'] = '1'
        completed = subprocess.run([str(binary), '--smoke-test'], env=env, capture_output=True, text=True, timeout=40)
        log = completed.stdout + completed.stderr
        (case / 'app.log').write_text(log)
        assert completed.returncode == 0, (mode, completed.returncode, log[-6000:])
        assert 'PASS: persistent projection rename view=' + mode in log, log
        assert 'PASS: physical wheel hides source while same editor retains draft' in log, log
        assert 'PASS: projection rename result selection/local identity/cursor/visible delegate/focus' in log, log
        if a.gallery_anchor:
            assert 'PASS: Gallery adversarial nonfirst anchor geometry before F2 and settled draft' in log, log
            assert 'PASS: Gallery nonfirst physical return wheel restores actual source anchoring' in log, log
        if a.focus_supersession:
            assert 'PASS: newer real filter-field click supersedes deferred rename/menu focus; controlled return to rename field follows' in log, log
        if scenario == 'conflict':
            assert 'PASS: conflict editor real End/ShiftLeft/text edits draft before Escape without retry submission' in log, log
        if mode == 'gallery':
            marker = ('PASS: Gallery path omits controlled focus seam; strict draft stability remains active'
                      if a.skip_gallery_focus_seam else 'PASS: Gallery controlled focus/Right protects file state and draft;')
            assert marker in log, log
        assert not any(error in log for error in ('hics-fm-qml:', 'ReferenceError:', 'TypeError:')), log
        for suffix in (('before', 'selected', 'editor', 'hidden', 'result') + (('error',) if scenario == 'conflict' else ())):
            png = (case / ('frame.' + suffix + '.png')).read_bytes()
            assert len(png) > 8 and png.startswith(b'\x89PNG\r\n\x1a\n'), (mode, suffix)
        expected = dict(before)
        if scenario == 'commit':
            expected[target] = expected.pop(source)
        assert inventory(home) == expected, mode
        journal = case / 'state/hics-fm/undo.jsonl'
        records = [json.loads(line) for line in journal.read_text().splitlines()] if journal.exists() else []
        if scenario != 'commit':
            if scenario == 'cancel':
                assert records == [], records
            else:
                assert [record['k'] for record in records] == ['op.begin', 'op.abort'], records
                assert len({record['op'] for record in records}) == 1, records
                assert records[0]['kind'] == 'rename', records
                assert records[0]['source'] == uri(source) and records[0]['target'] == uri(target), records
                # The journal has only a human-readable reason, no structured
                # errno/error-kind field. Check Linux errno's stable numeric suffix;
                # do not depend on the translated AlreadyExists description.
                assert records[1]['reason'].endswith('(os error 17)'), records
            result['cases'].append(dict(view=mode, case=scenario, passed=True, independentNamespaceInodeBytesJournal=True))
            continue
        assert [r['k'] for r in records] == ['op.begin', 'step.done', 'op.commit'], records
        assert len({r['op'] for r in records}) == 1, records
        assert records[0]['kind'] == 'rename' and records[0]['source'] == uri(source) and records[0]['target'] == uri(target), records
        assert records[1]['created'] == uri(target), records
        result['cases'].append(dict(view=mode, passed=True, controlledReadRefresh=True,
                                    sourceOffscreen=True, case=scenario, submitRoute='mouse-confirm',
                                    independentNamespaceInodeBytesJournal=True))
        print('PASS independent persistent inline rename namespace/inode/bytes/journal:', mode, flush=True)
    result['status'] = 'passed'
except BaseException as error:
    result['status'] = 'failed'
    result['error'] = dict(type=type(error).__name__, message=str(error))
    raise
finally:
    (output / 'result.json').write_text(json.dumps(result, indent=2) + '\n')
