#!/usr/bin/env python3
"""VIS-070 partial: actual Delete, hide retained pane before queued GUI completion.

The controlled same-stack interval proves pending GUI completion lifetime, not a
worker still in a syscall. CopyDialog is modal and cancels on close; it cannot
supply this background-pane scenario. Direct trash has no operation journal.
"""
from fixture_checks import fixture_check
import argparse
import configparser
import hashlib
import json
import os
from pathlib import Path
import re
import stat
import subprocess
from urllib.parse import unquote_to_bytes
from fixture_inventory import inventory

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('--binary', type=Path, required=True)
parser.add_argument('--output', type=Path, required=True)
parser.add_argument('--language', choices=('en', 'ru'), default='en')
parser.add_argument('--narrow', action='store_true')
parser.add_argument('--reduced', action='store_true')
parser.add_argument('--source-swap', action='store_true', help='controlled cached-selection inode replacement before Delete')
a = parser.parse_args()
output = a.output.resolve()
if not str(output).startswith('/var/tmp/dpfm/') or output.exists():
    parser.error('output must be fresh below /var/tmp/dpfm/')
filesystem = subprocess.check_output(['findmnt', '-n', '-o', 'FSTYPE', '-T', str(output.parent)], text=True).strip()
if filesystem in ('tmpfs', 'ramfs'):
    parser.error('fixtures must reside on disk, not tmpfs/ramfs')
output.mkdir(mode=0o700)
binary = a.binary.resolve(strict=True)
manifest = dict(status='running', sourceSwap=a.source_swap, appSha256=hashlib.sha256(binary.read_bytes()).hexdigest(),
                scope=__doc__, language=a.language, narrow=a.narrow, reduced=a.reduced, cases=[])
base = {k: v for k, v in os.environ.items() if not k.startswith('HICS_FM_')}
try:
    for owner in ('primary', 'secondary'):
        case = output / owner
        home = case / 'home'
        data = case / 'data'
        data.mkdir(parents=True)
        for pane in ('primary', 'secondary'):
            folder = home / pane
            bundle = folder / 'bundle'
            (bundle / 'nested').mkdir(parents=True)
            (bundle / 'nested/payload.bin').write_bytes(bytes(range(256)) * 4)
            (bundle / '.hidden').write_bytes(b'hidden payload\x00\xff')
            (bundle / 'plain.txt').write_bytes(b'preserved trash source\n')
            (bundle / 'relative-link').symlink_to('plain.txt')
            (bundle / 'dangling-link').symlink_to('missing-target')
            (folder / 'keep.txt').write_bytes(b'unselected ' + pane.encode())
        (case / 'split-job-fixture').write_text('owned pending GUI completion fixture\n')
        fixture_check(home.stat().st_dev == data.stat().st_dev, invariant='home trash must remain on fixture filesystem')
        before = inventory(home)
        for pane in (b'primary', b'secondary'):
            fixture_check(stat.S_ISDIR(before[pane + b'/bundle'][0]))
            fixture_check(stat.S_ISLNK(before[pane + b'/bundle/dangling-link'][0]))
            fixture_check(before[pane + b'/bundle/dangling-link'][3], '==', b'missing-target')
            fixture_check(before[pane + b'/bundle/relative-link'][3], '==', b'plain.txt')
        source = home / owner / 'bundle'
        prefix = owner.encode() + b'/bundle'
        expected_home = {key: value for key, value in before.items() if key != prefix and not key.startswith(prefix + b'/')}
        expected_trash = {b'bundle' + key[len(prefix):]: value for key, value in before.items()
                          if key == prefix or key.startswith(prefix + b'/')}
        env = base | dict(HOME=str(home), XDG_CONFIG_HOME=str(case / 'config'),
            XDG_STATE_HOME=str(case / 'state'), XDG_DATA_HOME=str(data), XDG_CACHE_HOME=str(case / 'cache'),
            TMPDIR='/var/tmp/dpfm/tmp', QT_QPA_PLATFORM='offscreen', QT_QUICK_BACKEND='software',
            QT_FORCE_STDERR_LOGGING='1', LANGUAGE=a.language,
            LANG=('ru_RU.UTF-8' if a.language == 'ru' else 'en_US.UTF-8'),
            DBUS_SESSION_BUS_ADDRESS='unix:path=' + str(case / 'absent-bus'), HICS_FM_EXPECTED_ROWS='2',
            HICS_FM_SMOKE_SPLIT_JOB='1', HICS_FM_SMOKE_SPLIT_JOB_PRIMARY=str(int(owner == 'primary')),
            HICS_FM_SMOKE_TRASH_SOURCE_SWAP=str(int(a.source_swap)),
            HICS_FM_SMOKE_OUTPUT=str(case / 'result.png'))
        env['LC_ALL'] = env['LANG']
        if a.narrow:
            env['HICS_FM_SMOKE_NARROW'] = '1'
        if a.reduced:
            env['HICS_FM_REDUCED_MOTION'] = '1'
        completed = subprocess.run([str(binary), '--smoke-test'], env=env, capture_output=True, text=True, timeout=35)
        text = completed.stdout + completed.stderr
        (case / 'app.log').write_text(text)
        assert completed.returncode == 0, (owner, completed.returncode, text[-6000:])
        assert 'PASS split-job: actual Delete; physical keep-other;' in text and f'(owner={owner})' in text, text
        assert f'split-job witnessed pending GUI completion at physical hide owner={owner}' in text, text
        assert not any(error in text for error in ('hics-fm-qml:', 'ReferenceError:', 'TypeError:')), text
        fixture_check((case / 'result.png').read_bytes().startswith(b'\x89PNG\r\n\x1a\n'))
        if a.source_swap:
            fixture_check(f'PASS controlled trash source swap refused owner={owner}', 'in', text)
            after = inventory(home)
            saved = {prefix + b'.saved' + key[len(prefix):]: value for key, value in before.items()
                     if key == prefix or key.startswith(prefix + b'/')}
            fixture_check({key: value for key, value in after.items() if key in saved} == saved, invariant='original source identity/payload lost')
            replacement_keys = {prefix, prefix + b'/replacement.txt'}
            fixture_check(set(after) == set(expected_home) | set(saved) | replacement_keys, invariant='unexpected namespace mutation')
            fixture_check({key: after[key] for key in expected_home} == expected_home, invariant='unselected objects changed')
            fixture_check(stat.S_ISDIR(after[prefix][0]) and after[prefix][1:3] != before[prefix][1:3])
            fixture_check(stat.S_ISREG(after[prefix + b'/replacement.txt'][0]))
            fixture_check(after[prefix + b'/replacement.txt'][3], '==', b'replacement must stay\n')
            for directory in (data / 'Trash/files', data / 'Trash/info'):
                fixture_check(not directory.exists() or not os.listdir(directory), invariant='refused source published trash data')
        else:
            fixture_check(inventory(home) == expected_home, invariant='source/unselected namespace changed unexpectedly')
            fixture_check(inventory(data / 'Trash/files') == expected_trash, invariant='trash identity, bytes, links or inventory differ')
            info_dir = data / 'Trash/info'
            fixture_check(sorted(os.listdir(info_dir)), '==', ['bundle.trashinfo'])
            info = configparser.ConfigParser(interpolation=None)
            info.read(info_dir / 'bundle.trashinfo')
            fixture_check(info.sections(), '==', ['Trash Info'])
            fixture_check(unquote_to_bytes(info['Trash Info']['Path']), '==', os.fsencode(source))
            fixture_check(re.fullmatch(r'\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}', info['Trash Info']['DeletionDate']))
        journal = case / 'state/hics-fm/undo.jsonl'
        fixture_check(not journal.exists() or not journal.read_bytes(), invariant='direct trash unexpectedly wrote journal')
        hashes = {key.hex(): hashlib.sha256(value[3]).hexdigest()
                  for key, value in expected_trash.items() if stat.S_ISREG(value[0])}
        manifest['cases'].append(dict(owner=owner, passed=True, preservedFileSha256=hashes, journal='unchanged/absent'))
        label = ('PASS controlled source replacement refused; original and replacement preserved; journal unchanged:'
                 if a.source_swap else 'PASS independent private Trash inode/link-safe inventory/hash/info; journal unchanged:')
        print(label, owner, flush=True)
    manifest['status'] = 'passed'
except BaseException as error:
    manifest['status'] = 'failed'
    manifest['error'] = dict(type=type(error).__name__, message=str(error))
    raise
finally:
    (output / 'result.json').write_text(json.dumps(manifest, indent=2) + '\n')
