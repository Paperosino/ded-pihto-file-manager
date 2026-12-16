"""Five-view rename workflow: real keys/pointer plus independent no-follow disk/journal oracle.

The same driver must run against the baseline for RED evidence before the fix.
Qt offscreen event injection is controlled input, not physical compositor input.
"""
from fixture_checks import fixture_check
import argparse
import hashlib
import json
import os
import subprocess
from pathlib import Path
from urllib.parse import quote_from_bytes

from fixture_inventory import inventory

VIEWS = ('icons', 'details', 'columns', 'tree', 'gallery')
CASES = ('next', 'next-chain', 'repeat-submit', 'repeat-submit-late', 'cancel-after-worker', 'rapid-input', 'previous', 'same-name', 'last-boundary', 'first-boundary',
         'focus-valid', 'focus-conflict', 'focus-conflict-late-type', 'focus-conflict-late-retain', 'focus-conflict-late-retain-clear', 'focus-invalid', 'focus-invalid-repeat', 'tab-invalid-repeat', 'focus-own-cancel', 'focus-inside', 'focus-context-menu', 'focus-menu-actions', 'focus-keyboard-select-all-after-undo', 'focus-drag', 'focus-support', 'cancel',
         'tab-conflict', 'tab-invalid', 'latest-pointer', 'enter-latest-pointer', 'enter-latest-menu', 'programmatic-focus', 'tree-parent-next', 'gallery-scroll')
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('--binary', type=Path, required=True)
parser.add_argument('--output', type=Path, required=True)
parser.add_argument('--view', choices=VIEWS)
parser.add_argument('--case', choices=CASES)
parser.add_argument('--language', choices=('en', 'ru'), default='en')
parser.add_argument('--narrow', action='store_true')
parser.add_argument('--reduced', action='store_true')
parser.add_argument('--disable-rename-observer', action='store_true',
                    help='diagnostic only: disable outside observer before focus-context-menu right click; never acceptance evidence')
a = parser.parse_args()
if a.disable_rename_observer and a.case != 'focus-context-menu':
    parser.error('--disable-rename-observer requires --case focus-context-menu')
if a.case == 'gallery-scroll' and (a.view != 'gallery' or not a.narrow):
    parser.error('gallery-scroll requires --view gallery --narrow')
if a.case == 'tree-parent-next' and a.view and a.view != 'tree':
    parser.error('tree-parent-next requires --view tree')
if a.case == 'focus-conflict-late-retain-clear' and a.view and a.view not in ('icons', 'details'):
    parser.error('focus-conflict-late-retain-clear requires --view icons or details')


def disk_path(path):
    path = path.resolve()
    if not path.is_relative_to('/var/tmp/dpfm'):
        parser.error('all binary/output/scratch paths must be below /var/tmp/dpfm')
    parent = path
    while not parent.exists():
        parent = parent.parent
    fs = subprocess.check_output(['findmnt', '-n', '-o', 'FSTYPE', '-T', str(parent)], text=True).strip()
    if not fs or fs in ('tmpfs', 'ramfs'):
        parser.error('all fixture paths must be disk-backed')
    return path


output = disk_path(a.output)
binary = disk_path(a.binary).resolve(strict=True)
disk_path(Path('/var/tmp/dpfm/tmp')).mkdir(exist_ok=True)
if output.exists():
    parser.error('output must be fresh')
output.mkdir(mode=0o700)
result = {'status': 'running', 'appSha256': hashlib.sha256(binary.read_bytes()).hexdigest(),
              'language': a.language, 'narrow': a.narrow, 'reduced': a.reduced, 'diagnosticOnly': a.disable_rename_observer, 'cases': [],
              'unproved': ['native Wayland/IME/AT', 'window deactivate',
                        'split-pane supersession', 'physical compositor input']}
base = {k: v for k, v in os.environ.items() if not k.startswith('HICS_FM_')}
try:
    for view in (a.view,) if a.view else VIEWS:
        for scenario in (a.case,) if a.case else CASES:
            if scenario == 'gallery-scroll' and (view != 'gallery' or not a.narrow):
                continue
            if scenario == 'focus-conflict-late-retain-clear' and view not in ('icons', 'details'):
                continue
            if scenario == 'tree-parent-next' and view != 'tree':
                continue
            case = output / (view + '-' + scenario)
            home, runtime = case / 'home', case / 'run'
            runtime.mkdir(parents=True, mode=0o700)
            home.mkdir()
            fixture_check(runtime.stat().st_mode & 0o777, '==', 0o700)
            (case / 'rename-workflow-fixture').write_text('owned workflow fixture\n')
            names = (b'a.txt', b'b-\xff.txt', b'c.txt', b'd.txt')
            if scenario == 'tree-parent-next':
                (home / 'b-parent').mkdir()
                (home / 'c-sibling').mkdir()
                names = (b'b-parent/a-child.txt', b'b-parent/z-child.txt', b'd-root.txt')
            for index, name in enumerate(names):
                with open(os.fsencode(home) + b'/' + name, 'wb') as stream:
                    stream.write(f'unique payload {index}\n'.encode())
            # Entries outside the edited sequence prove a full no-follow namespace oracle.
            if scenario != 'tree-parent-next':
                os.symlink(b'missing-target', os.fsencode(home) + b'/y-symlink')
                os.link(os.fsencode(home) + b'/a.txt', os.fsencode(home) + b'/x-hardlink')
            source = names[1]
            target = b'z-renamed.txt'
            neighbor = names[2]
            chain_target = b'aa-neighbor.txt'
            if scenario in ('previous', 'first-boundary'):
                target, neighbor = b'00-renamed.txt', names[0]
            if scenario == 'first-boundary':
                source, neighbor = names[0], None
            if scenario == 'last-boundary':
                source, neighbor = b'y-symlink', None
            if scenario == 'same-name':
                # Valid UTF-8 is needed to type exactly the original bytes.
                source, target, neighbor = names[2], names[2], names[3]
            if scenario in ('focus-conflict', 'focus-conflict-late-type', 'focus-conflict-late-retain', 'focus-conflict-late-retain-clear', 'tab-conflict'):
                target = names[2]
            if scenario == 'tree-parent-next':
                source, target, neighbor = b'b-parent', b'z-parent', b'b-parent/a-child.txt'
            typed = 'bad/name' if scenario in ('focus-invalid', 'tab-invalid', 'focus-invalid-repeat', 'tab-invalid-repeat') else os.fsdecode(target)
            before = inventory(home)

            def save_inventory(name, entries, case=case):
                (case / name).write_text(json.dumps({key.hex(): [*value[:3],
                    value[3].hex() if isinstance(value[3], bytes) else value[3]]
                    for key, value in entries.items()}, indent=2) + '\n')

            save_inventory('inventory-before.json', before)

            def uri(name, home=home):
                return 'file://' + quote_from_bytes(os.fsencode(home) + b'/' + name, safe='/')

            env = base | {'HOME': str(home), 'XDG_RUNTIME_DIR': str(runtime),
                'XDG_CONFIG_HOME': str(case / 'config'), 'XDG_DATA_HOME': str(case / 'data'),
                'XDG_STATE_HOME': str(case / 'state'), 'XDG_CACHE_HOME': str(case / 'cache'),
                'TMPDIR': '/var/tmp/dpfm/tmp', 'DBUS_SESSION_BUS_ADDRESS': 'unix:path=' + str(case / 'absent-bus'),
                'QT_QPA_PLATFORM': 'offscreen', 'QT_QUICK_BACKEND': 'software', 'QT_FORCE_STDERR_LOGGING': '1',
                'LANGUAGE': a.language, 'LANG': a.language + ('_RU.UTF-8' if a.language == 'ru' else '_US.UTF-8'),
                'HICS_FM_SMOKE_RENAME_WORKFLOW': '1', 'HICS_FM_TEST_RENAME_VIEW': view,
                'HICS_FM_TEST_RENAME_WORKFLOW_CASE': scenario, 'HICS_FM_TEST_RENAME_SOURCE': uri(source),
                'HICS_FM_TEST_RENAME_TARGET': uri(target), 'HICS_FM_TEST_RENAME_TYPED': typed,
                'HICS_FM_TEST_RENAME_CHAIN_TARGET': uri(chain_target), 'HICS_FM_TEST_RENAME_CHAIN_TYPED': os.fsdecode(chain_target),
                'HICS_FM_EXPECTED_ROWS': str(3 if scenario == 'tree-parent-next' else len(before)), 'HICS_FM_SMOKE_OUTPUT': str(case / 'frame')}
            env['LC_ALL'] = env['LANG']
            if a.disable_rename_observer:
                env['HICS_FM_TEST_DISABLE_RENAME_OBSERVER'] = '1'
            if a.narrow:
                env['HICS_FM_SMOKE_NARROW'] = '1'
            if a.reduced:
                env['HICS_FM_REDUCED_MOTION'] = '1'
            completed = subprocess.run([str(binary), '--smoke-test'], env=env,
                                       capture_output=True, text=True, timeout=36, check=False)
            log = completed.stdout + completed.stderr
            (case / 'app.log').write_text(log)
            if a.disable_rename_observer:
                assert 'CONTROLLED DIAGNOSTIC ONLY: rename observer layer disabled before actual right click; not acceptance evidence' in log, log
            assert completed.returncode == 0, (view, scenario, completed.returncode, log[-6000:])
            assert f'PASS: rename workflow view={view} case={scenario} ' in log, log
            assert not any(error in log for error in ('hics-fm-qml:', 'ReferenceError:', 'TypeError:')), log
            evidence = json.loads((case / 'frame.json').read_text())
            for suffix in ('editor', 'result') + (('chain-editor', 'chain-result') if scenario == 'next-chain' else ()) + (('repeat-first-error',) if scenario in ('focus-invalid-repeat', 'tab-invalid-repeat') else ()) + (('text-menu',) if scenario == 'focus-menu-actions' else ()):
                png = (case / f'frame.{suffix}.png').read_bytes()
                fixture_check(png.startswith(b'\x89PNG\r\n\x1a\n') and len(png) > 8)
            assert evidence['fieldWidth'] > 0 and evidence['fieldHeight'] > 0, evidence
            if view == 'gallery' and scenario in ('focus-inside', 'focus-own-cancel', 'gallery-scroll'):
                geometry = evidence['galleryRenameGeometry']
                (case / 'gallery-rename-geometry.json').write_text(json.dumps(geometry, indent=2) + '\n')
                fx, fy, fw, fh = geometry['field']
                ax, ay, aw, ah = geometry['actions']
                gx, gy, gw, gh = geometry['effective'] if geometry['slotPresent'] else geometry['gallery']
                assert geometry['actionsVisible'] and aw > 0 and ah > 0, geometry
                # Actions belong to the edited name, not the center of a shared
                # toolbar. Clamp only when its available bounds require it.
                expected_center = max(gx + aw / 2, min(fx + fw / 2, gx + gw - aw / 2))
                assert abs(ax + aw / 2 - expected_center) <= 1, geometry
                assert geometry['slotPresent'], geometry
                sx, sy, sw, sh = geometry['effective']
                expected_center = max(sx + aw / 2, min(fx + fw / 2, sx + sw - aw / 2))
                assert abs(ax + aw / 2 - expected_center) <= 1, geometry
                assert sw >= aw and sh >= ah and sx - 1 <= ax and sy - 1 <= ay, geometry
                assert ax + aw <= sx + sw + 1 and ay + ah <= sy + sh + 1, geometry
                gx, gy, gw, gh = geometry['gallery']
                assert gx - 1 <= ax and gy - 1 <= ay and ax + aw <= gx + gw + 1 and ay + ah <= gy + gh + 1, geometry
                nx, ny, nw, nh = geometry['originalName']
                cx, cy, cw, ch = geometry['scrollClip']
                card_x, card_y, card_w, card_h = geometry['sourceCard']
                # Theme.small is the existing 8px clearance. A source-card fit
                # must retain the pre-F2 name position rather than use fallback.
                fits_above = (card_w >= aw and ny + nh / 2 - fh / 2 - 8 - ah >= cy
                              and ny + nh / 2 + fh / 2 <= cy + ch)
                if fits_above:
                    assert geometry['anchored'], geometry
                if geometry['anchored']:
                    assert nw > 0 and nh > 0 and abs(fy + fh / 2 - ny - nh / 2) <= 1, geometry
                assert geometry['obstacles'], geometry
                for obstacle in geometry['obstacles']:
                    ox, oy, ow, oh = obstacle['rect']
                    overlaps = min(ax + aw, ox + ow) - max(ax, ox) > 0.5 and min(ay + ah, oy + oh) - max(ay, oy) > 0.5
                    if overlaps:
                        assert obstacle['kind'] == 'card' and obstacle['sourceCard'] and geometry['anchored'] and geometry['ownVisualsHidden'], (geometry, obstacle)
            if scenario == 'gallery-scroll':
                png = (case / 'frame.scrolled.png').read_bytes()
                fixture_check(png.startswith(b'\x89PNG\r\n\x1a\n') and len(png) > 8)
                states = evidence['galleryScrollStates']
                assert len(states) == 2 and not states[0]['anchored'] and states[1]['anchored'], evidence
                assert states[0]['contentY'] != states[1]['contentY'] and states[0]['frame'] < states[1]['frame'], evidence
                for state in states:
                    assert state['text'] == typed and state['uri'] == uri(source) and state['receipt'] == evidence['sourceReceipt'], state
                    gx, gy, gw, gh = state['gallery']
                    for rect in (state['field'], state['actions']):
                        x, y, w, h = rect
                        assert w > 0 and h > 0 and gx - 1 <= x and gy - 1 <= y and x + w <= gx + gw + 1 and y + h <= gy + gh + 1, state
                    ax, ay, aw, ah = state['actions']
                    tx, ty, tw, th = state['filter']
                    assert ay >= ty + th, state
                nx, ny, nw, nh = evidence['galleryRenameGeometry']['originalName']
                fx, fy, fw, fh = states[1]['field']
                assert abs(fy + fh / 2 - ny - nh / 2) <= 1, evidence
                assert evidence['editorOpen'] and evidence['fieldFocus'] and evidence['error'] == '' and evidence['fieldText'] == typed, evidence
            original_uris = [uri(name) for name in sorted(before)]
            assert [row['uri'] for row in evidence['rowsBefore']] == original_uris, evidence
            assert evidence['sourceReceipt'][0]['uri'] == uri(source), evidence
            assert 'identity' in evidence['sourceReceipt'][0], evidence
            assert evidence['preArmSnapshot']['text'] == typed and evidence['preArmSnapshot']['uri'] == uri(source), evidence
            assert evidence['preArmSnapshot']['receipt'] == evidence['sourceReceipt'], evidence
            assert evidence['pointerEvents'], evidence
            assert evidence['finalFocus']['field'] == evidence['fieldFocus'], evidence
            assert evidence['finalFocus']['filter'] == evidence['filterFocus'], evidence
            for pointer in evidence['pointerEvents']:
                x, y = pointer['point']
                left, top, width, height = pointer['visibleFrame']
                assert width > 0 and height > 0 and left <= x <= left + width and top <= y <= top + height, pointer
            if scenario.startswith('focus-') and scenario != 'focus-keyboard-select-all-after-undo':
                pointer = evidence['pointerEvents'][-1]
                expected_target = ('createFolderCancel' if scenario == 'focus-own-cancel'
                                   else 'newFolderName' if scenario in ('focus-inside', 'focus-context-menu')
                                   else 'renameTextCopyAction' if scenario == 'focus-menu-actions'
                                   else 'renameSupportScroll' if scenario == 'focus-support' else 'filterNeedle')
                assert pointer['target'] == expected_target and pointer['sourceReceipt'] == evidence['sourceReceipt'], evidence
                if scenario != 'focus-menu-actions':
                    assert pointer['focusBefore']['field'], evidence
                if scenario == 'focus-menu-actions':
                    actions = ['SelectAll', 'Copy', 'Cut', 'Paste', 'Undo', 'Redo', 'SelectAll', 'Delete', 'Undo', 'SelectAll', 'Copy']
                    assert evidence['contextMenuObserved'] and len(evidence['menuActions']) == len(actions), evidence
                    assert evidence['emptyRangeDisabledSeen'] and evidence['nonEmptyRangeEnabledSeen'], evidence
                    assert evidence['clipboardText'] == typed and evidence['fieldText'] == typed, evidence
                    assert evidence['fieldSelectionStart'] == 0 and evidence['fieldSelectionEnd'] == len(typed), evidence
                    assert evidence['editorOpen'] and evidence['fieldFocus'] and evidence['error'] == '', evidence
                    assert evidence['selected'] == evidence['sourceReceipt'] and evidence['editorSourceReceipt'] == evidence['sourceReceipt'], evidence
                    for index, receipt in enumerate(evidence['menuActions']):
                        assert receipt['step'] == index and receipt['action'] == actions[index], evidence
                        assert receipt['enabled'][actions[index]] and receipt['focusAfter']['field'], receipt
                        before_field = receipt['fieldBefore']
                        has_range = before_field['selectionStart'] < before_field['selectionEnd']
                        writable = not before_field['readOnly']
                        assert receipt['selectionRangeNonEmpty'] == has_range, receipt
                        assert receipt['enabled'] == {'Undo': writable and before_field['canUndo'],
                            'Redo': writable and before_field['canRedo'], 'Cut': writable and has_range,
                            'Copy': has_range, 'Paste': writable and before_field['canPaste'],
                            'Delete': writable and has_range, 'SelectAll': bool(before_field['text'])}, receipt
                        if index == 10:
                            assert has_range and receipt['enabled']['Copy'], receipt
                        assert receipt['sourceReceipt'] == evidence['sourceReceipt'], receipt
                        assert receipt['textAfter'] == ('' if index in (2, 4, 7) else typed), receipt
                        assert receipt['clipboardAfter'] == ('rename-menu-seed' if index == 0 else typed), receipt
                    assert 'CONTROLLED MENU: real SelectAll Copy Cut Paste Undo Redo SelectAll Delete Undo SelectAll Copy preserved frozen rename source' in log, log
                if scenario == 'focus-drag':
                    assert pointer['drag'], evidence
                if scenario in ('focus-drag', 'focus-support'):
                    assert evidence['editorOpen'] and evidence['fieldText'] == typed and evidence['error'] == '', evidence
                    assert evidence['selected'] == evidence['sourceReceipt'] and evidence['editorTarget'] == uri(source), evidence
                if scenario == 'focus-context-menu':
                    assert pointer['button'] == 2 and evidence['contextMenuObserved'], evidence
                    closing = evidence['contextMenuClosing']
                    assert not closing['opened'] and closing['fieldFocus'] and closing['editorOpen'], evidence
                    assert closing['fieldText'] == typed and closing['editorTarget'] == uri(source), evidence
                    assert closing['sourceReceipt'] == evidence['sourceReceipt'], evidence
                if scenario in ('focus-inside', 'focus-context-menu'):
                    assert evidence['editorOpen'] and evidence['fieldFocus'] and evidence['error'] == '', evidence
                    assert evidence['editorTarget'] == uri(source) and evidence['currentUri'] == uri(source), evidence
                    assert evidence['selected'] == evidence['sourceReceipt'], evidence
                if scenario in ('focus-conflict', 'focus-invalid', 'focus-invalid-repeat'):
                    assert evidence['fieldText'] == typed and evidence['editorOpen'] and evidence['fieldFocus'] and evidence['error'], evidence
                    assert evidence['editorTarget'] == uri(source) and evidence['currentUri'] == uri(source), evidence
                    assert evidence['selected'] == evidence['sourceReceipt'], evidence
                    assert evidence['fieldCursor'] == evidence['preArmSnapshot']['cursor'], evidence
                    assert evidence['fieldSelectionStart'] == evidence['preArmSnapshot']['selectionStart'], evidence
                    assert evidence['fieldSelectionEnd'] == evidence['preArmSnapshot']['selectionEnd'], evidence
                elif scenario == 'focus-own-cancel':
                    assert not evidence['editorOpen'] and evidence['error'] == '' and evidence['currentUri'] == uri(source), evidence
                    assert evidence['selected'] == evidence['sourceReceipt'], evidence
            if scenario == 'focus-keyboard-select-all-after-undo':
                assert evidence['keyboardSelectionSameDispatch'], evidence
                after_undo = evidence['keyboardAfterUndo']
                assert after_undo['textAfterDelete'] == '' and after_undo['text'] == typed and after_undo['sourceReceipt'] == evidence['sourceReceipt'], evidence
                assert evidence['fieldText'] == typed and evidence['clipboardText'] == typed, evidence
                assert evidence['fieldSelectionStart'] == 0 and evidence['fieldSelectionEnd'] == len(typed), evidence
                assert evidence['editorOpen'] and evidence['fieldFocus'] and evidence['error'] == '', evidence
                assert evidence['editorTarget'] == evidence['currentUri'] == uri(source), evidence
                assert evidence['selected'] == evidence['editorSourceReceipt'] == evidence['sourceReceipt'], evidence
                assert 'CONTROLLED KEYS: real CtrlA Delete CtrlZ CtrlA CtrlC in same dispatch after rename input; no selection method invokes' in log, log
            if scenario in ('focus-invalid-repeat', 'tab-invalid-repeat'):
                first = evidence['invalidRepeatFirst']
                assert evidence['invalidRepeatInjected'] and evidence['editorOpen'] and evidence['fieldFocus'], evidence
                assert not evidence['fieldReadOnly'] and not evidence['continuationPending'], evidence
                assert evidence['error'] == first['error'] and first['error'], evidence
                assert first['fieldFocus'] and not first['readOnly'], evidence
                assert first['sourceReceipt'] == evidence['sourceReceipt'] == evidence['selected'], evidence
                assert first['uri'] == evidence['editorTarget'] == evidence['currentUri'] == uri(source), evidence
                for result_name, first_name, pre_name in (('fieldText', 'text', 'text'), ('fieldCursor', 'cursor', 'cursor'),
                        ('fieldSelectionStart', 'selectionStart', 'selectionStart'), ('fieldSelectionEnd', 'selectionEnd', 'selectionEnd')):
                    assert evidence[result_name] == first[first_name] == evidence['preArmSnapshot'][pre_name], evidence
                marker = 'filter click' if scenario == 'focus-invalid-repeat' else 'Tab'
                assert f'CONTROLLED REPEAT: second actual {marker} with unchanged invalid draft and identical prior validation error' in log, log
            continuation = scenario in ('next', 'next-chain', 'repeat-submit', 'repeat-submit-late', 'previous', 'same-name', 'tree-parent-next')
            mutated = scenario in ('next', 'next-chain', 'repeat-submit', 'repeat-submit-late', 'cancel-after-worker', 'rapid-input', 'previous', 'first-boundary', 'last-boundary',
                                   'focus-valid', 'latest-pointer', 'enter-latest-pointer', 'enter-latest-menu', 'tree-parent-next')
            expected = dict(before)
            if scenario in ('enter-latest-pointer', 'enter-latest-menu'):
                admission, first = evidence['completionAdmission'], evidence['firstCompletionFrame']
                assert admission['creatingDirectory'], evidence
                assert admission['menuVisible'] if scenario == 'enter-latest-menu' else admission['filterFocus'], evidence
                assert admission['sourceReceipt'] == admission['editorSourceReceipt'] == evidence['sourceReceipt'], evidence
                assert admission['uri'] == uri(source), evidence
                assert first['newOwnerFocus'] and first['ownerUnchanged'] and not first['editorOpen'], evidence
                assert first['frame'] > first['completionBarrier'], evidence
                assert first['inputRevision'] == admission['inputRevision'], evidence
                assert not evidence['editorOpen'], evidence
                assert evidence['selected'][0]['identity'] == evidence['sourceReceipt'][0]['identity'], evidence
                destination = 'filter mode menu with real Down' if scenario == 'enter-latest-menu' else 'filter'
                assert f'CONTROLLED ORDER: real Enter admitted creating=true then actual {destination} click in same dispatch' in log, log
                if scenario == 'enter-latest-menu':
                    assert admission['comboFocus'] and admission['menuHighlightAfter'] == admission['menuHighlightBefore'] + 1, evidence
                    assert first['menuVisible'] and first['comboFocus'], evidence
                    closed = json.loads((case / 'frame.menu-closed.json').read_text())
                    assert not closed['menuVisible'] and closed['comboFocus'], closed
                    assert closed['currentUri'] == uri(target) and closed['selected'] == evidence['selected'], closed
                    assert 'CONTROLLED LIFECYCLE: real Escape closed newer filter mode menu after completion with combo focus' in log, log
            if scenario == 'rapid-input':
                assert evidence['rapidInputSameDispatch'], evidence
                assert typed.isascii(), typed
                assert 'CONTROLLED ORDER: real F2/CtrlA/ASCII text in one dispatch with no focus wait' in log, log
            if scenario == 'programmatic-focus':
                assert 'CLEANUP AFTER EVIDENCE: actual editor click restores focus before editor Escape' in log, log
            if scenario in ('repeat-submit', 'repeat-submit-late'):
                assert evidence['repeatPendingSeen'], evidence
                assert evidence['error'] == '', evidence
                if scenario == 'repeat-submit-late':
                    assert evidence['repeatLateInjected'], evidence
                    assert 'CONTROLLED ORDER: real Enter/Tab at creating=false with original continuationPending editor' in log, log
            if scenario in ('repeat-submit-late', 'cancel-after-worker'):
                window = evidence['lateWindow']
                assert not window['creatingDirectory'] and window['continuationPending'] and window['originalFieldFocused'], evidence
                assert window['uri'] == uri(source) and window['text'] == typed and window['sourceReceipt'] == evidence['sourceReceipt'], evidence
            if scenario == 'cancel-after-worker':
                assert evidence['repeatPendingSeen'] and evidence['cancelLateInjected'] and not evidence['repeatLateInjected'], evidence
                assert 'CONTROLLED ORDER: real Escape at creating=false with original continuationPending editor' in log, log
                assert not evidence['editorOpen'] and evidence['currentUri'] == uri(target) and evidence['error'] == '', evidence
                assert len(evidence['selected']) == 1 and evidence['selected'][0]['uri'] == uri(target), evidence
                assert evidence['selected'][0]['identity'] == evidence['sourceReceipt'][0]['identity'], evidence
            if mutated:
                expected = {(target + name[len(source):] if name == source or name.startswith(source + b'/') else name): value
                            for name, value in before.items()}
            if scenario in ('focus-conflict-late-type', 'focus-conflict-late-retain', 'focus-conflict-late-retain-clear'):
                late_text = 'b' if scenario in ('focus-conflict-late-retain', 'focus-conflict-late-retain-clear') else 'q'
                admission, first = evidence['lateTypeAdmission'], evidence['lateTypeFirstError']
                assert admission['creatingDirectory'] and admission['filterFocus'] and admission['filterTextAfterKey'] == late_text, evidence
                assert admission['sourceReceipt'] == evidence['sourceReceipt'], evidence
                assert first['filterFocus'] and not first['fieldFocus'] and first['filterText'] == late_text and first['error'], evidence
                assert first['fieldText'] == typed and first['sourceReceipt'] == evidence['sourceReceipt'], evidence
                assert evidence['filterFocus'] and not evidence['fieldFocus'] and evidence['filterText'] == ('' if scenario == 'focus-conflict-late-retain-clear' else late_text), evidence
                assert evidence['fieldText'] == typed and evidence['editorOpen'] and evidence['error'], evidence
                assert evidence['editorTarget'] == uri(source) and evidence['editorSourceReceipt'] == evidence['sourceReceipt'], evidence
                assert f'CONTROLLED ORDER: rename outside conflict admitted creating=true then real filter {late_text} in same dispatch' in log, log
                if scenario == 'focus-conflict-late-retain':
                    publication = evidence['filterPublication']
                    assert evidence['filterPublicationObserved'] and publication['senderIsOwner'], evidence
                    assert publication['signalIndex'] >= 0 and publication['state']['text'] == 'b', evidence
                    assert evidence['resultFrame'] > publication['frame'], evidence
                    retained_rows = ([json.loads(evidence['rowsAfter'][0]['sourceSnapshot'])[0]]
                                     if view == 'tree' and len(evidence['rowsAfter']) == 1 else evidence['rowsAfter'])
                    assert retained_rows == evidence['sourceReceipt'] == evidence['selected'], evidence
                    assert evidence['currentUri'] == uri(source), evidence
                    row = evidence['retainedVisibleRow']
                    assert row['index'] == 0 and row['uri'] == uri(source) and row['sourceReceipt'] == evidence['sourceReceipt'], evidence
                    assert row['visibleFrame'][2] > 0 and row['visibleFrame'][3] > 0, evidence
                    assert 'CONTROLLED FILTER: queued owner filterStateChanged text=b observed before fresh-frame retained-row assertion' in log, log
                    if view == 'gallery':
                        assert evidence['galleryCurrentIndex'] == 0, evidence
                elif scenario == 'focus-conflict-late-retain-clear':
                    assert 'CONTROLLED FILTER CLEAR: one real Escape on focused nonempty filter after exact retained-row fresh frame' in log, log
                    publication, cleared = evidence['filterPublication'], evidence['clearPublication']
                    retained, row = evidence['retainedVisibleRow'], evidence['clearedVisibleRow']
                    assert evidence['filterPublicationObserved'] and publication['senderIsOwner'] and publication['state']['text'] == 'b', evidence
                    assert retained['frameNumber'] > publication['frame'] and retained['index'] == 0, evidence
                    assert retained['uri'] == uri(source) and retained['sourceReceipt'] == evidence['sourceReceipt'], evidence
                    assert retained['visibleFrame'][2] > 0 and retained['visibleFrame'][3] > 0, evidence
                    assert cleared['senderIsOwner'] and cleared['signalIndex'] >= 0 and cleared['state']['text'] == '', evidence
                    assert cleared['frame'] >= retained['frameNumber'] and row['frameNumber'] > cleared['frame'], evidence
                    assert evidence['rowsAfter'] == evidence['rowsBefore'] and evidence['selected'] == evidence['sourceReceipt'], evidence
                    assert evidence['rootCurrentIndex'] == evidence['viewportCurrentIndex'] == row['index'] == 1, evidence
                    assert evidence['currentUri'] == row['uri'] == uri(source) and row['sourceReceipt'] == evidence['sourceReceipt'], evidence
                    assert row['visibleFrame'][2] > 0 and row['visibleFrame'][3] > 0, evidence
                else:
                    publication = evidence['filterPublication']
                    assert evidence['filterPublicationObserved'] and publication['senderIsOwner'], evidence
                    assert publication['state']['text'] == 'q' and evidence['resultFrame'] > publication['frame'], evidence
                    assert evidence['rowsAfter'] == [] and evidence['selected'] == [] and evidence['currentUri'] == '', evidence
            else:
                assert sorted(row['uri'] for row in evidence['rowsAfter']) == sorted(uri(name) for name in expected), evidence
            if scenario == 'next-chain':
                expected[chain_target] = expected.pop(neighbor)
                chain = json.loads((case / 'frame.chain.json').read_text())
                assert chain['currentUri'] == uri(chain_target) and not chain['editorOpen'], chain
                assert len(chain['selected']) == 1 and chain['selected'][0]['uri'] == uri(chain_target), chain
                assert chain['selected'][0]['identity'] == chain['frozenNeighborReceipt']['identity'], chain
                assert chain['frozenNeighborReceipt']['uri'] == uri(neighbor), chain
                assert sorted(row['uri'] for row in chain['rowsAfter']) == sorted(uri(name) for name in expected), chain
            after = inventory(home)
            save_inventory('inventory-after.json', after)
            assert after == expected, (view, scenario)
            if continuation:
                assert evidence['frozenNeighbor'] == uri(neighbor), evidence
                expected_neighbor = target + neighbor[len(source):] if scenario == 'tree-parent-next' else neighbor
                assert evidence['editorTarget'] == uri(expected_neighbor) and evidence['currentUri'] == uri(expected_neighbor), evidence
                assert evidence['editorOpen'] and evidence['fieldFocus'], evidence
                # The new editor must carry the neighbor's original receipt, not the renamed row's.
                selected = evidence['selected']
                original = next(row for row in evidence['rowsBefore'] if row['uri'] == uri(neighbor))
                if view == 'tree':
                    original = json.loads(original['sourceSnapshot'])[0]
                assert selected[0]['uri'] == uri(expected_neighbor), evidence
                assert selected[0]['identity'] == original['identity'], evidence
                if scenario != 'tree-parent-next':
                    assert selected == [original], evidence
            journal = case / 'state/hics-fm/undo.jsonl'
            records = [json.loads(line) for line in journal.read_text().splitlines()] if journal.exists() else []
            conflict = scenario in ('focus-conflict', 'focus-conflict-late-type', 'focus-conflict-late-retain', 'focus-conflict-late-retain-clear', 'tab-conflict')
            if scenario == 'next-chain':
                assert [r['k'] for r in records] == ['op.begin', 'step.done', 'op.commit'] * 2, records
                assert len({r['op'] for r in records}) == 2, records
                for offset, old, new in ((0, source, target), (3, neighbor, chain_target)):
                    group = records[offset:offset + 3]
                    assert len({r['op'] for r in group}) == 1 and group[0]['kind'] == 'rename', records
                    assert group[0]['source'] == uri(old) and group[0]['target'] == uri(new), records
                    assert group[1]['created'] == uri(new), records
            elif mutated or conflict:
                assert [r['k'] for r in records] == (['op.begin', 'op.abort'] if conflict
                                                   else ['op.begin', 'step.done', 'op.commit']), records
                assert len({r['op'] for r in records}) == 1 and records[0]['kind'] == 'rename', records
                assert records[0]['source'] == uri(source) and records[0]['target'] == uri(target), records
                if conflict:
                    assert records[1]['reason'].endswith('(os error 17)'), records
                else:
                    assert records[1]['created'] == uri(target), records
            else:
                assert records == [], records
            result['cases'].append({'view': view, 'case': scenario, 'passed': True,
                'independentFullNamespaceInodePayloadJournal': True, 'acceptanceEligible': not a.disable_rename_observer, 'exitCode': completed.returncode})
            print('DIAGNOSTIC ONLY rename workflow:' if a.disable_rename_observer else 'PASS independent rename workflow:', view, scenario, flush=True)
    result['status'] = 'diagnostic-only' if a.disable_rename_observer else 'passed'
except BaseException as error:
    result['status'] = 'failed'
    result['error'] = {'type': type(error).__name__, 'message': str(error)}
    raise
finally:
    (output / 'result.json').write_text(json.dumps(result, indent=2) + '\n')
