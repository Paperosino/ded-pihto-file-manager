"""Source, fixture and isolation checks for local and CI acceptance."""
from pathlib import Path
import os
import re
import subprocess as sp
import sys
import tokenize

from presentation_contracts import names, require, rejects


def comments(text):
    previous = ""
    for n,line in enumerate(text.splitlines(),1):
        m = re.match(r'^\s*(?://(?![/!])|#(?![!\[])|/\*(?![*!]))\s*(.*)',line)
        if not m:
            previous = ""
            continue
        value = m[1].removesuffix("*/").strip()
        require(not re.fullmatch(r'(?:увеличиваем|уменьшаем) \w+ на 1[.!]?|'
                                 r'(?:increment|decrement) \w+(?: by (?:one|1))?[.!]?|'
                                 r'(?:возвращаем|return) (?:true|false|null|None|[0-9]+)[.!]?',
                                 value,re.I),f"narration at {n}")
        require(not re.match(r'(?:let (?:mut )?\w+\s*=|(?:pub )?fn \w+\(|'
                             r'(?:if|while|for)\s*\(.+\)\s*\{|'
                             r'[\w.:]+!?\(.*\);$|(?:return|throw) .+;$|'
                             r'(?:auto|const|var) \w+\s*=.+;|def \w+\(.*\):$)', value),
                f"disabled statement at {n}")
        require(not (previous.endswith("{") and value=="}"),f"disabled block at {n}")
        previous = value


def source():
    count = 0
    for folder in ('crates','qml','scripts','qa','tests','ci'):
        for p in Path(folder).rglob('*'):
            if p.suffix not in {'.rs','.qml','.inc','.cpp','.hpp','.h','.py','.sh'} or 'target' in p.parts:
                continue
            try:
                text = p.read_text()
                if p.suffix=='.py':
                    with p.open('rb') as stream:
                        text = '\n'.join(t.string for t in tokenize.tokenize(stream.readline)
                                         if t.type == tokenize.COMMENT)
                comments(text)
                if folder=='crates' and p.suffix=='.rs':
                    count += names(text)
            except ValueError as exc:
                raise ValueError(f"{p}: {exc}") from exc
    for sample in ["// увеличиваем i на 1", "// return true", "// fn gone() {",
                   "// let unused = 1;", "/* obsolete(); */", "# def dead(x):"]:
        rejects(comments,sample)
    require(count >= 1400, "Rust discovery incomplete")
    rejects(names,'#[test]\nfn test_23() {}')
    rejects(names,"#[test]\nfn limits_and_release() {}")
    print("PASS ENG-094")
    print("PASS ENG-095")
    print("PASS ENG-101")


def isolation():
    config = Path("Justfile").read_text()
    require(config.count('set shell := ["bash", "scripts/recipe-shell"]')==1 and
            not re.search(r'^\s*(?:#!|\[script|set script-interpreter)',config,re.M),"recipe bypass")
    # Open an existing file without truncation. No source mutation even on failure.
    code = """import errno,os,tempfile
for path in ('Justfile','../.github/workflows/files-quality.yml'):
    try:
        fd = os.open(path, os.O_WRONLY)
    except OSError as exc:
        if exc.errno!=errno.EROFS: raise
    else:
        os.close(fd)
        raise RuntimeError('writable source')
for key in ('TMPDIR','CARGO_TARGET_DIR'):
    with tempfile.NamedTemporaryFile(dir=os.environ[key]) as out: out.write(b'probe')
"""
    sp.run(['bash','scripts/recipe-shell',"python3 -B -"],input=code,text=True,check=True)
    for key in ('TMPDIR','CARGO_TARGET_DIR'):
        result=sp.run(['bash','scripts/recipe-shell','true'],env=dict(os.environ,**{key:str(Path.cwd())}))
        require(result.returncode==2, "unsafe override accepted")
    print("PASS ENG-182")


if __name__ == "__main__":
    source()
    sp.run([sys.executable,'-B','docs/qa/coverage.py','--check'],check=True)
    for name,status in [('C',0),('hics_INVALID.utf8',77)]:
        result=sp.run([sys.executable,'-B','scripts/host-locale.py',name],capture_output=True,text=True)
        require(result.returncode==status and (not status or result.stdout.startswith('SKIP ')),name)
    print("PASS TEST-123")
    isolation()
