#!/usr/bin/env python3
"""Project-local DSH Web overlay. Never edits the running profile or credentials."""
import argparse
import json
import os
import time
from pathlib import Path
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1] / "hics-files"
ROLES = {"engine": "Rust, VFS and file operations", "ui": "Qt, QML, Material 3 Expressive",
         "tests": "independent regression tests", "audit": "read-only review and specification audit"}


def plugin(name, **config):
    return {"id":name, "name":"@deepseek-ai/dsh-"+name, "config":config}


def preset(role):
    lead = role == "lead"
    audit = role == "audit"
    title = "hics-team" if lead else "hics-"+role
    guidance = (
        "Lead the HICS Files project. Use read to open docs/implementation/TEAM.md first, then AGENTS.md section 32 and P7. "
        "Before delegation run python3 -B ../scripts/agent_team.py status and plan. "
        "Dispatch independent tasks in parallel using the exact team_* tools, cwd, name and prompt from dispatch. "
        "Up to four children, one per role. No nested agents. Only you own Git, acceptance and registry. "
        "Never start workers on an active developer checkout. Use agent_team.py for resource leases and integration."
        if lead else f"Role {role}: {ROLES[role]}. This is a leaf task. No delegation. "
        "Follow the assigned scope and evidence contract. Never modify Git, registry, CI or the lead checkout. "
        "Do not run builds or GUI probes directly. Return concrete findings with paths, tests and remaining gaps. "
        + ("Read only. No shell or writes." if audit else "Edit only assigned files under your initial cwd. Leave edits uncommitted."))
    plugins = [plugin("persona",prefix=guidance),plugin("agent-instructions",maxBytes=65536),
               plugin("time-context"),plugin("tool-fs",read=True,readImage=True,write=not audit,
                                            edit=not audit,applyPatch=False),
               plugin("tool-fs-search",sampleOverCapGlobResults=False)]
    if lead:
        plugins.extend([plugin(n) for n in ("tool-bash","tool-jobs","tool-ask-user",
                                            "command-goal","tool-goal")])
        plugins.append(plugin("tool-todo",allowParallelInProgress=True))
        plugins.append(plugin("tool-subagent-control",interrupt=False))
        for name in ROLES:
            tool=plugin("tool-subagent",provider="spawn",toolName="team_"+name,modelSelection=False,
                        maxDepth=1,agentPreset="hics-"+name)
            tool["id"]="hics-delegate-"+name
            plugins.append(tool)
    plugins.append(dict(id="compaction",name="cordis:group",group=True,
                        isolate=dict(compaction=True,toolResultPruner=True),
                        config=[plugin("compaction-basic"),plugin("command-compact"),
                                plugin("compaction-tool-result-pruner",thresholdChars=8192,headChars=4096,tailChars=1024)]))
    row=plugin("agent-preset",id=title,order=10 if lead else 20,plugins=plugins)
    row["id"]="preset-"+title
    row["config"]["name"]="HICS Files · "+role
    return row


def overlay(standard=False):
    return [plugin("subagent",maxActiveSubagents=4),plugin("agent-preset-registry",default="standard" if standard else "hics-team"),
            {"insert":[{"id":"hics-team-guard","name":str(ROOT.parent/"scripts/team_guard.mjs")},
                       *(preset(role) for role in ("lead",*ROLES))]}]


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--standard",action="store_true",help="standard preset with the same mandatory team guard")
    parser.add_argument("--check",action="store_true")
    parser.add_argument("--port",type=int,default=0)
    args=parser.parse_args()
    if not 0 <= args.port <= 65535:
        parser.error("port outside 0..65535")
    if subprocess.check_output(["findmnt","-no","FSTYPE","-T","/var/tmp"],text=True).strip() in ("tmpfs","ramfs"):
        parser.error("DSH overlay requires disk-backed /var/tmp")
    with tempfile.TemporaryDirectory(dir="/var/tmp",prefix="dpfm-dsh-") as directory:
        config=Path(directory)/"team.yml"
        config.write_text(json.dumps(overlay(args.standard),ensure_ascii=False,indent=2))
        command=["dsh","web","--patch",str(config)]
        # Never log the merged host configuration (may contain provider secrets).
        result=subprocess.run([*command,"--dump-config"],cwd=ROOT,text=True,capture_output=True,timeout=30)
        if result.returncode or not all(token in result.stdout for token in
                ["default: standard" if args.standard else "default: hics-team","hics-team-guard","maxActiveSubagents: 4",*("toolName: team_"+k for k in ROLES)]):
            raise SystemExit("DSH did not compose the required project overlay")
        subprocess.run(["node","--check",str(ROOT.parent/"scripts/team_guard.mjs")],check=True)
        if args.check:
            print("PASS DSH Web overlay:","standard" if args.standard else "hics-team","with dispatch guard")
            return
        print("HICS Team: open a NEW conversation in this project. Do not reuse the active agent checkout.",flush=True)
        marker=Path(directory)/"ready"
        with subprocess.Popen([*command,"--host","127.0.0.1","--port",str(args.port)],cwd=ROOT,
                              env=dict(os.environ,HICS_TEAM_READY=str(marker))) as server:
            try:
                deadline=time.monotonic()+45
                while not marker.is_file():
                    if server.poll() is not None or time.monotonic()>=deadline:
                        raise SystemExit("HICS Team guard not loaded; refusing unguarded operation")
                    time.sleep(.1)
                raise SystemExit(server.wait())
            finally:
                if server.poll() is None:
                    server.terminate()
                    try:
                        server.wait(timeout=5)
                    except subprocess.TimeoutExpired:
                        server.kill()


if __name__=="__main__":
    try:
        main()
    except KeyboardInterrupt:
        raise SystemExit(130)
