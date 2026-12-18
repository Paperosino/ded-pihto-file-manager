"""Render both revisions under the same Qt runtime. No checkout or product build."""
import argparse
import json
import os
from pathlib import Path
from itertools import product
import subprocess
import sys
import tempfile

from catalog import evaluate, manifest
from policy import configure, decide, mode
from sheet import write

ROOT = Path(__file__).resolve().parents[2]
# One stable identifier per scene, language, palette, logical size and scale.
PROFILES = [(lang,theme,w,h,scale)
            for lang,theme,(w,h),scale in product(("ru","en","qps-ploc"), ("dark","light"),
                                                  ((1100,760),(640,480)), (1,2))]


def git(*args):
    return subprocess.check_output(["git","-C",ROOT,*args])


def render(source, dest):
    problems=[]
    for lang,theme,w,h,scale in PROFILES:
        target = dest/f"acl-{lang}-{theme}-{w}x{h}-{scale}x"
        result=subprocess.run([sys.executable,"-B",ROOT/"scripts/test-dialog-visual.py",target,
                        "--locale",lang,"--theme",theme,"--width",str(w),"--height",str(h)],
                       env=dict(os.environ,HICS_VISUAL_SOURCE=str(source),QT_SCALE_FACTOR=str(scale),
                                QT_QUICK_CONTROLS_STYLE="Basic"),capture_output=True,text=True,timeout=30)
        if result.returncode or len(list(target.glob("*.png"))) != 2:
            problems.append(target.name)
            print("FAIL",target.name, result.stderr[-350:],flush=True)
            target.mkdir(parents=True,exist_ok=True)
            (target.parent.parent/(dest.name+"-"+target.name+".log")).write_text(result.stderr)
        else:
            print("PASS",dest.name,target.name,flush=True)
    (dest/"manifest.json").write_bytes(manifest(dest))
    return problems


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--base",required=True)
    parser.add_argument("--output",required=True,type=Path)
    configure(parser)
    args = parser.parse_args()
    selected = mode(args.mode)
    base = git("rev-parse","--verify","--end-of-options",args.base+"^{commit}").decode().strip()
    out = args.output.resolve()
    out.mkdir(parents=True,exist_ok=False)
    with tempfile.TemporaryDirectory(dir=out) as tmp:
        source=Path(tmp)
        # Read data files only. Do not execute build scripts from either snapshot.
        names=git("ls-tree","-r","--name-only","-z",base,"--","qml/Hics/Files","i18n","data/fonts")
        for raw in names.split(b"\0"):
            name=raw.decode()
            if not name.endswith((".qml",".js",".qm",".ttf","/qmldir")):
                continue
            path=source/name
            path.parent.mkdir(parents=True,exist_ok=True)
            path.write_bytes(git("show",base+":./"+name))
        has_base=(source/"qml/Hics/Files/AclEditorDialog.qml").exists()
        prior_errors=render(source,out/"base") if has_base else []
    current_errors=render(ROOT,out/"candidate")
    if has_base:
        diffs=evaluate(out/"base",out/"candidate",out/"diff")
    else:
        print("INFO: component absent from base. Checking first capture.")
        diffs=list(json.loads(manifest(out/"candidate"))["frames"])
        (out/"diff").mkdir()
        (out/"diff/report.json").write_text(json.dumps({k:{"error":"added"} for k in diffs}))
    result=decide("components",out/"candidate",out,selected=selected,
                  errors=current_errors,differences=diffs,previous=base if has_base else None)
    report=dict(base=base, differences=diffs, approved=result["reference"]=="MATCH",
                base_errors=prior_errors, candidate_errors=current_errors, policy=result)
    (out/"summary.json").write_text(json.dumps(report,indent=2))
    write(out)
    if result["blockers"]:
        raise SystemExit(1)


if __name__=="__main__":
    main()
