#!/usr/bin/env python3
"""Private-fixture Places CRUD/restart/watch oracle; controlled offscreen root input."""
from fixture_checks import fixture_check
import argparse
import hashlib
import json
import os
import re
from pathlib import Path
import subprocess
import tomllib
from urllib.parse import quote_from_bytes
from fixture_inventory import inventory

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('--binary', type=Path, required=True)
parser.add_argument('--output', type=Path, required=True)
parser.add_argument('--language', choices=('en', 'ru'), default='en')
parser.add_argument('--narrow', action='store_true')
parser.add_argument('--reduced', action='store_true')
parser.add_argument('--xdg', action='store_true', help='Live XDG directories, locale and palette replacement')
parser.add_argument('--pointer', action='store_true', help='native pointer reorder, Escape cancellation and restart')
parser.add_argument('--alternate-keys', action='store_true', help='Use Ctrl+Alt+P instead of F9')
parser.add_argument('--import-places', action='store_true', help='Import GTK/KDE, repeat, reject corrupt XBEL')
a = parser.parse_args()
if a.import_places and (a.pointer or a.xdg):
    parser.error('import requires separate fixtures')
if a.pointer and a.xdg:
    parser.error('pointer and XDG fixtures are separate')


def disk(path):
    path = path.resolve()
    if not path.is_relative_to('/var/tmp/dpfm'):
        parser.error('binary and fixtures must be below /var/tmp/dpfm')
    parent = path
    while not parent.exists():
        parent = parent.parent
    fs = subprocess.check_output(['findmnt', '-n', '-o', 'FSTYPE', '-T', str(parent)], text=True).strip()
    if not fs or fs in ('tmpfs', 'ramfs'):
        parser.error('disk-backed fixtures required')
    return path


binary = disk(a.binary).resolve(strict=True)
output = disk(a.output)
if output.exists():
    parser.error('output must be fresh')
output.mkdir(mode=0o700)
home = output / 'home'
home.mkdir()
(home / 'Documents').mkdir()
(home / 'untouched.txt').write_bytes(b'unchanged fixture payload\n')
if a.pointer:
    (home / 'Pointer A').mkdir()
    (home / 'Pointer B').mkdir()
    os.symlink('untouched.txt', home / 'untouched-link')
    os.symlink('missing-target', home / 'untouched-dangling')
    raw = os.fsencode(home) + b'/raw-\xff'
    with open(raw, 'wb') as file:
        file.write(b'raw filename payload\n')



before_inventory = inventory(home)
config = output / 'config'
store = config / 'hics-fm'
store.mkdir(parents=True)
if a.xdg:
    (output / "state/hics").mkdir(parents=True)
    header = (Path(__file__).resolve().parents[1] / "crates/hics-fm-qt/cpp/palette_roles.h").read_text()
    roles = re.findall(r'\{"(\w+)", "#([a-fA-F0-9]{6})"', header)
    fixture_check(len(roles), '==', 74)
    # Slight, distinct perturbations keep the theme readable and expose swapped aliases.
    colours = {key: f"{(int(value,16) & 0xf8f8f8) | (idx >> 6) << 16 | ((idx >> 3) & 7) << 8 | (idx & 7):06x}"
               for idx, (key, value) in enumerate(roles)}
    # Alias equality needs an already readable palette. A dim outlineVariant
    # would intentionally replace both outline roles with onSurface.
    colours["outlineVariant"] = "ae99a2"
    fixture_check(len(set(colours.values())), '==', 74)
    colours["futureRole"] = "not a known role"
    expected = json.dumps(dict(paletteVersion=999, colours=colours, extra={"keep": [1,2,3]})).encode()
    (output / "expected.json").write_bytes(expected)
else:
    (config / 'user-dirs.dirs').write_text('XDG_DOCUMENTS_DIR="$HOME/Documents"\n')
    (config / 'user-dirs.locale').write_text('en_US\n')
(output / 'places-fixture').write_text('owned Places fixture\n')
runtime = output / 'run'
runtime.mkdir(mode=0o700)
disk(Path('/var/tmp/dpfm/tmp')).mkdir(exist_ok=True)
uri = lambda path: 'file://' + quote_from_bytes(os.fsencode(path), safe='/')
bookmark_path = store / 'bookmarks.toml'
bookmark_path.write_text('version = 1\nfuture = "preserved"\n\n'
    '[[bookmark]]\nid = "fixture-missing"\nuri = ' + json.dumps('file://' + quote_from_bytes(os.fsencode(home) + b'/missing-\xff', safe='/')) + '\n'
    'label = "Missing fixture"\nicon = "folder"\norder = 10\nunknown = 42\n\n'
    '[[bookmark]]\nid = "fixture-docs"\nuri = ' + json.dumps(uri(home / 'Documents')) + '\n'
    'label = "Documents fixture"\nicon = "folder"\norder = 20\n')
if a.pointer:
    original = bookmark_path.read_text()
    custom = ""
    for key, order in (('a', -20), ('b', -10)):
        label = 'Pointer ' + key.upper()
        custom += (f'[[bookmark]]\nid = "fixture-{key}"\n'
                   f'uri = {json.dumps(uri(home / label))}\n'
                   f'label = "{label}"\nicon = "folder"\norder = {order}\n\n')
    bookmark_path.write_text(original.replace('[[bookmark]]', custom + '[[bookmark]]', 1))
base = {key: value for key, value in os.environ.items() if not key.startswith('HICS_FM_')}
env = base | dict(HOME=str(home), CUDA_CACHE_PATH=str(output / "cuda-cache"), XDG_RUNTIME_DIR=str(runtime), XDG_CONFIG_HOME=str(config),
    XDG_DATA_HOME=str(output / 'data'), XDG_STATE_HOME=str(output / 'state'), XDG_CACHE_HOME=str(output / 'cache'),
    TMPDIR='/var/tmp/dpfm/tmp', DBUS_SESSION_BUS_ADDRESS='unix:path=' + str(output / 'absent-bus'),
    QT_QPA_PLATFORM='offscreen', QT_QUICK_BACKEND='software', QT_FORCE_STDERR_LOGGING='1',
    LANGUAGE=a.language, LANG='ru_RU.UTF-8' if a.language == 'ru' else 'en_US.UTF-8',
    HICS_FM_EXPECTED_ROWS=str(len(os.listdir(home))))
env['LC_ALL'] = env['LANG']
if a.alternate_keys:
    env['HICS_FM_TEST_ALT_KEYS'] = '1'
if a.narrow:
    env['HICS_FM_SMOKE_NARROW'] = '1'
if a.reduced:
    env['HICS_FM_REDUCED_MOTION'] = '1'
result = dict(status='running', phases=[], appSha256=hashlib.sha256(binary.read_bytes()).hexdigest(),
    language=a.language, narrow=a.narrow, reduced=a.reduced, pointer=a.pointer,
    unproved=['physical compositor input', 'multiple windows', 'sidebar config persistence', 'VFS symlink canonicalization'])
try:
    initial_bookmarks = bookmark_path.read_bytes()
    if a.xdg:
        # A controlled rejection proves that the binary contains the native
        # diagnostic, even if a stale build otherwise passes the positive run.
        phase = "missing-marker"
        marker = output / "places-fixture"
        marker.rename(output / "marker-disabled")
        try:
            rejected = subprocess.run([str(binary), '--smoke-test'],
                env=env | dict(HICS_FM_SMOKE_PLACES='xdg', HICS_FM_SMOKE_OUTPUT=str(output / phase)),
                capture_output=True, text=True, timeout=25)
        finally:
            (output / "marker-disabled").rename(marker)
        (output / (phase + '.log')).write_text(rejected.stderr)
        assert rejected.returncode != 0, (phase, rejected.returncode, rejected.stderr)
        fixture_check("not a private XDG fixture", "in", rejected.stderr)
        diagnostic = next((line for line in rejected.stderr.splitlines() if line.startswith("FAIL gui ")), "")
        fixture_check("input=PLACES", "in", diagnostic)
        fixture_check("fixtureRows=" + env["HICS_FM_EXPECTED_ROWS"] + " ", "in", diagnostic)
        fixture_check("expected=0 actual=892 at=smoke_places.inc:", "in", diagnostic)
        assert str(output) not in diagnostic and "xdg" not in diagnostic, diagnostic
        fixture_check(inventory(home), "==", before_inventory)
        fixture_check(bookmark_path.read_bytes(), "==", initial_bookmarks)
    saved_id = None
    phases = ('xdg',) if a.xdg else ('pointer-write', 'pointer-read') if a.pointer else ('write', 'read')
    if a.import_places:
        phases = ('import', 'import-again', 'import-bad')
        gtk = config / 'gtk-3.0/bookmarks'
        kde = output / 'data/user-places.xbel'
        gtk.parent.mkdir()
        kde.parent.mkdir(exist_ok=True)
        gtk.write_text('file:///raw-%FF Метка GTK\n' + uri(home / 'Documents') + '/ Duplicate\n')
        kde.write_text('<!DOCTYPE xbel><xbel version="1.0"><bookmark href="file:///raw-%FF"><title>Duplicate</title></bookmark>'
                       '<bookmark href="file:///New%20Folder"><title>Music &amp; Video</title></bookmark>'
                       '<bookmark href="sftp://user:secret@example.invalid"><title>Secret</title></bookmark></xbel>')
        original_gtk = gtk.read_bytes()
        original_kde = kde.read_bytes()
    if not (a.xdg or a.pointer or a.import_places):
        phases += ('sections-write', 'sections-read', 'sections-tags', 'sections-tag-read', 'sections-invalid')
    for phase in phases:
        section_path = store / 'places-sections'
        if phase == 'sections-tags':
            os.setxattr(home / "Documents", "user.xdg.tags", b"Project")
            os.setxattr(home / "untouched.txt", "user.xdg.tags", b"Project,Work,work")
            (store / 'tags.toml').write_text('[tags.Work]\ncolor = "blue"\n')
        if phase == 'sections-invalid':
            section_path.write_bytes(b'future')
        if phase.startswith('sections-'):
            saved_bookmarks = bookmark_path.read_bytes()
        if phase == 'import-bad':
            # A new valid GTK entry must not leak through a failed KDE parse.
            original_gtk += b'file:///must-not-appear New\n'
            gtk.write_bytes(original_gtk)
            original_kde = b'<xbel><bookmark href="file:///truncated">'
            kde.write_bytes(original_kde)
        # Native long-flow watchdog is 45 s. Allow it to emit diagnostics before the outer deadline.
        completed = subprocess.run([str(binary), '--smoke-test'], env=env | dict(HICS_FM_SMOKE_PLACES=phase,
            HICS_FM_SMOKE_OUTPUT=str(output / phase)), capture_output=True, text=True, timeout=55)
        log = completed.stdout + completed.stderr
        (output / (phase + '.log')).write_text(log)
        assert completed.returncode == 0, (phase, completed.returncode, log[-8000:])
        assert f'PASS: places {phase} real-root input and committed state' in log, log
        assert not any(error in log for error in ('hics-fm-qml:', 'ReferenceError:', 'TypeError:')), log
        fixture_check((output / (phase + '.png')).read_bytes().startswith(b'\x89PNG\r\n\x1a\n'))
        result["phases"].append(phase)
        if phase.startswith('sections-'):
            fixture_check(section_path.read_bytes(), '==', b'future' if phase == 'sections-invalid' else bytes([1, 15 if phase.startswith("sections-tag") else 7]))
            fixture_check(bookmark_path.read_bytes(), '==', saved_bookmarks)
            if phase == 'sections-read':
                result['unproved'].remove('sidebar config persistence')
            continue
        if a.xdg:
            fixture_check('PASS XDG defaults', 'in', log)
            fixture_check(inventory(home) == before_inventory, invariant='XDG settings created or changed a directory')
            fixture_check((output / "state/hics/scheme.json").read_bytes(), '==', expected)
            fixture_check(bookmark_path.read_bytes(), '==', initial_bookmarks)
            snapshot = json.loads((output / (phase + '.json')).read_text())
            headless = env | dict(QT_QPA_PLATFORM='nonexistent', DISPLAY='', WAYLAND_DISPLAY='')
            cli = subprocess.run([str(binary), '--places', '--json'], env=headless,
                                 capture_output=True, timeout=5)
            fixture_check(cli.returncode, '==', 0, invariant='headless places exit')
            fixture_check(json.loads(cli.stdout), '==', snapshot)
            roles = {'uri', 'label', 'icon', 'group', 'kind', 'badge', 'available'}
            for place in snapshot:
                assert roles <= place.keys(), (place, roles - place.keys())
            invalid = subprocess.run([str(binary), '--places'], env=headless,
                                     capture_output=True, timeout=5)
            fixture_check(invalid.returncode != 0 and not invalid.stdout, invariant="missing --json rejected")
            result["headless"] = "matched"
            fixture_check(inventory(home), "==", before_inventory)
            fixture_check(bookmark_path.read_bytes(), "==", initial_bookmarks)
            downloads = next(row for row in snapshot if row['id'] == 'XDG_DOWNLOAD_DIR')
            fixture_check(downloads['label'] == 'Мои загрузки' and not downloads['available'])
            fixture_check(downloads['uri'], '==', uri(home / 'Мои загрузки'))
            continue
        doc = tomllib.loads(bookmark_path.read_text())
        fixture_check(doc['version'] == 1 and doc['future'] == 'preserved')
        rows = sorted(doc['bookmark'], key=lambda row: (row['order'], row['id']))
        if a.import_places:
            assert gtk.read_bytes() == original_gtk and kde.read_bytes() == original_kde, phase
            assert rows[0]['unknown'] == 42 and rows[1]['label'] == 'Documents fixture', phase
            assert [(r['uri'], r['label']) for r in rows[2:]] == [
                ('file:///raw-%FF', 'Метка GTK'), ('file:///New%20Folder', 'Music & Video')
            ], (phase, rows)
            if phase == 'import':
                imported = bookmark_path.read_bytes()
            else:
                assert bookmark_path.read_bytes() == imported, phase
            assert inventory(home) == before_inventory, phase
            continue
        if a.pointer:
            assert [row['id'] for row in rows] == ['fixture-b', 'fixture-a', 'fixture-missing', 'fixture-docs'], rows
            fixture_check(rows[0]['order'], '<', rows[1]['order'])
            fixture_check(all(row['icon'] == 'folder' for row in rows))
            fixture_check(rows[0]['uri'] == uri(home / 'Pointer B') and rows[1]['uri'] == uri(home / 'Pointer A'))
            fixture_check(rows[2]['unknown'] == 42 and rows[2]['label'] == 'Missing fixture')
            fixture_check(inventory(home) == before_inventory, invariant='pointer reorder mutated filesystem leaves')
            journal = output / 'state/hics-fm/undo.jsonl'
            fixture_check(not journal.exists() or not journal.read_bytes().strip(), invariant='bookmark reorder created a filesystem undo transaction')
            snapshot = json.loads((output / (phase + '.json')).read_text())
            for key, index in (('fixture-b', 0), ('fixture-a', 1)):
                row = next(row for row in snapshot if row['id'] == key)
                assert row['bookmarkId'] == key and row['bookmarkIndex'] == index and row['kind'] == 'bookmark', row
            missing = next(row for row in snapshot if row['id'] == 'fixture-missing')
            fixture_check(not missing['available'] and missing['badge'] == 'unavailable')
            (output / (phase + '.toml')).write_text(bookmark_path.read_text())
            continue
        assert len(rows) == 2 and rows[0]['id'] == 'fixture-missing', rows
        fixture_check(rows[0]['unknown'], '==', 42)
        fixture_check(rows[0]['label'], '==', 'Missing fixture' if phase == 'write' else 'Externally changed')
        assert rows[1]['uri'] == uri(home) and rows[1]['label'] == 'Renamed home', rows
        fixture_check(len(rows[1]['id']), '==', 26)
        if saved_id is not None:
            fixture_check(rows[1]['id'], '==', saved_id)
        saved_id = rows[1]['id']
        fixture_check((home / 'Documents').is_dir() and (home / 'untouched.txt').read_bytes() == b'unchanged fixture payload\n')
        snapshot = json.loads((output / (phase + '.json')).read_text())
        missing = next(row for row in snapshot if row['id'] == 'fixture-missing')
        fixture_check(not missing['available'] and missing['badge'] == 'unavailable')
    if not a.pointer:
        result['unproved'].append('DnD pointer gesture')
    result['status'] = 'pass'
except Exception as error:
    result['status'] = 'fail'
    result['error'] = str(error)
    result['failureScreenshots'] = [str(path) for path in sorted(output.glob('*.failure.png'))]
    if isinstance(error, subprocess.TimeoutExpired):
        def as_text(value):
            return value.decode(errors='replace') if isinstance(value, bytes) else value or ''
        (output / (phase + '.log')).write_text(as_text(error.stdout) + as_text(error.stderr))
    raise
finally:
    (output / 'result.json').write_text(json.dumps(result, indent=2) + '\n')
print(json.dumps(result, indent=2))
