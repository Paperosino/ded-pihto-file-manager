#!/usr/bin/env python3
"""Run the real 512-file copy pause/finalize/cancel or pure cadence probe."""
import argparse, os, subprocess, sys
from pathlib import Path
root = Path(__file__).resolve().parents[1]
p = argparse.ArgumentParser()
p.add_argument('--binary', type=Path, required=True)
p.add_argument('--output', type=Path, required=True)
p.add_argument('--mode', choices=('pause','cancel','progress'), required=True)
a = p.parse_args()
env = dict(os.environ, DPFM_SMOKE_COPY_JOB='1', DPFM_SMOKE_COPY_BACKGROUND='1',
           DPFM_SMOKE_COPY_LONG='1', DPFM_UI_LANGUAGE='en')
if a.mode == 'pause': env['DPFM_TEST_COPY_PAUSE'] = '1'
elif a.mode == 'cancel': env['DPFM_TEST_COPY_CANCEL'] = '1'
else: env['DPFM_TEST_COPY_PROGRESS_ONLY'] = '1'
r = subprocess.run([sys.executable, '-B', str(root/'scripts/gui-smoke.py'),
                    '--binary', str(a.binary), '--output', str(a.output)],
                   env=env, cwd=root)
raise SystemExit(r.returncode)
