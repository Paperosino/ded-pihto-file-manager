"""Private development/runner cache. Never execute commands or restore binaries from it."""
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import shutil
import subprocess
import sys
import tempfile
import time

from acceptance_contract import digest


def sha(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream,"sha256").hexdigest()


def environment(env,out):
    versions={}
    for command in ("cargo -V","rustc -vV","cargo clippy -V","rustfmt -V","pkg-config --modversion Qt6Core","strace -V"):
        try:
            versions[command]=subprocess.check_output(command.split(),env=env,stderr=subprocess.DEVNULL,
                                                      timeout=10,text=True)
        except (OSError,subprocess.SubprocessError):
            versions[command]=None
    settings={k:v for k,v in env.items() if k.startswith(
        ("CARGO","RUST","QT","QML","HICS","LC_","LD_","XDG_","FONTCONFIG","PKG_CONFIG")) or
        k in ("PATH","LANG","DISPLAY","WAYLAND_DISPLAY","TZ","CC","CXX","CFLAGS","CXXFLAGS","HOME")}
    if env.get("HICS_FM_TEST_ACL_KERNEL"):
        kernel = Path(env["HICS_FM_TEST_ACL_KERNEL"])
        if not kernel.is_absolute() or not kernel.is_file():
            raise ValueError("ACL guest kernel must be an absolute regular file")
        versions["acl-kernel-sha256"] = sha(kernel)
        versions["acl-runner-sha256"] = sha(Path(__file__).with_name("test-acl-guest.sh"))
    return digest([versions,settings,platform.platform(),sys.version,os.getuid(),out.stat().st_dev,
                   Path(env["HICS_FM_TEST_SECOND_FS"]).stat().st_dev])


def file_map(folder):
    files={}
    for path in folder.rglob("*"):
        if path.is_symlink():
            raise ValueError("unsafe cached artifact")
        if path.is_file():
            files[str(path.relative_to(folder))]=sha(path)
    return files


class Cache:
    def __init__(self,root,sources,context,trust):
        self.root=root/trust
        self.root.mkdir(mode=0o700,parents=True,exist_ok=True)
        if self.root.stat().st_uid!=os.getuid() or self.root.stat().st_mode & 0o077:
            raise ValueError("cache must be private")
        self.sources={k:v for k,v in sources.items() if k!="AGENTS.md"}
        self.context=context
        self.pending=[]

    def key(self,stage,extra=None):
        data=self.sources
        if stage=="format":
            data={p:v for p,v in data.items() if p.endswith((".rs",".toml",".lock","/acceptance.py","/acceptance_cache.py"))}
        elif stage=="copy-order":
            data={p:v for p,v in data.items() if p.startswith("scripts/")}
        elif stage in ("capture","mime-lazy"):
            # Executables are content addressed. A GUI-only rebuild must not
            # invalidate the unchanged CLI probe. Retain all external resources.
            data={p:v for p,v in data.items() if not (p.startswith("crates/") and
                  p.endswith((".rs",".cpp",".h")))}
            if stage=="capture":
                # Only capture producers affect raw frames. Audits and product
                # policy always rerun. Keep unknown scripts as dependencies.
                bookkeeping={"scripts/"+n+".py" for n in (
                    "agent_work","work_guard","acceptance_contract","test-agent-work",
                    "test-work-guard","test-acceptance","test-oracles")}
                data={p:v for p,v in data.items() if p not in bookkeeping and not p.startswith(".githooks/")}
        elif stage in ("contrast","motion","fields","hierarchy","translations"):
            data={p:v for p,v in data.items() if not (p.startswith("crates/") and
                  p.endswith(".rs") and not p.startswith("crates/hics-fm-qt/"))}
        return digest(["acceptance-v2",stage,self.context,data,extra])

    def fetch(self,key):
        try:
            entry=self.root/key
            proof=json.loads((entry/"proof.json").read_text())
            folder=entry/"data"
            if (proof["key"]==key and proof["status"]=="PASS" and
                    0<=time.time()-proof["time"]<86400 and proof["files"] and
                    proof["files"]==file_map(folder) and digest([key,proof["files"],proof["time"]])==proof["checksum"]):
                return folder
        except (OSError,KeyError,TypeError,ValueError):
            pass
        return None

    def commit(self):
        # Only prune our own expired, hash-named cache entries.
        for child in self.root.iterdir():
            if (re.fullmatch("[0-9a-f]{64}",child.name) and not child.is_symlink()
                    and (child/"proof.json").is_file() and time.time()-child.stat().st_mtime>86400):
                shutil.rmtree(child)
        # Only after the final input recheck. Publish a complete entry atomically.
        for key,source in self.pending:
            with tempfile.TemporaryDirectory(dir=self.root) as tmp:
                tmp=Path(tmp)
                folder=tmp/"data"
                folder.mkdir()
                if source.is_file():
                    shutil.copyfile(source,folder/"log")
                else:
                    shutil.copytree(source/"frames",folder/"frames",symlinks=True)
                    shutil.copyfile(source/"probe.log",folder/"probe.log")
                    for png in source.glob("final*.png"):
                        shutil.copyfile(png,folder/png.name)
                files=file_map(folder)
                stamp=time.time()
                proof=dict(key=key,status="PASS",time=stamp,files=files,checksum=digest([key,files,stamp]))
                (tmp/"proof.json").write_text(json.dumps(proof))
                dest=self.root/key
                if dest.exists():
                    if self.fetch(key):
                        continue
                    dest.rename(tmp/"expired")
                # TemporaryDirectory must retain its own directory.
                entry=tmp/"new"
                entry.mkdir()
                folder.rename(entry/"data")
                (tmp/"proof.json").rename(entry/"proof.json")
                entry.rename(dest)

    def capture(self,out,cases,pair,locale,cmd,log,env,run):
        build=pair[0]
        keys={c:self.key("capture",[pair,locale,c]) for c in cases}
        hits={c:self.fetch(k) for c,k in keys.items()}
        report={}
        for case,folder in hits.items():
            key=keys[case]
            if folder:
                state="hit"
            elif (self.root/key).exists():
                state="invalid-or-expired"
            else:
                state="no-matching-key"
            report[case]=dict(key=key,state=state)
            print("CAPTURE",case,locale,state,key[:12],flush=True)
        (out/"capture-cache.json").write_text(json.dumps(dict(
            binary=build,cli=pair[1],locale=locale,environment=self.context,
            resources=self.key("capture"),cases=report),indent=2)+"\n")
        missing=[c for c in cases if not hits[c]]
        visual=out/"visual"
        if missing:
            code=run(cmd[:cmd.index("--cases")+1]+missing,log,env)
            if code:
                return code
            manifest=json.loads((visual/"run.json").read_text())
            from visual.direction import sources
            if manifest!=dict(binary=build,locale=locale,cases=dict.fromkeys(missing,0),qml=sources()):
                raise ValueError("incomplete fresh capture")
            self.pending.extend((keys[c],visual/c) for c in missing)
        else:
            visual.mkdir()
        with log.open("a") as stream:
            for case,folder in hits.items():
                if folder:
                    shutil.copytree(folder,visual/case)
                    if file_map(visual/case)!=json.loads((folder.parent/"proof.json").read_text())["files"]:
                        raise ValueError(f"{case}: capture changed while restoring cache")
                    print("REUSE",case,keys[case],file=stream)
                    print("REUSE capture",case)
        (visual/"run.json").write_text(json.dumps(dict(binary=build,locale=locale,cases=dict.fromkeys(cases,0))))
        return 0
