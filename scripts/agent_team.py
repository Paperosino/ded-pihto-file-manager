#!/usr/bin/env python3
"""Local HICS Files team coordinator. No LLM calls, no shared writable checkout."""
import argparse
import contextlib
import fcntl
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import stat
import time

from dsh_team import ROOT, ROLES
import team_monitor as monitor
sys.path.insert(0,str(ROOT/'scripts'))
from visual.run import CASES

REPO = ROOT.parent
GIB = 1024**3
LOCK = Path("/var/tmp/dpfm/qa.lock")
LABEL = re.compile("[a-z][a-z0-9-]{0,31}")
PY = [sys.executable, "-B"]
MIN_DISK, MIN_RAM = 20, 6


def require(ok, reason):
    if not ok:
        raise ValueError(reason)


def git(repo, *args):
    return subprocess.check_output(["git", *args], cwd=repo, text=True).rstrip("\n")


def head(repo):
    return git(repo, "rev-parse", "HEAD")


def clean(repo):
    require(not git(repo, "status", "--porcelain", "--untracked-files=all"),
            f"dirty checkout: {repo}; preserve current edits")


def read(path):
    def unique(items):
        d = dict(items)
        require(len(d)==len(items), "duplicate JSON key")
        return d
    return json.loads(path.read_text(), object_pairs_hook=unique)


def save(path, data):
    with tempfile.NamedTemporaryFile(dir=path.parent, mode="w", delete=False) as out:
        json.dump(data, out, ensure_ascii=False, indent=2)
    Path(out.name).replace(path)


def validate(plan, ids):
    require(isinstance(plan,dict) and set(plan)<= {"wave","tasks","reason","cases"}, "unknown plan field")
    require(LABEL.fullmatch(plan["wave"]) and len(plan["wave"])<=22, "invalid wave")
    tasks=plan["tasks"]
    require(isinstance(tasks,list) and 2<=len(tasks)<=4, "one to three writers plus one audit")
    roles={t["role"] for t in tasks}
    require(roles<=ROLES.keys() and "audit" in roles and len(roles)==len(tasks), "duplicate/unknown role or missing audit")
    if len(roles)<4:
        require(len(plan.get("reason","").strip())>=24, "explain unused slots")
    paths=set()
    assigned=set()
    for task in tasks:
        role=task["role"]
        require(set(task)=={"role","ids","files","goal","oracle"}, "task requires role, ids, files, goal, oracle")
        require(isinstance(task["ids"],list) and task["ids"] and set(task["ids"])<=ids, "unknown or empty requirements")
        require(all(len(task[k].strip())>=16 for k in ("goal","oracle")), "describe goal and independent oracle")
        require(isinstance(task["files"],list) and bool(task["files"])==(role!="audit"), "audit is read-only")
        if role!="audit":
            assigned.update(task["ids"])
        else:
            review=set(task["ids"])
        for path in task["files"]:
            require(re.fullmatch(r"[a-zA-Z0-9_./+-]+",path) and
                    all(p and not p.startswith(".") for p in path.split("/")), "unsafe path")
            require(not any(p==path or p.startswith(path+"/") or path.startswith(p+"/") for p in paths),
                    f"overlapping ownership: {path}")
            is_test=("/tests/" in path or path.endswith(("_tests.rs","/tests.rs")))
            allowed=(role=="engine" and path.startswith("crates/") and path.endswith(".rs") and not is_test
                     or role=="ui" and path.startswith(("qml/","crates/hics-fm-qt/","i18n/")) and
                     path.endswith((".qml",".cpp",".inc",".h",".rs",".ts",".qm")) and not is_test
                     or role=="tests" and (path.startswith("crates/") and is_test and path.endswith(".rs")
                                           or path.startswith("qa/") and path.endswith((".rs",".py",".qml"))))
            require(allowed and not path.endswith("/build.rs"),f"reserved or wrong role: {path}")
            paths.add(path)
    require(assigned<=review, "audit must cover all assigned IDs")
    cases=plan.get("cases",[])
    require(isinstance(cases,list) and set(cases)<=CASES.keys(), "unknown GUI scenario")
    require(cases or not any(p.startswith(("qml/","crates/hics-fm-qt/","i18n/")) for p in paths),
            "Qt/UI needs real GUI scenarios")
    return plan


def disk(path):
    fs=subprocess.check_output(["findmnt","-no","FSTYPE","-T",path],text=True).strip()
    require(fs not in ("tmpfs","ramfs","devtmpfs"),f"disk required: {path}")


def resources(path):
    memory=int(re.search(r"MemAvailable:\s+(\d+)",Path("/proc/meminfo").read_text())[1])*1024
    cpus=len(os.sched_getaffinity(0))
    for row in Path("/proc/self/cgroup").read_text().splitlines():
        if not row.startswith("0::"):
            continue
        root=Path("/sys/fs/cgroup")
        group=root/row[3:].lstrip("/")
        while group.is_relative_to(root):
            for file in ("memory.max","cpu.max"):
                if not (group/file).exists():
                    continue
                values=(group/file).read_text().split()
                if values[0]=="max":
                    continue
                if file=="memory.max":
                    memory=min(memory,int(values[0])-int((group/"memory.current").read_text()))
                else:
                    cpus=min(cpus,max(1,int(values[0])//int(values[1])))
            group=group.parent
    fs=subprocess.check_output(["findmnt","-no","FSTYPE","-T",path],text=True).strip()
    return dict(fs=fs,freeGiB=shutil.disk_usage(path).free//GIB,
                availableGiB=memory//GIB,jobs=min(3,max(1,cpus//2)))


def budget(path,heavy=True):
    info=resources(path)
    require(info["fs"] not in ("tmpfs","ramfs","devtmpfs"),f"disk required: {path}")
    require(info["freeGiB"]>=(MIN_DISK if heavy else 4) and info["availableGiB"]>=(MIN_RAM if heavy else 2),
            f"low resources: {info}")
    return info


@contextlib.contextmanager
def lock(path,seconds=0):
    path.parent.mkdir(parents=True,exist_ok=True)
    with path.open("a") as stream:
        end=time.monotonic()+seconds
        while True:
            try:
                fcntl.flock(stream,fcntl.LOCK_EX|fcntl.LOCK_NB)
                break
            except BlockingIOError:
                require(time.monotonic()<end,f"busy: {path}; retry later")
                time.sleep(1)
        yield


def execute(argv,cwd,run,env,seconds=2400):
    log=run/(str(len(list(run.glob("*.log"))))+".log")
    print("RUN",argv,"log",log,flush=True)
    with log.open("wb") as stream:
        proc=subprocess.Popen(argv,cwd=cwd,env=env,stdout=stream,stderr=subprocess.STDOUT,start_new_session=True)
        end=time.monotonic()+seconds
        try:
            while proc.poll() is None:
                try:
                    proc.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    require(time.monotonic()<end,f"timeout: {log}")
                    budget(run,False)
            require(proc.returncode==0,f"exit {proc.returncode}: {log}")
        finally:
            if proc.poll() is None:
                os.killpg(proc.pid,signal.SIGTERM)
                try:
                    proc.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    os.killpg(proc.pid,signal.SIGKILL)
                    proc.wait()


def lane(state,role):
    return Path(state["dir"])/role/"repo"


def branch(state,role):
    return "feat/hics-"+state["plan"]["wave"]+"-"+role


def check_lane(state,role):
    path=lane(state,role)
    require(path.resolve()==path and path.is_dir() and git(path,"branch","--show-current")==branch(state,role)
            and git(path,"rev-parse","--path-format=absolute","--git-common-dir")==state["common"],
            f"wrong worktree: {role}")
    return path


def task_for(state,role):
    return next(t for t in state["plan"]["tasks"] if t["role"]==role)


def check_changes(state,role):
    path=check_lane(state,role)
    expected=state["submitted"].get(role,state["base"])
    require(head(path)==expected,"unexpected worker commit")
    changes=set(git(path,"diff","--name-only","--no-renames","-z",state["base"]).split("\0"))
    for args in (("ls-files","--others","--exclude-standard","-z"),
                 ("diff","--cached","--name-only","--no-renames","-z",state["base"])):
        changes.update(git(path,*args).split("\0"))
    changes.discard("")
    allowed={"hics-files/"+p for p in task_for(state,role)["files"]}
    require(changes<=allowed,f"{role} out-of-scope: {sorted(changes-allowed)}")
    for name in changes:
        file=path/name
        require(file.resolve()==file and (not file.exists() or
                (stat.S_ISREG(file.stat().st_mode) and file.stat().st_nlink==1)),f"unsafe file: {name}")
    return sorted(changes)


def provision(state,save_state):
    for role in state["lanes"]:
        path=lane(state,role)
        if path.exists():
            check_lane(state,role)
            continue
        budget(Path(state["dir"]))
        path.parent.mkdir(mode=0o700,parents=True,exist_ok=True)
        git(REPO,"worktree","add","-b",branch(state,role),str(path),state["base"])
        save_state()


def pulse(state):
    for role in state["lanes"]:
        if role=="candidate":
            continue
        path=check_lane(state,role)
        changes=check_changes(state,role)
        fingerprint=hashlib.sha256()
        for name in changes:
            fingerprint.update(name.encode())
            if (path/name).is_file():
                with (path/name).open("rb") as stream:
                    fingerprint.update(hashlib.file_digest(stream,"sha256").digest())
        info=state.setdefault("pulse",{}).setdefault(role,{})
        if info.get("digest")!=fingerprint.hexdigest():
            info.update(digest=fingerprint.hexdigest(),changed=time.time(),files=changes)
        idle=int((time.time()-info["changed"])/60)
        if idle>=20 and role not in state["submitted"]:
            print("CHECK PROGRESS",role,idle,"minutes without observed file change")


def dispatch(state,standard=False):
    for task in state["plan"]["tasks"]:
        role=task["role"]
        if role!="audit" and role in state["submitted"] and not git(lane(state,role),"status","--porcelain"):
            continue
        path=check_lane(state,"candidate" if role=="audit" else role)/"hics-files"
        if role=="audit":
            task=task | dict(candidate=state["tip"],base=state["base"],
                             report="Review scope and risks first. Inspect collected files again after collect. "
                                    "Give VERDICT pass or VERDICT fail, full candidate SHA, every ID and findings.")
        print(json.dumps(dict(tool="subagent" if standard else "team_"+role,cwd=str(path),name=role+"-"+state["plan"]["wave"],
                              description="HICS Files "+role+" task",
                              prompt="Only this task in your cwd. No fallback to main. Stop if cwd differs. No Git, shell, tmpfs, delegation or registry edits. "
                                     "Report concrete evidence and gaps. "+json.dumps(task,ensure_ascii=False)),
                         ensure_ascii=False))


def submit(state,role):
    require(role in state["lanes"] and role!="candidate" and not state.get("integrated"),"not an open writer")
    path=check_lane(state,role)
    changes=check_changes(state,role)
    require(changes and git(path,"status","--porcelain"),"no edits")
    monitor.receipt(state,role)
    git(path,"add","--",*changes)
    git(path,"diff","--cached","--check")
    check_changes(state,role)
    scope={"ui":"qml","engine":"ops","tests":"ci"}[role]
    kind="test" if role=="tests" else "feat"
    git(path,"commit","-m",f"{kind}({scope}): {state['plan']['wave']} {role} slice")
    clean(path)
    state.pop("verified",None)
    state.pop("audit",None)
    if role in state["merged"]:
        state["merged"].remove(role)
    state["submitted"][role]=head(path)
    monitor.record(state,"submitted",role,sha=head(path),files=len(changes),
                   patch=monitor.patch_digest(path,head(path)))
    check_changes(state,role)


def collect(state,save_state):
    candidate=check_lane(state,"candidate")
    clean(candidate)
    require(head(candidate)==state["tip"],"candidate drift")
    for role in state["lanes"]:
        if role=="candidate":
            continue
        check_changes(state,role)
        clean(lane(state,role))
        require(role in state["submitted"],"all writers must submit first")
    for role,sha in state["submitted"].items():
        if role in state["merged"]:
            continue
        git(candidate,"merge","--no-ff","--no-edit","-m",f"ci: integrate {role} slice",sha)
        state["tip"]=head(candidate)
        state["merged"].append(role)
        monitor.record(state,"collected",role,sha=state["tip"])
        save_state()
    return candidate


def verify(state,run):
    repo=check_lane(state,"candidate")
    require(len(state["merged"])==len(state["lanes"])-1 and head(repo)==state["tip"],"collect first")
    clean(repo)
    root=repo/"hics-files"
    target=repo.parent/"target"
    tmp=Path("/var/tmp/dpfm/tmp")  # different filesystem from the /home worktree; non-hidden disk fixture root
    tmp.mkdir(parents=True,exist_ok=True)
    require(tmp.resolve()==tmp and target.resolve()==target,"unsafe build directory")
    for folder in (tmp, target.parent):
        budget(folder)
    if os.getenv("HICS_VISUAL_LOCK","development").lower() not in ("","development"):
        raise ValueError("use trusted release CI; do not lower locked mode")
    if os.getenv("HICS_FM_TEST_SECOND_FS"):
        disk(os.environ["HICS_FM_TEST_SECOND_FS"])
    disk(REPO)
    env=dict(os.environ,CARGO_TARGET_DIR=str(target),TMPDIR=str(tmp),PYTHONDONTWRITEBYTECODE="1",
             CARGO_BUILD_JOBS=str(budget(run)["jobs"]),HICS_VISUAL_MODE="development")
    if os.stat(REPO).st_dev!=os.stat(tmp).st_dev:
        env.setdefault("HICS_FM_TEST_SECOND_FS",str(REPO))
    commands=[["git","diff","--check",state["base"],"HEAD"],
              ["git","hook","run","pre-commit"],
              ["cargo","fmt","--all","--","--check"],
              ["cargo","clippy","--workspace","--locked","--offline","--all-targets","--","-D","warnings"],
              PY+["scripts/check-test-suite.py","--ci"],
              ["cargo","build","--offline","--locked","-p","hics-fm-app","-p","hics-fm-cli"],
              PY+["scripts/acceptance.py","--verify","--base",state["base"]]]
    cases=state["plan"].get("cases",[])
    if cases:
        out=run/"visual"
        commands.extend([PY+["scripts/visual/"+tool+".py"] for tool in ("fields","hierarchy")])
        commands.extend([PY+["scripts/check-"+tool+".py"] for tool in ("motion","translations","contrast")])
        commands.extend([PY+["scripts/visual/run.py","--binary",target/"debug/hics-fm-app",
                             "--output",out,"--locale","en" if "OWNER" in cases else "ru","--cases",*cases],
                         PY+["scripts/visual/audit.py",out],
                         PY+["scripts/visual/product.py",out,"--mode","development"]])
    for command in commands:
        budget(run)
        execute(command,root,run,env)
    if cases:
        from acceptance import reviewed_frames
        frames=reviewed_frames(out,cases)
        save(run/"frames.json",frames)
        save(run/"review.json",frames)
    clean(repo)
    require(head(repo)==state["tip"],"candidate changed during verification")
    state["verified"]=state["tip"]
    state["evidence"]=str(run)


def integrate(state,args):
    candidate=check_lane(state,"candidate")
    sha=head(candidate)
    require(sha==state["tip"]==state.get("verified")==args.reviewed,"need verified and reviewed SHA")
    require(len(args.findings.strip())>=32,"record independent audit and manual observations")
    require(state.get("audit",{}).get("sha")==sha and state["audit"]["verdict"]=="pass",
            "record auditor verdict for this exact SHA first")
    require(head(REPO)==state["base"] and git(REPO,"branch","--show-current")==state["branch"],"main moved; do not overwrite")
    for role in state["lanes"]:
        clean(check_lane(state,role))
        if role!="candidate":
            check_changes(state,role)
    clean(REPO)
    if state["plan"].get("cases"):
        from acceptance import sha as hash_file
        evidence=Path(state["evidence"])
        notes=read(evidence/"review.json")
        originals=read(evidence/"frames.json")
        seen=set()
        for case in state["plan"]["cases"]:
            item=notes[case]
            require(all(item[k]==originals[case][k] for k in ("path","png")), "modified review selection")
            file=Path(item["path"])
            require(file.parts[:2]==(case,"frames") and ".." not in file.parts and file.suffix==".png"
                    and hash_file(evidence/"visual"/file)==item["png"],"frame mismatch")
            observation=" ".join(item["observation"].casefold().split())
            require(len(observation)>=20 and observation not in seen,"inspect each frame and fill review.json")
            seen.add(observation)
    if not args.apply:
        print("PREVIEW",git(REPO,"diff","--stat",state["base"],sha))
        return
    git(REPO,"merge","--ff-only",sha)
    state["integrated"]=sha
    state["review"]=args.findings
    state["finished"]=time.time()
    monitor.record(state,"integrated",sha=sha)


def cleanup(state,save_state):
    require(state.get("integrated")==state["tip"],"never clean an unintegrated wave")
    git(REPO,"merge-base","--is-ancestor",state["tip"],"HEAD")
    receipts=monitor.deliveries(REPO,[state])
    require(not receipts["gaps"],f"unresolved deliveries: {receipts['gaps']}")
    leftovers=monitor.alerts(monitor.inventory(REPO,[state]))
    require(not [item for item in leftovers if item["kind"]!="unregistered-team"],
            "leftovers detected; inspect inventory before cleanup")
    for role in list(state["lanes"]):
        path=check_lane(state,role)
        clean(path)
        require(not git(path,"ls-files","--others","--ignored","--exclude-standard"),"ignored files; inspect manually")
        require(head(path)==(state["tip"] if role=="candidate" else state["submitted"][role]),"changed branch")
        git(REPO,"worktree","remove",str(path))
        git(REPO,"branch","-d",branch(state,role))
        state["lanes"].remove(role)
        save_state()
    for name in ("target","tmp"):
        path=Path(state["dir"])/"candidate"/name
        if path.is_dir():
            require(path.resolve()==path and not path.is_mount(),"unexpected target location")
            shutil.rmtree(path)
    state["closed"]=True
    monitor.record(state,"cleaned")


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    sub=parser.add_subparsers(dest="action",required=True)
    for action in ("plan","prepare"):
        sub.add_parser(action).add_argument("file",type=Path)
    for action in ("resources","status","conflicts","dispatch","collect","verify","cleanup"):
        sub.add_parser(action)
    sub.add_parser("inventory").add_argument("--strict",action="store_true")
    sub.add_parser("stats")
    sub.add_parser("deliveries").add_argument("--strict",action="store_true")
    for action in ("prepare","dispatch"):
        sub.choices[action].add_argument("--standard",action="store_true",help="emit guarded Standard subagent arguments")
    sub.choices["prepare"].add_argument("--ack-unmanaged")
    sub.add_parser("submit").add_argument("role",choices=("engine","ui","tests"))
    audit=sub.add_parser("audit")
    audit.add_argument("sha")
    audit.add_argument("verdict",choices=("pass","fail"))
    audit.add_argument("report",type=Path)
    cmd=sub.add_parser("integrate")
    cmd.add_argument("--reviewed",required=True)
    cmd.add_argument("--findings",required=True)
    cmd.add_argument("--apply",action="store_true")
    cmd.add_argument("--cleanup",action="store_true",help="remove only merged clean lanes")
    sub.add_parser("park").add_argument("--reason",required=True)
    args=parser.parse_args()
    action=args.action
    if action=="integrate" and args.cleanup and not args.apply:
        parser.error("--cleanup requires --apply")
    if action in ("plan","prepare"):
        ids={r["id"] for r in read(ROOT/"docs/implementation/requirements.json")["requirements"]}
        plan=validate(read(args.file),ids)
        if action=="plan":
            print(json.dumps(plan,ensure_ascii=False,indent=2))
            return
    if action=="resources":
        print(json.dumps({str(p):resources(p) for p in (REPO,Path("/var/tmp"))}))
        return
    disk(REPO)
    common=Path(git(REPO,"rev-parse","--path-format=absolute","--git-common-dir"))
    disk(common)
    control=common/"hics-team"
    control.mkdir(mode=0o700,exist_ok=True)
    require(control.resolve()==control and control.stat().st_uid==os.getuid(),"unsafe team store")
    require(REPO==Path(git(common.parent,"rev-parse","--show-toplevel")),"lead checkout only")
    active=control/"active.json"
    def states():
        return [read(p) for p in [*sorted(control.glob("*.archive.json")),active] if p.exists()]
    def census():
        rows=monitor.inventory(REPO,states())
        alerts=monitor.alerts(rows)
        checksum=hashlib.sha256(json.dumps(alerts,sort_keys=True).encode()).hexdigest() if alerts else None
        return dict(worktrees=rows,alerts=len(alerts),fingerprint=checksum)
    if action=="deliveries":
        with lock(control/"state.lock"):
            report=monitor.deliveries(REPO,states())
        print(json.dumps(report,ensure_ascii=False,indent=2))
        if args.strict and (report["gaps"] or any(row["status"]!="integrated"
                                                for row in report["deliveries"])):
            raise ValueError("unresolved deliveries or unregistered verification")
        return
    if action in ("stats","inventory"):
        if action=="inventory":
            data=census()
        else:
            data=[]
            for item in states():
                archived=control/(item["plan"]["wave"]+".metrics.json")
                data.append(read(archived) if item.get("closed") and archived.is_file() else monitor.stats(REPO,item))
        print(json.dumps(data,ensure_ascii=True,indent=2))
        if action=="inventory" and args.strict and data["alerts"]:
            raise ValueError("unregistered, missing or dirty integrated worktrees")
        return
    if action=="status" and active.exists():
        try:
            with lock(control/"state.lock"):
                pass
        except ValueError:
            print("BUSY: read-only last snapshot")
            print(json.dumps(read(active),ensure_ascii=False,indent=2))
            return
    with lock(control/"state.lock"):
        state=read(active) if active.exists() else {}
        def persist():
            save(active,state)
            if state.get("integrated") or state.get("parked"):
                save(control/(state["plan"]["wave"]+".metrics.json"),monitor.stats(REPO,state))
        if action=="status":
            if state and not state.get("closed") and not state.get("integrated"):
                pulse(state)
                persist()
            info=census()
            print(json.dumps(dict(state=state or {"status":"idle"},alerts=info["alerts"],
                                  fingerprint=info["fingerprint"]),ensure_ascii=False,indent=2))
            return
        if action=="prepare":
            clean(REPO)
            require(not (common/"index.lock").exists(),"busy index")
            require(git(REPO,"config","--get","core.hooksPath")=="hics-files/.githooks","enable project hooks first")
            require(git(REPO,"branch","--show-current"),"detached lead")
            if not state or state.get("closed"):
                info=census()
                require(not info["alerts"] or args.ack_unmanaged==info["fingerprint"],
                        "inspect inventory; unresolved worktrees require --ack-unmanaged with current fingerprint")
                budget(Path("/var/tmp"))
                if state:
                    save(control/(state["plan"]["wave"]+".archive.json"),state)
                require(not (control/(plan["wave"]+".archive.json")).exists(),"use a unique new wave")
                folder=tempfile.mkdtemp(prefix="hics-team-",dir=str(REPO.parent))
                state=dict(dir=folder,plan=plan,common=str(common),base=head(REPO),tip=head(REPO),
                           started=time.time(),ack=info["fingerprint"],
                           branch=git(REPO,"branch","--show-current"),submitted={},merged=[],
                           lanes=[t["role"] for t in plan["tasks"] if t["role"]!="audit"]+["candidate"])
                persist()
            require(state["plan"]==plan and head(REPO)==state["base"],"another wave active")
            provision(state,persist)
            pulse(state)
            persist()
            dispatch(state,args.standard)
            return
        require(state and not state.get("closed"),"no active wave")
        if action=="park":
            require(len(args.reason.strip())>=24,"document reason for parking")
            state.update(parked=args.reason,closed=True,finished=time.time())
            monitor.record(state,"parked")
            print("Preserved worktrees and evidence:",state["dir"])
        elif action=="dispatch":
            dispatch(state,args.standard)
        elif action=="conflicts":
            info=census()
            require(info["fingerprint"]==state.get("ack"),"unexpected worktree drift; inspect inventory")
            require(head(REPO)==state["base"],"lead drift")
            clean(REPO)
            for role in state["lanes"]:
                if role!="candidate":
                    print(role,check_changes(state,role))
        elif action=="submit":
            require(census()["fingerprint"]==state.get("ack"),"unexpected worktree drift; inspect inventory")
            require(head(REPO)==state["base"],"lead drift")
            clean(REPO)
            with lock(LOCK,900):
                budget(Path(state["dir"]))
                submit(state,args.role)
        elif action=="collect":
            require(not state.get("integrated"),"already integrated")
            print("REVIEW",collect(state,persist),state["tip"])
            print("Inspect git diff",state["base"],state["tip"],"and require a fresh audit at that SHA")
        elif action=="verify":
            state.pop("verified",None)
            persist()
            with lock(LOCK,900):
                run=Path(tempfile.mkdtemp(prefix="evidence-",dir="/var/tmp/dpfm"))
                print("Evidence:",run,flush=True)
                started=time.monotonic()
                monitor.record(state,"verify-start",sha=state["tip"],evidence=str(run))
                try:
                    verify(state,run)
                finally:
                    monitor.record(state,"verify",seconds=round(time.monotonic()-started,2),
                                   passed=state.get("verified")==state["tip"],
                                   sha=state["tip"],evidence=str(run))
                print("VERIFIED",state["verified"])
        elif action=="audit":
            require(len(state["merged"])==len(state["lanes"])-1 and
                    head(check_lane(state,"candidate"))==state["tip"]==args.sha,"review the collected SHA")
            require(args.report.is_file() and 64<=args.report.stat().st_size<=262144,"provide auditor report")
            text=args.report.read_text()
            require(args.sha in text and all(k in text for k in task_for(state,"audit")["ids"]),
                    "report must cover the exact SHA and all IDs")
            require(f"VERDICT {args.verdict}" in text.splitlines() and
                    len([l for l in text.splitlines() if l.startswith("VERDICT ")])==1,"conflicting audit verdict")
            monitor.receipt(state,"audit")
            monitor.record(state,"audit-"+args.verdict,"audit",sha=args.sha)
            state["audit"]=dict(sha=args.sha,verdict=args.verdict,report=text)
        elif action=="integrate":
            require(census()["fingerprint"]==state.get("ack"),"inventory changed; inspect before integration")
            monitor.receipt(state,"audit")
            integrate(state,args)
            if args.apply:
                persist()
                leftovers=monitor.alerts(monitor.inventory(REPO,states()))
                save(control/(state["plan"]["wave"]+".post.json"),leftovers)
                print("POST-INTEGRATION INVENTORY",json.dumps(leftovers))
            if args.cleanup:
                persist()
                cleanup(state,persist)
        elif action=="cleanup":
            cleanup(state,persist)
        persist()


if __name__=="__main__":
    try:
        main()
    except (ValueError,OSError,KeyError,AttributeError,TypeError,subprocess.SubprocessError) as error:
        sys.exit(f"agent-team: {error}")
