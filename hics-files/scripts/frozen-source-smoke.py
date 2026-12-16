#!/usr/bin/env python3
"""Real confirmation UI with controlled selection/navigation/replacement mutations."""
from fixture_checks import fixture_check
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
output = a.output.resolve()
if not str(output).startswith('/var/tmp/dpfm/') or output.exists():
    parser.error('output must be fresh below /var/tmp/dpfm/')
output.mkdir(mode=0o700)
binary = a.binary.resolve(strict=True)
manifest = dict(status='running', appSha256=hashlib.sha256(binary.read_bytes()).hexdigest(), cases=[])
base = {k: v for k, v in os.environ.items() if not k.startswith('HICS_FM_')}


try:
    for kind, swap, raw in [('move', False, False), ('delete', False, False),
                            ('move', True, False), ('delete', True, False),
                            ('move', False, True), ('delete', False, True)]:
        name = kind + ('-swap' if swap else '-raw' if raw else '-plain')
        case = output / name
        home = case / 'home'
        (home / 'destination').mkdir(parents=True)
        (case / 'frozen-source-fixture').write_text('owned fixture\n')
        (home / 'keep.txt').write_bytes(b'keep this file')
        source_name = b'victim-\xff.txt' if raw else b'victim.txt'
        source = os.fsencode(home) + b'/' + source_name
        with open(source, 'wb') as stream:
            stream.write(b'original payload')
        before = inventory(home)
        fixture_check(before[source_name][-1], '==', b'original payload')
        fixture_check(before[b'keep.txt'][-1], '==', b'keep this file')
        source_uri = 'file://' + quote_from_bytes(source, safe='/')
        target_uri = 'file://' + quote_from_bytes(os.fsencode(home / 'destination') + b'/' + source_name, safe='/')
        env = base | dict(HOME=str(home), XDG_CONFIG_HOME=str(case / 'config'),
            XDG_STATE_HOME=str(case / 'state'), XDG_DATA_HOME=str(case / 'data'),
            XDG_CACHE_HOME=str(case / 'cache'), TMPDIR='/var/tmp/dpfm/tmp',
            QT_QPA_PLATFORM='offscreen', QT_QUICK_BACKEND='software',
            QT_FORCE_STDERR_LOGGING='1',
            LANGUAGE='en', LANG='en_US.UTF-8', LC_ALL='en_US.UTF-8',
            DBUS_SESSION_BUS_ADDRESS='unix:path=' + str(case / 'absent-bus'),
            HICS_FM_SMOKE_FROZEN_SOURCES='1', HICS_FM_EXPECTED_ROWS='3',
            HICS_FM_TEST_FROZEN_KIND=kind, HICS_FM_TEST_FROZEN_SWAP=str(int(swap)),
            HICS_FM_TEST_FROZEN_SOURCE_URI=source_uri, HICS_FM_TEST_FROZEN_SOURCE_HEX=source.hex(),
            HICS_FM_SMOKE_OUTPUT=str(case / 'result.png'))
        result = subprocess.run([str(binary), '--smoke-test'], env=env, capture_output=True, text=True, timeout=35)
        (case / 'app.log').write_text(result.stdout + result.stderr)
        assert result.returncode == 0, (name, result.returncode, result.stderr[-5000:])
        fixture_check(f'PASS: frozen {kind} source survives controlled selection and location mutation; replacement={int(swap)}', 'in', result.stderr)
        assert not any(error in result.stderr for error in ('hics-fm-qml:', 'ReferenceError:', 'TypeError:')), result.stderr
        fixture_check((case / 'result.png').read_bytes().startswith(b'\x89PNG\r\n\x1a\n'))
        after = inventory(home)
        expected = dict(before)
        if swap:
            expected[source_name + b'.saved'] = expected.pop(source_name)
            expected[source_name] = (*after[source_name][:3], b'replacement')
            fixture_check(after[source_name][2], '!=', before[source_name][2])
        elif kind == 'move':
            expected[b'destination/' + source_name] = expected.pop(source_name)
        else:
            expected.pop(source_name)
        assert after == expected, (name, before, after)
        journal = case / 'state/hics-fm/undo.jsonl'
        records = [json.loads(line) for line in journal.read_text().splitlines()] if journal.exists() else []
        if kind == 'move' and not swap:
            assert [record['k'] for record in records] == ['op.begin', 'step.done', 'op.commit'], records
            begin = records[0]
            assert begin['source'] == source_uri and begin['target'] == target_uri, begin
            assert len({record['op'] for record in records}) == 1, records
        else:
            assert records == [], records
        manifest['cases'].append(dict(name=name, passed=True))
        print('PASS independent fixture inventory/inode/journal:', name, flush=True)
    manifest['status'] = 'passed'
except BaseException as error:
    manifest['status'] = 'failed'
    manifest['error'] = dict(type=type(error).__name__, message=str(error))
    raise
finally:
    (output / 'result.json').write_text(json.dumps(manifest, indent=2) + '\n')
