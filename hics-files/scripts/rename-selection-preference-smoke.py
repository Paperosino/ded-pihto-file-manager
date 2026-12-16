#!/usr/bin/env python3
"""Real preference menu/restart and five-view F2 selection; independent raw-byte disk oracle.

Controlled Qt window input under offscreen; does not claim physical compositor or IME evidence.
Include smoke_rename_selection_preference.inc in SmokeProbe::check before generic checks.
"""
from fixture_checks import fixture_check
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tomllib
from urllib.parse import quote_from_bytes
from fixture_inventory import inventory

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('--binary', type=Path, required=True)
parser.add_argument('--output', type=Path, required=True)
parser.add_argument('--view', choices=('icons', 'list', 'columns', 'tree', 'gallery'))
parser.add_argument('--language', choices=('en', 'ru'), default='en')
parser.add_argument('--narrow', action='store_true')
parser.add_argument('--case', help='Run one named selection case (menu checks still run)')
a = parser.parse_args()

def disk_path(path):
    path = path.resolve()
    if not path.is_relative_to('/var/tmp/dpfm'):
        parser.error('binary/output/scratch must be below /var/tmp/dpfm')
    parent = path
    while not parent.exists():
        parent = parent.parent
    filesystem = subprocess.check_output(['findmnt', '-n', '-o', 'FSTYPE', '-T', str(parent)], text=True).strip()
    if not filesystem or filesystem in ('tmpfs', 'ramfs'):
        parser.error('all fixtures must be disk-backed')
    return path

output = disk_path(a.output)
binary = disk_path(a.binary).resolve(strict=True)
scratch = disk_path(Path('/var/tmp/dpfm/tmp'))
scratch.mkdir(exist_ok=True)
if output.exists():
    parser.error('output must be fresh')
output.mkdir(mode=0o700)
base = {key: value for key, value in os.environ.items() if not key.startswith('HICS_FM_')}
results = dict(status='running', appSha256=hashlib.sha256(binary.read_bytes()).hexdigest(), cases=[],
               limits=['controlled Qt offscreen input; native compositor, physical input and IME unproved'])

def fixture(case, names, enabled=True, missing=False):
    case.mkdir()
    (case/'rename-selection-fixture').write_text('owned selection fixture\n')
    home = case/'home'
    home.mkdir()
    for name, directory in names:
        path = os.fsencode(home) + b'/' + name
        if directory:
            os.mkdir(path)
        else:
            with open(path, 'wb') as stream:
                stream.write(b'unchanged raw source ' + name)
    config = case/'config/hics-fm/config.toml'
    config.parent.mkdir(parents=True)
    if not missing:
        config.write_text('# preserve selection fixture\nversion = 1\n[view]\nsingle_click_open = false\n'
                          '[interaction]\nrename_select_basename_only = ' + str(enabled).lower() +
                          ' # keep policy comment\n[future]\nuntouched = 42\n')
    runtime = case/'runtime'
    runtime.mkdir(mode=0o700)
    env = base | dict(HOME=str(home), XDG_CONFIG_HOME=str(case/'config'), XDG_RUNTIME_DIR=str(runtime),
                     XDG_DATA_HOME=str(case/'data'), XDG_STATE_HOME=str(case/'state'),
                     XDG_CACHE_HOME=str(case/'cache'), TMPDIR=str(scratch),
                     DBUS_SESSION_BUS_ADDRESS='unix:path='+str(case/'absent-bus'),
                     QT_QPA_PLATFORM='offscreen', QT_QUICK_BACKEND='software', QT_FORCE_STDERR_LOGGING='1',
                     HICS_FM_EXPECTED_ROWS=str(len(names)),
                     LANGUAGE=a.language, LANG='ru_RU.UTF-8' if a.language == 'ru' else 'en_US.UTF-8')
    env['LC_ALL'] = env['LANG']
    if a.narrow:
        env['HICS_FM_SMOKE_NARROW'] = '1'
    return home, config, env

def run(case, env, label, marker):
    frame = case/label
    environment = env | {'HICS_FM_SMOKE_OUTPUT': str(frame)}
    with (case/(label+'.log')).open('w') as log:
        completed = subprocess.run([str(binary), '--smoke-test'], env=environment, stdout=log, stderr=log, timeout=20)
    text = (case/(label+'.log')).read_text()
    assert completed.returncode == 0 and marker in text, (case, label, completed.returncode, text[-5000:])
    assert all(error not in text for error in ('hics-fm-qml:', 'ReferenceError:', 'TypeError:', 'Binding loop')), text
    fixture_check(Path(str(frame)+'.png').read_bytes().startswith(b'\x89PNG\r\n\x1a\n'))
    # An activation during setup is an error even if the final field happens to match.
    assert all(error not in text for error in ('Failed to open', 'No application is registered', 'chooser')), text
    return frame

def unchanged(case, home, before):
    fixture_check(inventory(home) == before, invariant='selection changed raw filename/inode/payload inventory')
    journal = case/'state/hics-fm/undo.jsonl'
    fixture_check(not journal.exists() or not journal.read_bytes().strip(), invariant='selection-only test wrote undo journal')

try:
    menu = output/'menu'
    home, config, env = fixture(menu, [(b'folder', True), (b'file2.txt', False), (b'file10.txt', False)])
    before = inventory(home)
    for phase, expected, label in [('write', True, 'mouse-disable'), ('read', False, 'restart-disabled'),
                                    ('keyboard', False, 'keyboard-enable'), ('read', True, 'restart-enabled')]:
        run(menu, env | dict(HICS_FM_SMOKE_RENAME_SELECTION_MENU=phase,
                            HICS_FM_RENAME_SELECTION_EXPECTED=str(int(expected))), label,
            'PASS: rename-selection-menu '+phase+' through real menu')
        document = tomllib.loads(config.read_text())
        wanted = not expected if phase in ('write', 'keyboard') else expected
        fixture_check(document['interaction']['rename_select_basename_only'], 'is', wanted)
        fixture_check(document['view']['single_click_open'] is False and document['future']['untouched'] == 42)
        fixture_check('# preserve selection fixture' in config.read_text() and '# keep policy comment' in config.read_text())
        unchanged(menu, home, before)
        results['cases'].append(dict(case=label, status='passed'))

    # Expected canonical edit text is independent of QML's extension algorithm.
    cases = [
        ('ordinary', b'Report.txt', 'Report.txt', False),
        ('mouse-rename', b'Report.txt', 'Report.txt', False),
        ('new-folder', b'Report.txt', 'Report.txt', False),
        ('dotfile', b'.bashrc', '.bashrc', False),
        ('no-extension', b'README', 'README', False),
        ('trailing-dot', b'a.', 'a.', False),
        ('archive', b'archive.tar.gz', 'archive.tar.gz', False),
        ('directory', b'directory.with.dot', 'directory.with.dot', True),
        ('raw-byte', b'raw-\xff.tar.gz', r'raw-\xFF.tar.gz', False),
        ('raw-extension', b'raw.\xff', r'raw.\xFF', False),
        ('raw-dotfile', b'.raw-\xff', r'.raw-\xFF', False),
        ('escaped-backslash', b'back\\slash.txt', r'back\\slash.txt', False),
        ('escaped-unicode', 'bidi\u202E.txt'.encode(), r'bidi\u{202E}.txt', False),
        ('escaped-controls', b'line\nname.\xff', r'line\nname.\xFF', False),
        ('utf16', '😀report.txt'.encode(), '😀report.txt', False),
        ('reload', b'Report.txt', 'Report.txt', False),
        ('continuation', b'a-first.txt', 'a-first.txt', False),
    ]
    if a.case:
        selected = [item for item in cases if item[0] == a.case]
        if not selected:
            parser.error('unknown selection case: '+a.case)
        cases = selected
    for view in (a.view,) if a.view else ('icons', 'list', 'columns', 'tree', 'gallery'):
        for enabled in (False, True):
            for scenario, raw, text, directory in cases:
                case = output/f'{view}-{int(enabled)}-{scenario}'
                names = [(raw, directory)] + ([(b'b-next.txt', False)] if scenario == 'continuation' else [])
                home, config, env = fixture(case, names, enabled)
                before = inventory(home)
                source = 'file://' + quote_from_bytes(os.fsencode(home)+b'/'+raw, safe='/')
                next_source = 'file://' + quote_from_bytes(os.fsencode(home)+b'/b-next.txt', safe='/')
                frame = run(case, env | dict(HICS_FM_SMOKE_RENAME_SELECTION='1',
                    HICS_FM_RENAME_SELECTION_VIEW=view, HICS_FM_RENAME_SELECTION_CASE=scenario,
                    HICS_FM_RENAME_SELECTION_EXPECTED=str(int(enabled)), HICS_FM_RENAME_SELECTION_TEXT=text,
                    HICS_FM_RENAME_SELECTION_SOURCE=source, HICS_FM_RENAME_SELECTION_NEXT_SOURCE=next_source),
                    'selection', 'PASS: rename-selection selection and Escape through real keys')
                evidence = json.loads(Path(str(frame)+'.json').read_text())
                if scenario == 'new-folder':
                    text = evidence[0]['text']
                    assert text, evidence
                else:
                    assert evidence[0]['text'] == text and evidence[0]['target'] == source, evidence
                utf16_length = lambda value: len(value.encode('utf-16-le'))//2
                dot = text.rfind('.')
                end = utf16_length(text[:dot]) if enabled and not directory and scenario != 'new-folder' and dot > 0 else utf16_length(text)
                assert (evidence[0]['start'], evidence[0]['end'], evidence[0]['cursor']) == (0, end, end), evidence
                if scenario in ('reload', 'continuation'):
                    assert evidence[1] == evidence[0], evidence
                if scenario == 'continuation':
                    next_end = len('b-next') if not enabled else len('b-next.txt')
                    assert evidence[2]['target'] == next_source and evidence[2]['text'] == 'b-next.txt', evidence
                    assert (evidence[2]['start'], evidence[2]['end'], evidence[2]['cursor']) == (0, next_end, next_end), evidence
                unchanged(case, home, before)
                results['cases'].append(dict(view=view, enabled=enabled, case=scenario, status='passed', evidence=evidence))
    results['status'] = 'passed'
finally:
    (output/'result.json').write_text(json.dumps(results, ensure_ascii=False, indent=2)+'\n')
print('PASS: rename selection preference real menus/restarts/all-view selection and exact unchanged byte inventory')
