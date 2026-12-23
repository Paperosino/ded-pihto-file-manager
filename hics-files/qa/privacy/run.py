"""Private real GUI profile, local crash viewer, no outbound connections."""
import json
import os
from pathlib import Path
import re
import shlex
import signal
import tomllib
import subprocess as sp
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "scripts"))
from network_oracle import TRACE, hits

binary = Path(sys.argv[1]).resolve()
base = Path(sys.argv[2]).resolve()
os.umask(0o077)
base.mkdir()
if os.geteuid() == 0:
    raise SystemExit("unprivileged test required")
checker = 'ci/check-artifacts.sh'
bad = base/'negative'
for sample in (b'smb://guest:fixture-secret-check@example.invalid/', b'Authorization: Bearer abcdef',
               b'X-API-Key: secret123', b'"refresh_token":"token123"', b'id_token=token123',
               b'eyJhbGciOiJub25lIn0.eyJ0ZXN0IjoxfQ.exampleOnly',
               b'-----BEGIN ENCRYPTED PRIVATE KEY-----', b'-----BEGIN DSA PRIVATE KEY-----',
               b'Proxy-Authorization: Digest username=test', b'Authorization: Token fake',
               b'private_token=example', b'aws_secret_access_key=example',
               b'api-token=example', b'session_token=example', b'passwd=example',
               b'password=abcd', b'access_token=abcd', b'-----BEGIN PRIVATE KEY-----'):
    bad.write_bytes(b' ' * 65531 + sample)
    result = sp.run([checker, bad], capture_output=True)
    if result.returncode != 1 or sample in result.stdout + result.stderr:
        raise SystemExit('secret guard failed')
bad.unlink()
bad.symlink_to(binary)
if sp.run([checker,bad], capture_output=True).returncode != 1:
    raise SystemExit('link followed during artifact scan')
bad.unlink()
real = base/'real'
real.mkdir()
file = real/'regular'
file.write_text('safe')
bad.symlink_to(real, target_is_directory=True)
fifo = real/'pipe'
os.mkfifo(fifo)
for suspect in (bad/'regular', real, fifo, real/'..'/'real'/'regular'):
    attempt = sp.run([checker,suspect], capture_output=True, timeout=5)
    if attempt.returncode != 1 or attempt.stdout or os.fsencode(suspect) in attempt.stderr:
        raise SystemExit("unsafe diagnostic input accepted or disclosed")
fifo.unlink()
bad.unlink()
sp.run([checker,real],check=True)
print("PASS artifact ancestor, special file and traversal guards",flush=True)
print('PASS blocked synthetic credentials without echo',flush=True)
env = dict(PATH='/usr/bin',HOME=str(base),XDG_STATE_HOME=str(base/'state'),TMPDIR=str(base))
report = base/'state/hics-fm/crashes/last-panic.json'
def refuse(args, profile):
    result = sp.run([binary, '--show-crash-report', *args], env=profile, capture_output=True, timeout=5)
    if not result.returncode or result.stdout or b'fixture-secret-check' in result.stderr:
        raise SystemExit('unsafe report disclosed')

for mode in ([], ['--native'], ['--native','extra'], ['--invalid']):
    refuse(mode,env)
    if (base/'state').exists():
        raise SystemExit("viewing a missing report created state")
print("PASS read-only missing and invalid report commands",flush=True)
report.parent.mkdir(parents=True)
record = dict(schema=1,version='0.1.0',site_hash=21,uptime_s=17)
report.write_text(json.dumps(record))
cmd = [binary,'--show-crash-report']
if json.loads(sp.check_output(cmd,env=env)) != record:
    raise SystemExit('report preview mismatch')
link = base/'linked'
link.symlink_to(base/'state', target_is_directory=True)
refuse([],dict(env,XDG_STATE_HOME=str(link)))
link.unlink()
alias = report.with_suffix('.hardlink')
os.link(report,alias)
refuse([],env)
alias.unlink()
report.chmod(0o644)
refuse([],env)
report.chmod(0o600)
if json.loads(report.read_bytes()) != record:
    raise SystemExit("report changed on rejected preview")
for version_value in ('1.2.3.4', '...', '1..3', '1.2.99999999999999999'):
    report.write_text(json.dumps(dict(record,version=version_value)))
    refuse([],env)
report.unlink()
os.mkfifo(report)
refuse([],env)
report.unlink()
print("PASS private report ancestors, permissions, hard link, version and FIFO",flush=True)
report.write_text(json.dumps(dict(record,path='fixture-secret-check')))
reject = sp.run(cmd,env=env,capture_output=True)
if not reject.returncode or reject.stdout or b'fixture-secret-check' in reject.stderr:
    raise SystemExit('malformed report exposed')
report.unlink()
sp.run([checker,base],check=True)
print('PASS local report exact schema and rejection',flush=True)
# Invalid QPA triggers a real Qt abort before the event loop, in an isolated profile.
config = base/'config/hics-fm'
config.mkdir(parents=True)
(config/'config.toml').write_text("version = 1\n[telemetry]\nenabled = false\n")
failed = sp.run([binary, "--smoke-test"], capture_output=True, timeout=30,
                env=dict(env, XDG_CONFIG_HOME=str(config.parent), XDG_RUNTIME_DIR=str(base),
                         QT_FORCE_STDERR_LOGGING="1", QT_QPA_PLATFORM="hics-missing-crash-probe"))
if failed.returncode != -signal.SIGABRT or b"hics-missing-crash-probe" not in failed.stderr:
    raise SystemExit(f'expected Qt abort, got {failed.returncode}')
native = report.with_name('last-native.json')
version = tomllib.loads(Path('Cargo.toml').read_text())['workspace']['package']['version']
if native.stat().st_mode & 0o777 != 0o600 or json.loads(native.read_bytes()) != {
        "schema": 1, "version": version, "signal": "SIGABRT"}:
    raise SystemExit("invalid native report")
print("PASS private Qt abort report with telemetry disabled", flush=True)
original = native.read_bytes()
if json.loads(sp.check_output([*cmd,'--native'],env=env)) != json.loads(original):
    raise SystemExit("native preview differs")
for forged in (dict(signal="fixture-secret-check"),dict(extra="fixture-secret-check"),
               dict(schema=2),dict(version="1.2.3.4")):
    native.write_text(json.dumps(json.loads(original) | forged))
    refuse(['--native'],env)
native.write_bytes(original + b' '*513)
refuse(['--native'],env)
native.write_bytes(original)
print("PASS exact native preview and rejected forged fields",flush=True)
# Positive controls keep the observer honest even on AF_UNIX-only desktops.
ip = re.compile(rb'sin6?_family=AF_INET6?')
if not all(ip.search(s) for s in (b'{sin_family=AF_INET,',b'{sin6_family=AF_INET6,')):
    raise SystemExit('IP observer failed its controls')
for mode in ('default','disabled','untrusted-config'):
    trace = base/(mode+'.trace')
    wrapper = base/(mode+'.sh')
    config = '' if mode=='default' else """
mkdir -p "$XDG_CONFIG_HOME/hics-fm"
printf 'version = 1\\n[telemetry]\\nenabled = false\\n' > "$XDG_CONFIG_HOME/hics-fm/config.toml"
"""
    if mode=='untrusted-config':
        config = config.replace('enabled = false', 'enabled = true')
    wrapper.write_text('#!/bin/sh\nset -eu\n'+config+'exec '+shlex.join(TRACE)+' -o '+
                       shlex.quote(str(trace))+' '+shlex.quote(str(binary))+' "$@"\n')
    wrapper.chmod(0o700)
    sp.run([sys.executable,'-B','scripts/gui-smoke.py','--binary',wrapper,'--output',base/(mode+'.png')],
           env=dict(os.environ,HICS_FM_SMOKE_VIEWS='1'),check=True,timeout=60)
    data = trace.read_bytes()
    if b'connect(' not in data or hits(trace) or ip.search(data):
        raise SystemExit('missing evidence or IP connection attempt')
    trace.unlink()
    print('PASS no IP destinations '+mode,flush=True)
