"""Private real GUI profile, local crash viewer, no outbound connections."""
import json
import os
from pathlib import Path
import re
import shlex
import subprocess as sp
import sys

binary = Path(sys.argv[1]).resolve()
base = Path(sys.argv[2]).resolve()
os.umask(0o077)
base.mkdir()
if os.geteuid() == 0:
    raise SystemExit("unprivileged test required")
checker = 'ci/check-artifacts.sh'
bad = base/'negative'
for sample in (b'smb://guest:fixture-secret-check@example.invalid/', b'Authorization: Bearer abcdef',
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
print('PASS blocked synthetic credentials without echo',flush=True)
env = dict(PATH='/usr/bin',HOME=str(base),XDG_STATE_HOME=str(base/'state'),TMPDIR=str(base))
report = base/'state/hics-fm/crashes/last-panic.json'
report.parent.mkdir(parents=True)
record = dict(schema=1,version='0.1.0',site_hash=21,uptime_s=17)
report.write_text(json.dumps(record))
cmd = [binary,'--show-crash-report']
if json.loads(sp.check_output(cmd,env=env)) != record:
    raise SystemExit('report preview mismatch')
report.write_text(json.dumps(dict(record,path='fixture-secret-check')))
reject = sp.run(cmd,env=env,capture_output=True)
if not reject.returncode or reject.stdout or b'fixture-secret-check' in reject.stderr:
    raise SystemExit('malformed report exposed')
report.unlink()
sp.run([checker,base],check=True)
print('PASS local report exact schema and rejection',flush=True)
# Positive controls keep the observer honest even on AF_UNIX-only desktops.
ip = re.compile(rb'sin6?_family=AF_INET6?')
if not all(ip.search(s) for s in (b'{sin_family=AF_INET,',b'{sin6_family=AF_INET6,')):
    raise SystemExit('IP observer failed its controls')
for mode in ('default','disabled'):
    trace = base/(mode+'.trace')
    wrapper = base/(mode+'.sh')
    config = '' if mode=='default' else """
mkdir -p "$XDG_CONFIG_HOME/hics-fm"
printf 'version = 1\\n[telemetry]\\nenabled = false\\n' > "$XDG_CONFIG_HOME/hics-fm/config.toml"
"""
    wrapper.write_text('#!/bin/sh\nset -eu\n'+config+'exec strace -f -qq -s 0 -e trace=connect,sendto,sendmsg,sendmmsg -o '+
                       shlex.quote(str(trace))+' '+shlex.quote(str(binary))+' "$@"\n')
    wrapper.chmod(0o700)
    sp.run([sys.executable,'-B','scripts/gui-smoke.py','--binary',wrapper,'--output',base/(mode+'.png')],
           env=dict(os.environ,HICS_FM_SMOKE_VIEWS='1'),check=True,timeout=60)
    data = trace.read_bytes()
    if b'connect(' not in data or ip.search(data):
        raise SystemExit('missing evidence or IP connection attempt')
    trace.unlink()
    print('PASS no IP destinations '+mode,flush=True)
