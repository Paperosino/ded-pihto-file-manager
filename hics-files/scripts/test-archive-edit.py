"""Black-box archive transactions. Independent ZIP decoder, TAR, syscall trace and private mounts."""
import io
import os
from pathlib import Path
import signal
import struct
import sys
import subprocess as sp
import tarfile
import tempfile
import time
import zipfile

from fixture_checks import fixture_check as check

def build(package, name, *options):
    import json
    result = sp.run(['cargo','build','--locked','--offline','-p',package,*options,
                     '--message-format=json'],capture_output=True,check=True)
    artifact, = [r['executable'] for r in map(json.loads,result.stdout.splitlines())
                 if r.get('executable') and r['target']['name']==name]
    return artifact

def run(*args, ok=True, trace=False):
    cmd = [cli,*args]
    if trace:
        cmd=['strace','-f','-qq','-o',root/'calls','-e','trace=linkat,renameat2',*cmd]
    p=sp.run(cmd, capture_output=True, timeout=60, stdin=sp.DEVNULL, env=env,umask=0o077)
    if (p.returncode==0)!=ok:
        raise RuntimeError(f"archive probe {args[0]} unexpected status {p.returncode}")
    return p.stdout+p.stderr

def raw(path,name):
    with zipfile.ZipFile(path) as z, path.open('rb') as f:
        entry=z.getinfo(name)
        f.seek(entry.header_offset+26)
        a,b=struct.unpack('<HH',f.read(4))
        f.seek(a+b,1)
        return f.read(entry.compress_size)

def interrupt(cmd,target,threshold):
    part=Path(str(target)+'.part')
    p=sp.Popen([cli,'archive',*cmd],env=env,stdin=sp.DEVNULL,stdout=sp.PIPE,stderr=sp.PIPE)
    try:
        until=time.monotonic()+30
        while p.poll() is None and time.monotonic()<until:
            if part.exists() and part.stat().st_size>=threshold:
                p.send_signal(signal.SIGINT)
                break
            try:
                p.wait(timeout=.002)
            except sp.TimeoutExpired:
                continue
        _,err=p.communicate(timeout=20)
        check(p.returncode==3 and not part.exists() and b'cancel' in err.lower())
    finally:
        if p.poll() is None:
            p.kill()
            p.wait()

def formats():
    empty=root/'empty'
    empty.mkdir()
    a=root/'alpha'
    a.write_bytes(bytes(range(251))*160)
    b=root/'beta'
    b.write_bytes(b'changed')
    run('archive','create',root/'self.tar',root/'self.tar.part',ok=False)
    check(not (root/'self.tar').exists() and not (root/'self.tar.part').exists())
    for ext in ('tar','zip'):
        path=root/('new.'+ext)
        run('archive','create',path,empty,a)
        before=path.read_bytes()
        run('archive','create',path,b,ok=False)
        check(path.read_bytes()==before)
        dst=root/('output-'+ext)
        run('--op','extract',path,dst,'--json')
        check((dst/'empty').is_dir() and not list((dst/'empty').iterdir()))
        check((dst/'alpha').read_bytes()==a.read_bytes())
        run('archive','add',path,b)
    print('PASS empty directory roundtrip')
    tar=root/'new.tar'
    with tarfile.open(tar) as archive:
        check(archive.extractfile('beta').read()==b.read_bytes())
    for bad in [tar.read_bytes()[:-512],tar.read_bytes()[:-1024],tar.read_bytes()+b'x']:
        damaged=root/'bad.tar'
        damaged.write_bytes(bad)
        run('archive','add',damaged,root/'extra',ok=False)
        check(damaged.read_bytes()==bad and not (root/'bad.tar.part').exists())
    print('PASS tar closure')
    path=root/'new.zip'
    # Rewriting a surviving member must not silently strip its metadata.
    for field in ("extra", "comment"):
        rich = root / (field + ".zip")
        with zipfile.ZipFile(rich, "w") as archive:
            keep = zipfile.ZipInfo("keep")
            setattr(keep, field, b"\xfe\xca\x03\x00abc")
            archive.writestr(keep, b"keep")
            archive.writestr("delete", b"delete")
        original = rich.read_bytes()
        run("archive", "delete", rich, "delete", ok=False)
        check(rich.read_bytes() == original and not Path(str(rich) + ".part").exists())
    compressed=raw(path,'alpha')
    before=path.read_bytes()
    for dest in ['beta','../oops','a//b']:
        run('archive','rename',path,'alpha',dest,ok=False)
        check(path.read_bytes()==before and not (root/'new.zip.part').exists())
    part=root/'new.zip.part'
    part.write_bytes(b'other writer')
    run('archive','delete',path,'beta',ok=False)
    check(part.read_bytes()==b'other writer' and path.read_bytes()==before)
    part.unlink()
    for op in [('delete','beta'),('rename','beta','renamed')]:
        result=sp.run(['strace','-qq','-f','-o',root/'fault','-e','trace=renameat2',
                       '-e','inject=renameat2:error=EIO',cli,'archive',op[0],path,*op[1:]],
                      env=env,capture_output=True,timeout=30)
        check(result.returncode==3 and 'INJECTED' in (root/'fault').read_text())
        check(path.read_bytes()==before and not part.exists())
    with path.open('rb') as old:
        run('archive','rename',path,'alpha','gamma',trace=True)
        check(old.read()==before and old.fileno()>=0 and os.fstat(old.fileno()).st_ino!=path.stat().st_ino)
    check('renameat2(' in (root/'calls').read_text())
    check(raw(path,'gamma')==compressed)
    run('archive','replace',path,'gamma',b)
    run('archive','delete',path,'beta')
    with zipfile.ZipFile(path) as z:
        check(z.testzip() is None and z.read('gamma')==b.read_bytes() and 'beta' not in z.namelist())
    print('PASS atomic ZIP and CRC')
    help_text=run('archive','--help')
    check(b'.tar' in help_text and b'password' not in help_text.lower())
    for arg in ['--password','--password=fixture-marker']:
        for args in [('archive','add',tar,b),('archive','create',root/'secret.zip',a),
                     ('--op','extract',path,root/'secret')]:
            reply=run(*args,arg,'fixture-marker',ok=False)
            check(b'fixture-marker' not in reply)
    check(not any(b'fixture-marker' in p.read_bytes() for p in root.rglob('*') if p.is_file()))
    print('PASS password rejection')
    for target in ['trash:///files/archive.zip','TRASH:///%66iles/archive.tar']:
        for args in [('archive','create',target,a), ('archive','replace',target,'alpha',b),
                     ('--op','extract',tar,target), ('--op','copy',a,target)]:
            check(b'vfs.unsupported scheme=trash' in run(*args,ok=False))
    print('PASS virtual trash rejected')

def links():
    for name in ['root','foreign']:
        (root/name).mkdir(mode=0o700)
    path=root/'boundary.tar'
    with tarfile.open(path,'w',format=tarfile.USTAR_FORMAT) as out:
        d=tarfile.TarInfo('nested/')
        d.type=tarfile.DIRTYPE
        out.addfile(d)
        a=tarfile.TarInfo('nested/a')
        a.size=5
        out.addfile(a,io.BytesIO(b'hello'))
        b=tarfile.TarInfo('alias')
        b.type=tarfile.LNKTYPE
        b.linkname='nested/a'
        out.addfile(b)
    dst=root/'aliases'
    run('--op','extract',path,dst,'--json',trace=True)
    x,y=dst/'nested/a',dst/'alias'
    check(x.read_bytes()==y.read_bytes()==b'hello' and not x.samefile(y))
    check('linkat(' not in (root/'calls').read_text())
    print('PASS independent hardlink')
    sp.run(['unshare','--user','--map-root-user','--mount','--propagation','private',
            boundary,root],check=True,timeout=20)
    check(not list((root/'foreign').iterdir()) and not (root/'root/alias').exists())

def large():
    large=root/'large.zip'
    block=bytes(1<<20)
    with zipfile.ZipFile(large,'w') as z:
        z.writestr('obsolete',b'x')
        with z.open('payload','w') as data:
            for _ in range(1024):
                data.write(block)
    before=large.stat()
    interrupt(['delete',large,'obsolete'],large,1<<29)
    check(large.stat().st_ino==before.st_ino and large.stat().st_size==before.st_size)
    dest=root/'large.tar'
    interrupt(['create',dest,large],dest,1<<29)
    check(not dest.exists())
    print('PASS cancel halfway')
    start=time.monotonic()
    run('archive','delete',large,'obsolete')
    elapsed=time.monotonic()-start
    print(f'ZIP delete 1 GiB {elapsed:.3f}s')
    with zipfile.ZipFile(large) as z:
        check(z.namelist()==['payload'] and z.testzip() is None and z.getinfo('payload').file_size==1<<30)
    check(elapsed<=3)
    print('PASS raw copy budget')

cli=Path(sys.argv[1]).resolve(strict=True) if len(sys.argv)>1 else build('hics-fm-cli','hics-fm-cli')
boundary=build('hics-fm-backend-archive','archive_boundary','--example','archive_boundary')
with tempfile.TemporaryDirectory(prefix='archive-edit-') as tmp:
    root=Path(tmp)
    check(sp.check_output(['findmnt','-no','FSTYPE','-T',root]).strip() not in (b'tmpfs',b'ramfs'))
    env=dict(os.environ,HOME=tmp,XDG_STATE_HOME=str(root/'state'),XDG_CONFIG_HOME=str(root/'config'))
    (root/'extra').write_bytes(b'extra')
    formats()
    links()
    large()
