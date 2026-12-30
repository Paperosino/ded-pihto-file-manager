#!/usr/bin/env python3
"""Real batch rename and undo acceptance with independent raw-byte disk oracle."""
from fixture_checks import verify_network_picker
from fixture_checks import fixture_check
import argparse
from fixture_checks import expect_equal
import hashlib
import json
import os
import signal
import subprocess
import sys
import time
import tomllib
from pathlib import Path

from fixture_inventory import inventory
from storage_history import check_history

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('--binary', type=Path, required=True)
parser.add_argument('--output', type=Path, required=True)
parser.add_argument('--locale', choices=('en', 'ru'), default='en')
parser.add_argument('--key-undo', action='store_true')
parser.add_argument('--flow', choices=('restartUndo', 'selection', 'validation', 'order', 'presets', 's3', 'nfs', 'sftp', 'gvfs-ftp', 'gvfs-ftps', 'gvfs-ftpis', 'ftp', 'ftps', 'smb', 'dav', 'storage', 'branch', 'search', 'limit', 'denied', 'recent', 'empty', 'folders', 'bar', 'hover', 'failure'), default='')
parser.add_argument('--weston-prefix', type=Path)
parser.add_argument('--reduced-motion', action='store_true')
parser.add_argument('--search-cold-only', action='store_true', help='Stop after the first search/index session; do not exercise catalogue reopen')
parser.add_argument('--range', action='store_true', help='Exercise grapheme ranges and explicit counter width')
a = parser.parse_args()
if a.flow == 'gvfs-ftpis':
    # The real native URI must use port 990. Never listen on that port in
    # the caller's network namespace or grant host capabilities to the GUI.
    parent = os.environ.pop('HICS_PRIVATE_FTPIS_NET', None)
    if not parent:
        net = os.open('/proc/self/ns/net', os.O_RDONLY)
        subprocess.run(['unshare', '--user', '--map-current-user', '--net', '--keep-caps',
                   sys.executable, '-B', *sys.argv],
                   pass_fds=(net,), env=dict(os.environ, HICS_PRIVATE_FTPIS_NET=str(net)), check=True)
        raise SystemExit(0)
    if os.path.samestat(os.stat('/proc/self/ns/net'), os.fstat(int(parent))):
        raise SystemExit('FTPS fixture must run in a separate network namespace')
    os.close(int(parent))
    import socket
    if socket.if_nameindex() != [(1, 'lo')] or os.geteuid() == 0:
        raise SystemExit('isolated unprivileged FTPS fixture required')
    subprocess.run(['ip', 'link', 'set', 'lo', 'up'], check=True)
if a.range and a.flow:
    parser.error('--range requires the default rename and undo flow')
if a.flow == 'empty' and not a.weston_prefix:
    parser.error('empty includes a real Wayland clipboard transfer; specify --weston-prefix')


def disk_path(path):
    path = path.resolve()
    if not path.is_relative_to('/var/tmp/dpfm'):
        parser.error('binary/output/scratch must be below /var/tmp/dpfm')
    parent = path
    while not parent.exists():
        parent = parent.parent
    fs = subprocess.check_output(['findmnt', '-n', '-o', 'FSTYPE', '-T', str(parent)], text=True).strip()
    if not fs or fs in ('tmpfs', 'ramfs'):
        parser.error('disk-backed paths required')
    return path


binary = disk_path(a.binary).resolve(strict=True)
output = disk_path(a.output)
scratch = disk_path(Path('/var/tmp/dpfm/tmp'))
scratch.mkdir(exist_ok=True)
if output.exists():
    parser.error('output must be fresh')
output.mkdir(mode=0o700)
result = {'status': 'running', 'appSha256': hashlib.sha256(binary.read_bytes()).hexdigest(), 'locale': a.locale}
base = {key: value for key, value in os.environ.items() if not key.startswith('HICS_FM_')}


def check_batch(records, undo_of):
    kinds = [r['k'] for r in records]
    assert kinds[:5] == ['batch.begin'] + ['batch.plan'] * 3 + ['batch.ready'], records
    assert kinds[-1] == 'op.commit' and records[-1]['items'] == 3, records
    assert all(k == 'step.done' for k in kinds[5:-1]), records
    op = records[0]['op']
    assert op is not None and op != undo_of and all(r['op'] == op for r in records), records
    assert records[0]['count'] == 3 and records[0]['undo_of'] == undo_of, records
    return op


def run_batch():
    with (case / 'app.log').open('w') as app_log:
        process = subprocess.Popen([str(binary), '--smoke-test'], env=env, stdout=app_log,
                                   stderr=subprocess.STDOUT)
        try:
            for stage, expected in [('preview', before), ('applied', renamed)]:
                checkpoint = case / f'frame.{stage}'
                deadline = time.monotonic() + 30
                while not checkpoint.exists() and process.poll() is None and time.monotonic() < deadline:
                    time.sleep(0.02)
                assert checkpoint.exists(), f'missing {stage} checkpoint, see {case / "app.log"}'
                actual = inventory(home)
                assert actual == expected, (stage, actual, expected)
                if stage == 'preview':
                    fixture_check(not journal.exists() or not journal.read_bytes(), invariant='preview wrote journal')
                else:
                    forward = [json.loads(line) for line in journal.read_bytes().splitlines()]
                    original = check_batch(forward, None)
                    if a.flow == 'failure':
                        (home / 'doc-02.txt').rename(home / 'kept.txt')
                        (home / 'doc-02.txt').write_bytes(b'foreign')
                        preserved = inventory(home)
                (case / f'frame.{stage}-ok').write_text('verified\n')
            returncode = process.wait(timeout=40)
            if a.flow == 'restartUndo':
                fixture_check(returncode == 0 and inventory(home) == renamed)
                resumed = subprocess.run([str(binary), '--smoke-test'],
                    env=env | {'HICS_FM_TEST_FLOW': 'resumeUndo'}, stdout=app_log,
                    stderr=subprocess.STDOUT, timeout=40)
                returncode = resumed.returncode
        finally:
            if process.poll() is None:
                process.kill()
                process.wait()
    log = (case / 'app.log').read_text(errors='replace')
    marker = 'PASS: preserved failed undo' if a.flow == 'failure' else 'PASS: batch rename and undo'
    assert returncode == 0 and marker in log, log[-6000:]
    assert not any(error in log for error in ('hics-fm-qml:', 'ReferenceError:', 'TypeError:')), log
    restored = inventory(home)
    if a.flow == 'failure':
        fixture_check(restored == preserved and [json.loads(line) for line in journal.read_bytes().splitlines()] == forward)
        result['status'] = 'passed'
        print(marker)
        return
    assert restored == before, (restored, before)
    records = [json.loads(line) for line in journal.read_bytes().splitlines()]
    assert records[:len(forward)] == forward, records
    check_batch(records[len(forward):], original)
    print('PASS: batch rename and undo')
    result['status'] = 'passed'


try:
    case = output / 'case'
    case.mkdir(mode=0o700)
    private = {}
    for name in ('home', 'run', 'config', 'data', 'state', 'cache'):
        private[name] = case / name
        private[name].mkdir(mode=0o700)
    home = private['home']
    (case / 'batch-fixture').write_text('owned batch rename acceptance fixture\n')
    names = () if a.flow in ('folders', 'branch') else ('a.txt', 'b.txt', 'c.txt')
    if a.flow == 'selection':
        names = ('file3.txt', 'file10.txt', 'file2.txt')
    for name in names:
        payload = name.encode() + b'\x00\xff'
        if a.flow == 's3' and name == 'a.txt':
            payload = b'A' * (8 * 1024 * 1024) + b'B' * (8 * 1024 * 1024) + b'ending'
        (home / name).write_bytes(payload)
    if names:
        (home / '.hidden').symlink_to('missing-destination')
    before = inventory(home)
    renamed = {f'doc-{i:02}.txt'.encode(): before[name.encode()] for i, name in enumerate(names, 1)}
    if a.range:
        renamed = {f'{name[0]}-{i:03}.txt'.encode(): before[name.encode()] for i, name in enumerate(names, 1)}
    if names:
        renamed[b'.hidden'] = before[b'.hidden']
    if a.range:
        base['HICS_FM_TEST_RANGE'] = '1'
    journal = private['state'] / 'hics-fm/undo.jsonl'
    env = base | {'HICS_FM_TEST_FLOW': a.flow, 'HICS_FM_TEST_BATCH_KEY_UNDO': str(int(a.key_undo)), 'HOME': str(home), 'XDG_CONFIG_HOME': str(private['config']),
        'XDG_DATA_HOME': str(private['data']), 'XDG_STATE_HOME': str(private['state']),
        'XDG_CACHE_HOME': str(private['cache']), 'XDG_RUNTIME_DIR': str(private['run']), 'TMPDIR': str(scratch),
        # Keep the driver cache outside the tree compared by the raw-byte oracle.
        'CUDA_CACHE_PATH': str(private['cache']),
        'DBUS_SESSION_BUS_ADDRESS': 'unix:path=' + str(case / 'absent-session-bus'),
        'DBUS_SYSTEM_BUS_ADDRESS': 'unix:path=' + str(case / 'absent-system-bus'),
        'QT_QPA_PLATFORM': 'offscreen', 'QT_QUICK_BACKEND': 'software', 'QT_FORCE_STDERR_LOGGING': '1',
        'LANGUAGE': a.locale, 'LANG': a.locale + '_RU.UTF-8' if a.locale == 'ru' else 'en_US.UTF-8',
        'LC_ALL': 'ru_RU.UTF-8' if a.locale == 'ru' else 'en_US.UTF-8', 'HICS_FM_UI_LANGUAGE': a.locale, 'HICS_FM_SMOKE_BATCH_RENAME': '1',
        'HICS_FM_EXPECTED_ROWS': '3', 'HICS_FM_SMOKE_OUTPUT': str(case / 'frame')}
    if a.flow in ('sftp', 'dav', 's3'):
        env['HICS_FM_NET_TRACE'] = '1'
    if a.reduced_motion:
        env['HICS_FM_REDUCED_MOTION'] = '1'
    if a.flow == 's3':
        from s3_fixture import exercise
        exercise(env, binary, case)
        final = inventory(home)
        fixture_check(final.pop(b'test.txt')[-1] == b'hello\n' and final == before)
        result['status'] = 'passed'
        check_history(journal, {'upload', 'download'})
        print('PASS: S3 paging, prefix, preview and download')
    elif a.flow == 'recent':
        xbel = private['data'] / 'recently-used.xbel'
        # Down moves from the initially highlighted first row to the second.
        # Missing must be second so Enter cannot silently pick the first.
        data = (f'<xbel><bookmark href="{(home / "b.txt").as_uri()}" modified="2026-11-02T00:00:00Z"/>'
                f'<bookmark href="{(home / "missing.txt").as_uri()}" modified="2026-11-01T00:00:00Z"/>'
                '<bookmark href="file:///unfinished">').encode()
        xbel.write_bytes(data)
        run = subprocess.run([binary, '--smoke-test'], env=env, capture_output=True, timeout=35, check=False)
        transcript = run.stdout + run.stderr
        assert run.returncode == 0 and b'PASS: recent reveal' in transcript, transcript[-1600:]
        assert b'incomplete XBEL' in transcript and b'hics-fm-qml:' not in transcript, transcript[-1600:]
        fixture_check(inventory(home) == before and xbel.read_bytes() == data)
        result['status'] = 'passed'
        print('PASS: partial XBEL, missing target, reveal')
    elif a.flow == 'nfs':
        run = subprocess.run([binary, '--smoke-test'], env=env, capture_output=True, timeout=35, check=False)
        transcript = run.stdout + run.stderr
        assert run.returncode == 0 and b'PASS: NFS mount plan' in transcript, transcript[-900:]
        assert b'hics-fm-qml:' not in transcript and inventory(home) == before, transcript[-900:]
        result['status'] = 'passed'
        print('PASS: NFS mount plan')
    elif a.flow == 'sftp' and 'HICS_GVFS_GUI_CASE' in env:
        from gvfs_fixture import exercise
        exercise(env, binary, private, case)
        result['status'] = 'passed'
        print('PASS: GVfs challenge and mount')
    elif a.flow == 'sftp':
        run = subprocess.run([binary, '--smoke-test'], env=env, capture_output=True, timeout=35, check=False)
        transcript = run.stdout + run.stderr
        fixture_check(env['HICS_SFTP_PASSWORD'].encode(), 'not in', transcript)
        leaving = 'HICS_SFTP_LEAVE' in env
        marker = b'PASS: SFTP leave' if leaving else b'PASS: SFTP trust and quota'
        assert run.returncode == 0 and marker in transcript, transcript[-900:]
        fixture_check(b'hics-fm-qml:' not in transcript and inventory(home) == before)
        if not leaving:
            verify_network_picker(transcript, case)
        from net_metrics import check_leave, check_runtime, within_latency_budget
        profile = env.get("HICS_BENCH_PROFILE")
        if profile in ("lan", "wan"):
            frame, = [int(line.split(b"=")[1]) for line in transcript.splitlines()
                      if line.startswith(b"SFTP_FIRST_FRAME_US=")]
            print(f"{profile}: first busy frame after SFTP confirmation {frame} us")
            fixture_check(within_latency_budget("first_frame", profile, frame))
        if leaving:
            check_leave(transcript, case, 'sftp')
        else:
            check_runtime(transcript, case, 'sftp')
        trusted = private['data'] / 'hics-files/known_hosts'
        expect_equal(trusted.stat().st_mode & 0o077, 0, case=a.output.name)
        fixture_check(env['HICS_SFTP_PUBLIC'], 'in', trusted.read_text())
        result['status'] = 'passed'
        print(marker.decode())
    elif a.flow in ('gvfs-ftp', 'gvfs-ftps', 'gvfs-ftpis'):
        from protocol_fixture import exercise
        exercise(env, binary, case, a.flow)
        fixture_check(inventory(home) == before)
        result['status'] = 'passed'
        print('PASS: GVfs ' + a.flow.removeprefix('gvfs-').upper() + ' picker')
    elif a.flow in ('ftp', 'ftps', 'smb'):
        from protocol_fixture import exercise
        exercise(env, binary, case, a.flow)
        expect_equal((home / 'test.txt').read_bytes(), b'hello\n', case=a.output.name)
        final = inventory(home)
        expect_equal(final.pop(b'test.txt')[-1], b'hello\n', case=a.output.name)
        expect_equal(final, before, case=a.output.name)
        result['status'] = 'passed'
        required = {'upload', 'download'}
        if a.flow == 'smb':
            required.update({'replace', 'delete', 'folder'})
        check_history(journal, required)
        print('PASS: protocol transfer', a.flow)
    elif a.flow == 'dav':
        from dav_fixture import exercise
        exercise(env, binary, case)
        count = check_history(journal, {'upload', 'download', 'folder', 'copy', 'replace', 'delete'})
        print('PASS storage receipts:', count)
        expect_equal(inventory(home), before, case=a.output.name)
        result['status'] = 'passed'
        print('PASS: loopback HTTPS DAV authentication, navigation, preview and disconnect')
    elif a.flow == 'storage':
        from storage_fixture import run_storage
        (home / 'Volume').mkdir()
        (home / 'Volume/test.txt').write_bytes(b'fixture')
        before = inventory(home)
        run_storage(env, binary, case)
        expect_equal(inventory(home), before, case=a.output.name)
        result['status'] = 'passed'
        print('PASS: private storage lifecycle')
    elif a.flow == 'selection':
        failures = []
        for secondary, number in ((side, mode) for side in (0, 1) for mode in range(1, 6)):
            env["HICS_SELECTION_SECONDARY"] = str(secondary)
            env["HICS_FM_SMOKE_OUTPUT"] = str(case / f"pane-{secondary}")
            env['HICS_SELECTION_MODE'] = str(number)
            run = subprocess.run([binary, '--smoke-test'], env=env, capture_output=True, timeout=38, check=False)
            transcript = run.stdout + run.stderr
            (case / f'pane-{secondary}-mode-{number}.log').write_bytes(transcript)
            if run.returncode or b'PASS: selection mode' not in transcript or b'hics-fm-qml:' in transcript:
                failures.append((secondary, number, transcript[-650:]))
            fixture_check(inventory(home) == before and (not journal.exists() or not journal.read_bytes()))
        assert not failures, failures
        result['status'] = 'passed'
        print('PASS: five modes in both panes, Shift+Down, modifiers, selection, Shift+F10 and Escape')
    elif a.flow in ('presets', 'validation'):
        def verify_dialog(session, directory, marker):
            run = subprocess.run([binary, '--smoke-test'], env=session, capture_output=True, timeout=40, check=False)
            log = run.stdout + run.stderr
            (directory / 'app.log').write_bytes(log)
            assert run.returncode == 0 and marker in log and b'hics-fm-qml:' not in log, log[-1600:]
            history = directory / 'state/hics-fm/undo.jsonl'
            fixture_check(not history.exists() or not history.read_bytes())

        if a.flow == 'validation':
            verify_dialog(env, case, b'PASS: validation and cancellation')
        else:
            env['HICS_BATCH_LOCALE'] = 'ru_RU' if a.locale == 'ru' else 'en_US'
            verify_dialog(env, case, b'PASS: portable preset')
            config = (private['config'] / 'hics-fm/config.toml').read_bytes()
            saved = tomllib.loads(config.decode())['ops']['rename_presets']
            fixture_check(len(saved) == 1 and saved[0]['name'] == 'Portable')
            expect_equal(saved[0]['spec']['pattern'], 'portable-{nn}', case=a.output.name)
            expect_equal(saved[0]['spec']['locale'], env['HICS_BATCH_LOCALE'], case=a.output.name)
            fixture_check(os.fsencode(home), 'not in', config)
            other = output / 'imported'
            other.mkdir(mode=0o700)
            (other / 'batch-fixture').touch()
            second = env.copy()
            for var, child in [('HOME', 'home'), ('XDG_CONFIG_HOME', 'config'), ('XDG_CACHE_HOME', 'cache'),
                               ('XDG_DATA_HOME', 'data'), ('XDG_STATE_HOME', 'state'), ('XDG_RUNTIME_DIR', 'run')]:
                (other / child).mkdir(mode=0o700)
                second[var] = str(other / child)
            (other / 'config/hics-fm').mkdir(mode=0o700)
            (other / 'config/hics-fm/config.toml').write_bytes(config)
            for name in ('first.txt', 'second.txt', 'third.txt'):
                (other / 'home' / name).write_text('untouched')
            snapshot = inventory(other / 'home')
            lang = 'en' if a.locale == 'ru' else 'ru'
            locale_name = 'en_US.UTF-8' if lang == 'en' else 'ru_RU.UTF-8'
            second.update(HICS_BATCH_IMPORT='1', HICS_FM_SMOKE_OUTPUT=str(other / 'frame'),
                          HICS_FM_UI_LANGUAGE=lang, LANGUAGE=lang, LANG=locale_name, LC_ALL=locale_name)
            verify_dialog(second, other, b'PASS: portable preset')
            expect_equal(inventory(other / 'home'), snapshot, case=a.output.name)
        expect_equal(inventory(home), before, case=a.output.name)
        print('PASS:', a.flow)
        result['status'] = 'passed'
    elif a.flow == 'limit':
        folder = home / 'many'
        folder.mkdir()
        for number in range(10001):
            (folder / f'{number:05}-keep.txt').touch()
        config = private['config'] / 'hics-fm'
        config.mkdir(exist_ok=True)
        (config / 'config.toml').write_text('version = 1\n[search.index]\nenabled = false\n')
        before = inventory(home)
        run = subprocess.run([binary, '--smoke-test'], env=env, capture_output=True, timeout=45, check=False)
        transcript = run.stdout + run.stderr
        assert run.returncode == 0 and b'PASS: search limit' in transcript, transcript[-1600:]
        assert b'hics-fm-qml:' not in transcript and inventory(home) == before, transcript[-1600:]
        result['status'] = 'passed'
        print('PASS: 10001 matches, 10000 displayed, visible limit warning')
    elif a.flow == 'denied':
        for number in range(10):
            folder = home / str(number)
            folder.mkdir()
            (folder / 'keep.txt').write_bytes(b'preserve')
        before = inventory(home)
        blocked = home / '3'
        original_mode = blocked.stat().st_mode & 0o777
        blocked.chmod(0)
        try:
            fixture_check(not os.access(blocked, os.R_OK), invariant='requires an unprivileged user')
            run = subprocess.run([binary, '--smoke-test'], env=env, capture_output=True, timeout=35, check=False)
        finally:
            blocked.chmod(original_mode)
        transcript = run.stdout + run.stderr
        assert run.returncode == 0 and b'PASS: partial search with access notice' in transcript, transcript[-1800:]
        assert b'hics-fm-qml:' not in transcript and inventory(home) == before, transcript[-1600:]
        result['status'] = 'passed'
        print('PASS: nine results and one access notice')
        broken = case / "blocked-cache"
        broken.mkdir()
        (broken / "hics-fm").write_bytes(b"foreign")
        probe = dict(env, XDG_CACHE_HOME=str(broken), HICS_SEARCH_BROKEN_CACHE="1",
                     HICS_FM_SMOKE_OUTPUT=str(case / "blocked"))
        fallback = subprocess.run([binary, "--smoke-test"], env=probe, capture_output=True, timeout=35)
        assert fallback.returncode == 0 and b"PASS: visible search fallback" in fallback.stderr, fallback.stderr[-1600:]
        fixture_check((broken / "hics-fm").read_bytes() == b"foreign" and inventory(home) == before)
        print("PASS: unreadable index, live walk and warning")
    elif a.flow == 'branch':
        folder = home / "Docs" / "Nested"
        folder.mkdir(parents=True)
        (folder / "note.txt").write_bytes(b"deep")
        (home / "note.txt").write_bytes(b"root")
        before = inventory(home)
        run = subprocess.run([binary, '--smoke-test'], env=env, capture_output=True, timeout=35, check=False)
        transcript = run.stdout + run.stderr
        assert run.returncode == 0 and b'PASS: branch listing' in transcript, transcript[-1800:]
        assert b'hics-fm-qml:' not in transcript and inventory(home) == before, transcript[-1800:]
        result['status'] = 'passed'
        print('PASS: branch listing, depth and reveal')
    elif a.flow == 'search':
        (home / "Docs").mkdir()
        (home / "Docs/Квартальный.txt").write_bytes(b"preserve")
        (home / "Docs/Е\u0308Ж-Straße.txt").write_bytes(b"unicode")
        with open(os.fsencode(home / "Docs") + b"/\xff.txt", "xb") as raw:
            raw.write(b"raw")
        (home / "private").mkdir()
        (home / "private/.hics-noindex").touch()
        (home / "private/Квартальный.txt").write_bytes(b"excluded")
        before = inventory(home)
        run = subprocess.run([str(binary), '--smoke-test'], env=env, capture_output=True, timeout=42, check=False)
        (case / 'search.log').write_bytes(run.stderr)
        assert run.returncode == 0 and b'PASS: search and reveal' in run.stderr, run.stderr[-2500:]
        assert b'hics-fm-qml:' not in run.stderr and inventory(home) == before, run.stderr
        expect_equal((private['cache'] / 'hics-fm/index').stat().st_mode & 0o777, 0o700, case=a.output.name)
        if a.search_cold_only:
            print('PASS: search and reveal (cold search/index session)')
            raise SystemExit(0)
        cache = private['cache'] / 'hics-fm/index'
        for slot in ('catalog-v3', 'text-v3'):
            fixture_check((cache / slot / 'meta.json').is_file())
            fixture_check(all(f.stat().st_mode & 0o077 == 0 for f in (cache / slot).iterdir()))
            (cache / slot / "state.db").write_bytes(b"fixture")
            (cache / slot / "incomplete.tmp").write_bytes(b"fixture")
        # The cold pass navigated into Docs and persisted that view location.
        # The reopen scenario checks reuse of the home catalog, so start warm at home.
        views = private['config'] / 'hics-fm/views.json'
        if views.exists():
            views.unlink()
        env.update(HICS_SEARCH_REOPEN='1', HICS_FM_SEARCH_PROVIDER='nautilus', HICS_FM_SMOKE_OUTPUT=str(case / 'warm'))
        warm = subprocess.run([str(binary), '--smoke-test'], env=env, capture_output=True, timeout=42, check=False)
        (case / 'warm.log').write_bytes(warm.stderr)
        assert warm.returncode == 0 and b'PASS: search and reveal' in warm.stderr, warm.stderr[-2500:]
        assert b'hics-fm-qml:' not in warm.stderr and inventory(home) == before, warm.stderr
        fixture_check(b'PASS index usage by root' in warm.stderr, invariant='index usage was not displayed')
        fixture_check((case/'warm.usage.png').stat().st_size>0, invariant='missing index settings capture')
        fixture_check(not list(cache.iterdir()), invariant='delete index left files behind')
        print('PASS: name and content search, two processes, reveal, exclusion and deletion')
        result['status'] = 'passed'
    elif a.flow == 'empty':
        (home / '.only-hidden').mkdir()
        (home / '.only-hidden/.item').write_bytes(b'hidden')
        (home / '.vacant').mkdir()
        denied = home / '.denied'
        denied.mkdir()
        original = inventory(home)
        prefix = disk_path(a.weston_prefix)
        modules = list((prefix / "lib").glob("libweston-*/*.so")) + list((prefix / "lib/weston").glob("*.so"))
        env.update(WESTON_MODULE_MAP=";".join(m.name+"="+str(m) for m in modules),
                   QT_QPA_PLATFORM="wayland", QT_QPA_PLATFORMTHEME="", WAYLAND_DISPLAY="private-empty",
                   QT_WAYLAND_DISABLE_WINDOWDECORATION="1", LD_LIBRARY_PATH=str(prefix/"lib")+":"+str(prefix/"lib/weston"))
        # HOME alone does not isolate Trash: discover_all also scans mounted volumes.
        # Mask removable mount trees only for this process. Leave device nodes usable
        # for the Wayland client and keep all fixture writes on the private disk path.
        blank = case / "empty-mounts"
        blank.mkdir(mode=0o700)
        launch = ["bwrap", "--dev-bind", "/", "/"]
        for mount in ("/mnt", "/media", "/run/media"):
            path = Path(mount)
            if path.is_dir() and not path.is_symlink():
                launch.extend(["--ro-bind", str(blank), mount])
        launch.extend(["--", str(binary), "--smoke-test"])
        launcher = case / 'launch.py'
        result_file = case / 'exit'
        launcher.write_text("import pathlib, subprocess\n"
            + "run = subprocess.run(" + repr(launch) + ")\n"
            + "pathlib.Path(" + repr(str(result_file)) + ").write_text(str(run.returncode))\n")
        denied.chmod(0)
        try:
            with (case / "empty.log").open("w") as log:
                proc = subprocess.Popen([str(prefix/"bin/weston"), "--backend=headless", "--renderer=pixman",
                    "--fake-seat", "--shell=kiosk-shell.so", "--width=1100", "--height=760",
                    "--idle-time=0", "--no-config", "--socket=private-empty", "--", sys.executable, str(launcher)],
                    env=env, stdout=log, stderr=subprocess.STDOUT, start_new_session=True)
                try:
                    status = proc.wait(timeout=42)
                finally:
                    if proc.poll() is None:
                        os.killpg(proc.pid, signal.SIGKILL)
                        proc.wait()
        finally:
            denied.chmod(0o700)
        log = (case / "empty.log").read_text(errors="replace")
        assert status == 0 and result_file.exists() and result_file.read_text() == "0" and 'PASS: empty actions' in log, log[-1400:]
        actual = inventory(home)
        copied = actual.pop(b'.vacant/a.txt')
        fixture_check(copied[3] == original[b'a.txt'][3] and copied[2] != original[b'a.txt'][2])
        assert 'hics-fm-qml:' not in log and actual == original, log
        print('PASS: filter, parent, hidden, paste availability and trash')
        result['status'] = 'passed'
    elif a.flow == 'folders':
        for flow in ('folders', 'restart'):
            env['HICS_FM_TEST_FLOW'] = flow
            run = subprocess.run([str(binary), '--smoke-test'], env=env, capture_output=True, timeout=42, check=False)
            (case / (flow + '.log')).write_bytes(run.stderr)
            assert run.returncode == 0 and b'PASS: folder state' in run.stderr, run.stderr[-2500:]
            assert b'hics-fm-qml:' not in run.stderr, run.stderr
            fixture_check(list(home.iterdir()) == [home / 'Child'] and (home / 'Child').is_dir())
            fixture_check(not list((home / 'Child').iterdir()))
            views = json.loads((private['config'] / 'hics-fm/views.json').read_text())['views']
            for path, pixels in ((home, 48), (home / 'Child', 24)):
                assert views[path.as_uri()]['zoom'] == pixels, views
        print('PASS: folder creation, split sync, inheritance, per-folder zoom after restart')
        result['status'] = 'passed'
    else:
        run_batch()
except BaseException as error:
    result['status'] = 'failed'
    result['error'] = {'type': type(error).__name__, 'message': str(error)}
    raise
finally:
    (output / 'result.json').write_text(json.dumps(result, indent=2) + '\n')
