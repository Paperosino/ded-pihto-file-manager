#!/usr/bin/env python3
"""Real F2/wheel rename persistence in Details/Tree, independent disk+journal oracle.

Controlled refresh is deliberate instrumentation, not a naturally reproduced watcher race.
Other views, filter changes, IME and focus-loss policies are outside this narrow probe.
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
a = parser.parse_args()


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
result = dict(status='running', appSha256=hashlib.sha256(binary.read_bytes()).hexdigest(), cases=[],
              unproved=['Icons', 'Columns', 'Gallery', 'filter persistence', 'focus-loss policy'])
base = {k: v for k, v in os.environ.items() if not k.startswith('HICS_FM_')}
try:
    for mode in ('details', 'tree'):
        case = output / mode
        home = case / 'home'
        runtime = case / 'run'
        runtime.mkdir(parents=True, mode=0o700)
        home.mkdir(parents=True)
        (case / 'inline-rename-fixture').write_text('owned persistent inline rename fixture\n')
        for index in range(320):
            (home / f'entry-{index:04d}.txt').write_bytes(f'payload {index}\n'.encode())
        source, target = b'entry-0000.txt', b'renamed.txt'
        before = inventory(home)

        def uri(relative):
            return 'file://' + quote_from_bytes(os.fsencode(home) + b'/' + relative, safe='/')

        env = base | dict(CUDA_CACHE_PATH=str(case / 'cuda-cache'), HOME=str(home), XDG_CONFIG_HOME=str(case / 'config'),
            XDG_STATE_HOME=str(case / 'state'), XDG_DATA_HOME=str(case / 'data'),
            XDG_CACHE_HOME=str(case / 'cache'), XDG_RUNTIME_DIR=str(runtime), TMPDIR='/var/tmp/dpfm/tmp',
            QT_QPA_PLATFORM='offscreen', QT_QUICK_BACKEND='software', QT_FORCE_STDERR_LOGGING='1',
            LANGUAGE='en', LANG='en_US.UTF-8', LC_ALL='en_US.UTF-8',
            DBUS_SESSION_BUS_ADDRESS='unix:path=' + str(case / 'absent-bus'),
            HICS_FM_SMOKE_INLINE_RENAME='1', HICS_FM_EXPECTED_ROWS='320',
            HICS_FM_TEST_INLINE_RENAME_VIEW=mode, HICS_FM_TEST_INLINE_RENAME_SOURCE=uri(source),
            HICS_FM_TEST_INLINE_RENAME_TYPED='renamed.txt', HICS_FM_SMOKE_OUTPUT=str(case / 'frame'))
        completed = subprocess.run([str(binary), '--smoke-test'], env=env, capture_output=True, text=True, timeout=40)
        log = completed.stdout + completed.stderr
        (case / 'app.log').write_text(log)
        if "PASS: same live delegate rebound and selection restored" not in log:
            raise RuntimeError((mode, log[-1500:]))
        assert completed.returncode == 0, (mode, completed.returncode, log[-6000:])
        assert 'PASS: persistent inline rename view=' + mode in log, log
        assert 'PASS: physical wheel hides and recycles source row while same editor retains draft' in log, log
        assert not any(error in log for error in ('hics-fm-qml:', 'ReferenceError:', 'TypeError:')), log
        for suffix in ('before', 'selected', 'editor', 'hidden', 'result'):
            png = (case / ('frame.' + suffix + '.png')).read_bytes()
            assert len(png) > 8 and png.startswith(b'\x89PNG\r\n\x1a\n'), (mode, suffix)
        # The detached field covers the first row. No other column may
        # paint through the rest of the shelf in the fixed 1100x760 scene.
        from PySide6.QtGui import QImage
        frame = QImage(str(case / 'frame.hidden.png'))
        assert (frame.width(), frame.height()) == (1100, 760), (mode, frame.width(), frame.height())
        top = 176 if mode == 'details' else 132
        colors = {frame.pixel(x, y) for x in range(525, 1070) for y in range(top+2, top+58)}
        assert len(colors) == 1, (mode, 'detached editor background', len(colors))
        expected = dict(before)
        expected[target] = expected.pop(source)
        assert inventory(home) == expected, mode
        journal = case / 'state/hics-fm/undo.jsonl'
        records = [json.loads(line) for line in journal.read_text().splitlines()]
        assert [r['k'] for r in records] == ['op.begin', 'step.done', 'op.commit'], records
        assert len({r['op'] for r in records}) == 1, records
        assert records[0]['kind'] == 'rename' and records[0]['source'] == uri(source) and records[0]['target'] == uri(target), records
        assert records[1]['created'] == uri(target), records
        result['cases'].append(dict(view=mode, passed=True, controlledReadRefresh=True,
                                    sourceRecycled=True, submitRoute='mouse-confirm' if mode == 'tree' else 'Enter',
                                    independentNamespaceInodeBytesJournal=True))
        print('PASS independent persistent inline rename namespace/inode/bytes/journal:', mode, flush=True)
    result['status'] = 'passed'
except BaseException as error:
    result['status'] = 'failed'
    result['error'] = dict(type=type(error).__name__, message=str(error))
    raise
finally:
    (output / 'result.json').write_text(json.dumps(result, indent=2) + '\n')
