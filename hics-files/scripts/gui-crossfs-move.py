#!/usr/bin/env python3
"""Drive the real Move picker across filesystems; only private synthetic files are touched."""
from fixture_checks import fixture_check
import argparse
from fixture_checks import expect_equal
import hashlib
import json
import os
from pathlib import Path
import shutil
import signal
import subprocess
import sys
import tempfile
from urllib.parse import unquote_to_bytes

root = Path(__file__).resolve().parents[1]
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('--binary', type=Path, default=root / 'target/debug/hics-fm-app')
parser.add_argument('--kind', choices=['file', 'directory', 'empty'], required=True)
parser.add_argument('--deny-hardlink', action='store_true', help='Simulate EOPNOTSUPP on an existing regular file in the two-name fixture')
parser.add_argument('--restore', action='store_true', help='Use the real two-step retained source restore after the partial directory move')
parser.add_argument('--purge', action='store_true', help='Review and permanently purge the retained payload through the real recovery UI')
parser.add_argument('--output', type=Path, required=True, help='Fresh evidence directory')
parser.add_argument('--notice', choices=['open', 'dismiss', 'blocked', 'expired', 'denied'])
parser.add_argument('--history', action='store_true', help='Seed fifty reviewed records before a fresh move')
args = parser.parse_args()
if args.history and args.notice != 'open':
    parser.error('history needs an open notification')
if args.notice and ((args.notice == 'denied') != args.deny_hardlink or
                    (args.notice != 'open' and (args.restore or args.purge))):
    parser.error('inconsistent notification scenario')
if args.restore and args.purge: parser.error('choose restore or purge, not both')
if args.deny_hardlink and (args.kind != 'directory' or args.restore or args.purge): parser.error('use directory without restore/purge for hardlink rejection')
def verified_disk_directory(path):
    path = Path(path).resolve(strict=True)
    if not path.is_dir():
        parser.error(f'not a directory: {path}')
    mounted = subprocess.run(
        ['findmnt', '--noheadings', '--output', 'FSTYPE', '--target', str(path)],
        check=True, capture_output=True, text=True,
    ).stdout.split()
    if not mounted or any(kind in ('tmpfs', 'ramfs') for kind in mounted):
        parser.error(f'disk storage required; tmpfs/ramfs forbidden: {path}')
    return path


configured_second = os.environ.get('HICS_FM_TEST_SECOND_FS')
if not configured_second:
    print(json.dumps({'status': 'not-run', 'reason': 'HICS_FM_TEST_SECOND_FS is unset; distinct disk filesystem required'}))
    raise SystemExit(77)
second = verified_disk_directory(configured_second)
scratch = verified_disk_directory(os.environ.get('TMPDIR', '/var/tmp/dpfm/tmp'))
if scratch.stat().st_dev == second.stat().st_dev:
    parser.error('HICS_FM_TEST_SECOND_FS must have a distinct st_dev; no synthetic EXDEV substitution')
output = args.output.resolve()
if output.exists(): parser.error('output must be fresh')
existing_parent = output.parent
while not existing_parent.exists():
    existing_parent = existing_parent.parent
verified_disk_directory(existing_parent)
output.mkdir(parents=True, mode=0o700)
private = Path(tempfile.mkdtemp(prefix='hics-crossfs-gui-', dir=scratch))
destination_root = None
process = None
passed = False
record = {'status': 'running', 'kind': args.kind, 'restoreRequested': args.restore, 'purgeRequested': args.purge, 'scope': 'Actual offscreen pointer picker; distinct real filesystems; retained move with explicit review/purge'} 
try:
    destination_root = Path(tempfile.mkdtemp(prefix='hics-crossfs-target-', dir=second))
    # Invalid UTF-8 + literal percent/hash exercise the exact URI passed by the picker.
    destination = Path(os.fsdecode(os.fsencode(destination_root) + b'/target-\xff%#'))
    destination.mkdir(mode=0o700)
    home = private / 'home'; home.mkdir(mode=0o700)
    source = home / ('source.bin' if args.kind == 'file' else 'source-tree')
    expected = b'crossfs synthetic source: preserve all bytes\x00\xff\n'
    if args.kind == 'file': source.write_bytes(expected)
    else:
        source.mkdir(mode=0o700)
        if args.kind == 'directory':
            (source / 'body').write_bytes(expected)
            os.link(source / 'body', source / 'alias')
            (source / 'sub').mkdir()
            Path(os.fsdecode(os.fsencode(source) + b'/sub/raw-\xff')).write_bytes(b'raw child')
            os.symlink('body', source / 'link')
    before = source.stat()
    decoy = home / 'zzz-decoy.txt'; decoy.write_bytes(b'decoy must stay')
    binary = args.binary.resolve(strict=True)
    with binary.open('rb') as stream: record['appSha256'] = hashlib.file_digest(stream, 'sha256').hexdigest()
    record.update(sourceUri=source.as_uri(), targetDirectoryUri=destination.as_uri(), sourceDevice=before.st_dev, targetDevice=destination.stat().st_dev)
    (output / 'result.json').write_text(json.dumps(record, indent=2))
    env = dict(PATH='/usr/bin:/bin', TMPDIR=str(scratch), HOME=str(home), LANG='ru_RU.UTF-8', LC_ALL='ru_RU.UTF-8', LANGUAGE='ru_RU',
        XDG_CONFIG_HOME=str(private/'config'), XDG_CACHE_HOME=str(private/'cache'), XDG_DATA_HOME=str(private/'data'), XDG_STATE_HOME=str(private/'state'),
        QT_QPA_PLATFORM='offscreen', QT_QPA_PLATFORMTHEME='', QT_QUICK_BACKEND='software',
        DBUS_SESSION_BUS_ADDRESS='unix:path='+str(private/'absent-session-bus'), DBUS_SYSTEM_BUS_ADDRESS='unix:path='+str(private/'absent-system-bus'),
        HICS_FM_SMOKE_CROSSFS_MOVE='1', HICS_FM_SMOKE_VERBOSE='1', HICS_FM_SMOKE_OUTPUT=str(output/'frame.png'), HICS_FM_EXPECTED_ROWS='2',
        HICS_FM_TEST_CROSSFS_SOURCE=source.as_uri(), HICS_FM_TEST_CROSSFS_TARGET=destination.as_uri(), HICS_FM_TEST_CROSSFS_KIND=args.kind,
        HICS_FM_TEST_CROSSFS_RESTORE='1' if args.restore else '0', HICS_FM_TEST_CROSSFS_PURGE='1' if args.purge else '0')
    history = []
    if args.history:
        journal = private/'state/hics-fm/undo.jsonl'
        journal.parent.mkdir(parents=True, mode=0o700)
        for i in range(50):
            common = dict(op=f"{i+1:026d}", ts="2025-01-01T00:00:00.000Z")
            observed = dict(device_major=0, device_minor=1, inode=i+1, birth=[1, 0])
            history.extend([
                dict(**common, v=2, k="op.begin", retirement="retained_source", observed=observed,
                     kind="rename", source=(home/f"old-{i}").as_uri(),
                     target=(home/f".hics-retained-{i}"/"payload").as_uri()),
                dict(**common, v=1, k="op.reviewed"),
            ])
        journal.touch(mode=0o600, exist_ok=False)
        journal.write_text("".join(json.dumps(event)+"\n" for event in history))
    command = [str(binary),'--smoke-test']
    if args.deny_hardlink:
        env['HICS_TEST_DENY_HARDLINK']='1'
        fixture = private / "deny-hardlink.so"
        subprocess.run(["cc","-shared","-fPIC","-Wall","-Wextra","-Werror",
                        str(root / "tests/deny-hardlink.c"),"-o",str(fixture)],check=True)
        env["LD_PRELOAD"] = str(fixture)
    if args.notice:
        (private/'run').mkdir(mode=0o700)
        env.pop('DBUS_SESSION_BUS_ADDRESS')
        env.update(HICS_FM_TEST_REVIEW_NOTICE=args.notice, XDG_RUNTIME_DIR=str(private/'run'))
        if 'LD_PRELOAD' in env:
            env['REVIEW_PRELOAD'] = env.pop('LD_PRELOAD')
        command = ['dbus-run-session', '--', sys.executable, '-B', str(root/'qa/review-notice/receiver.py'), *command]
    with (output/'session.log').open('w') as log:
        process = subprocess.Popen(command, env=env, stdout=log, stderr=log, start_new_session=True)
        status = process.wait(timeout=75)
    log = (output/'session.log').read_text()
    assert status == 0 and 'PASS crossfs actual pointer' in log, log[-5000:]
    fixture_check((output/'frame.png.partial.png').read_bytes().startswith(b'\x89PNG\r\n\x1a\n'))
    expect_equal(decoy.read_bytes(), b'decoy must stay', case=args.output.name)
    target = destination/source.name
    events = [json.loads(line) for line in (private/'state/hics-fm/undo.jsonl').read_text().splitlines()]
    if args.history:
        fixture_check(events[:len(history)] == history, invariant="old history must survive the move")
        events = events[len(history):]
    if args.deny_hardlink:
        assert "fixture EOPNOTSUPP on hardlink" in log, log[-1200:]
        fixture_check((source/'body').read_bytes() == expected == (source/'alias').read_bytes())
        fixture_check(os.path.samestat((source/'body').stat(), (source/'alias').stat()))
        published = [target/n for n in ('alias','body') if (target/n).exists()]
        fixture_check(len(published) == 1 and published[0].read_bytes() == expected)
        fixture_check(published[0].stat().st_nlink == 1 and (source/'body').stat().st_nlink == 2)
        fixture_check(not any(e.get('retirement') for e in events))
        fixture_check(any(e.get('kind')=='hardlink' for e in events))
        record['injected'] = 'EOPNOTSUPP on destination hardlink'
    else:
        fixture_check(source.exists() == args.restore, invariant='source claim/restore did not match the explicit request')
        begins = [e for e in events if e.get('retirement')=='retained_source']
        fixture_check(len(begins), '==', 1)
        observations = [e for e in events if e['op']==begins[0]['op'] and e['k']=='step.done']
        fixture_check(len(observations)==1 and observations[0].get('retained_anchor'))
        retained = Path(os.fsdecode(unquote_to_bytes(observations[0]['created'][7:])))
        fixture_check(retained.is_relative_to(home))
        if args.purge:
            fixture_check(not retained.exists(), invariant='purged payload still exists')
            data = target
        else:
            data = source if args.restore else retained
            fixture_check((data.is_file() if args.kind == "file" else data.is_dir()))
            fixture_check((data.stat().st_dev, data.stat().st_ino), '==', (before.st_dev,before.st_ino))
        if args.restore:
            record['restoredSourceUri'] = source.as_uri()
            fixture_check(not retained.exists())
            restores = [event for event in events if event.get('retirement')=='restore_source']
            fixture_check(len(restores)==1 and restores[0]['restore_of']==begins[0]['op'])
            fixture_check(any(event['op']==restores[0]['op'] and event.get('restore_result',{}).get('status')=='restored' for event in events))
            fixture_check(any(event['op']==restores[0]['op'] and event['k']=='op.commit' for event in events))
            fixture_check('explicit two-step source restore', 'in', log)
        if args.purge:
            fixture_check(not source.exists() and not retained.exists(), invariant='source or retained payload survived purge')
            purges = [event for event in events if event.get('retirement')=='purge_source']
            fixture_check(len(purges)==1 and purges[0]['restore_of']==begins[0]['op'])
            fixture_check(any(event['op']==purges[0]['op'] and event.get('restore_result',{}).get('status')=='purged' for event in events))
            fixture_check(any(event['op']==purges[0]['op'] and event['k']=='op.commit' for event in events))
            fixture_check('explicit review and permanent purge', 'in', log)
            record['purgedUri'] = retained.as_uri()
        if args.kind == 'file':
            fixture_check(data.read_bytes() == expected == target.read_bytes())
            copies = [e for e in events if e['k']=='op.begin' and e.get('kind')=='copy']
            expect_equal(len(copies), 1, case=args.output.name)
            commit, = [e for e in events if e['k']=='op.commit' and e['op']==copies[0]['op']]
            fixture_check(events.index(commit) < events.index(begins[0]), invariant='no claim before durable publication')
        elif args.kind=='directory':
            fixture_check((data/'body').read_bytes()==expected==(target/'body').read_bytes())
            fixture_check((data/'body').stat().st_ino, '==', (data/'alias').stat().st_ino)
            fixture_check((target/'body').stat().st_ino, '==', (target/'alias').stat().st_ino)
            for folder in (data,target):
                expect_equal((folder/'body').stat().st_nlink, 2, case=args.output.name)
                fixture_check(os.readlink(folder/'link'), '==', 'body')
                fixture_check(Path(os.fsdecode(os.fsencode(folder)+b'/sub/raw-\xff')).read_bytes(), '==', b'raw child')
        else: fixture_check(not list(data.iterdir()) and not list(target.iterdir()))
        record['retainedUri']=retained.as_uri()
    passed=True; record['status']='passed'
    print('PASS actual pointer crossfs',args.kind,': lossless picker, journal, zero completed moves, retained review/restore/purge, all synthetic data kept')
finally:
    if process is not None and process.poll() is None:
        os.killpg(process.pid,signal.SIGTERM)
        try: process.wait(timeout=3)
        except subprocess.TimeoutExpired:
            os.killpg(process.pid,signal.SIGKILL); process.wait(timeout=3)
    if not passed:
        record.update(status='failed', fixture=str(private), destinationFixture=str(destination_root))
    (output/'result.json').write_text(json.dumps(record,indent=2)+'\n')
    if passed:
        shutil.rmtree(private)
        if destination_root is not None: shutil.rmtree(destination_root)
