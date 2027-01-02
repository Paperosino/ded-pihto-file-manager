"""Run the release million-file benchmark on a private disk-backed test tree."""
import os
import resource
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

base = Path(os.environ.get('HICS_MILLION_ROOT', '/var/tmp/dpfm')).resolve(strict=True)
if not base.is_relative_to('/var/tmp/dpfm'):
    sys.exit('private directory under /var/tmp/dpfm required')
if subprocess.check_output(['findmnt', '-n', '-o', 'FSTYPE', '-T', base], text=True).strip() in ('tmpfs', 'ramfs', ''):
    sys.exit('disk-backed benchmark directory required')
if shutil.disk_usage(base).free < 30 * 2**30:
    sys.exit('insufficient disk reserve')
binary = Path(os.environ['CARGO_TARGET_DIR']) / 'release/examples/million'
with tempfile.TemporaryDirectory(dir=base, prefix='million-') as tmp:
    root = Path(tmp)
    home = root / 'home'
    home.mkdir(mode=0o700)
    (home / '.million-fixture').touch()
    env = dict(os.environ, HOME=str(home), XDG_CACHE_HOME=str(root / 'cache'),
               XDG_CONFIG_HOME=str(root / 'config'), XDG_DATA_HOME=str(root / 'data'))
    for phase in ('build', 'read'):
        subprocess.run([binary, phase], env=env, timeout=1800, check=True)
        print('max_child_rss_kib_through', phase, resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss, flush=True)
        if phase == 'build':
            print('cache_bytes', sum(f.stat().st_size for f in (root / 'cache').rglob('*') if f.is_file()), flush=True)
