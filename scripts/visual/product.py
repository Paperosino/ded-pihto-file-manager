"""Export named product frames and check any independently signed library."""
import argparse
import json
from pathlib import Path
import shutil
import sys
import re
from catalog import manifest
from policy import configure, decide, mode
from history import run as compare_history
from PIL import Image

ROOT = Path(__file__).resolve().parents[2]


def export(run, output):
    info=json.loads((run/"run.json").read_text())
    output.mkdir(parents=True,exist_ok=False)
    problems=[]
    index={}
    for name,code in info["cases"].items():
        if not re.fullmatch("[A-Z_]+",name):
            raise ValueError(name)
        if code:
            problems.append(f"{name} probe {code}")
            continue
        folder=run/name
        # The dedicated smoke frame is preferred. A numbered capture is a candidate only.
        frames=sorted(folder.glob("final.png*png"))
        if (folder/"final.png").is_file():
            frames.insert(0,folder/"final.png")
        captured=not frames
        if captured:
            frames=sorted((folder/"frames").glob("*.json"),key=lambda p:p.stat().st_mtime_ns)
            frames=[p.with_suffix(".png") for p in frames[-1:]]
        if not frames:
            problems.append(name+" missing capture")
            continue
        for p in frames:
            if p.is_symlink() or not p.is_file():
                raise ValueError(p)
            with Image.open(p) as im:
                size=f"{im.width}x{im.height}"
            key="sample.png" if captured else p.name
            rel=Path(name)/size/key
            index[rel.as_posix()]=dict(source=p.name, sampled=captured)
            (output/rel).parent.mkdir(parents=True,exist_ok=True)
            shutil.copyfile(p,output/rel)
    (output/"manifest.json").write_bytes(manifest(output))
    (run/"catalog.json").write_text(json.dumps(dict(info=info,files=index,errors=problems),indent=2))
    print(len(index),"frames for review",problems)
    return problems


if __name__=="__main__":
    parser=argparse.ArgumentParser()
    parser.add_argument("run",type=Path)
    configure(parser)
    parser.add_argument("--previous",type=Path)
    parser.add_argument("--dest",type=Path)
    parser.add_argument("--revision")
    args=parser.parse_args()
    selected=mode(args.mode)
    lang=json.loads((args.run/"run.json").read_text())["locale"]
    if lang not in ("ru","en"):
        raise ValueError(lang)
    dest=args.run/"candidate"/lang
    errors=export(args.run,dest)
    audit_path=args.run/"audit.json"
    if audit_path.is_file():
        audit=json.loads(audit_path.read_text())
        if audit["run"] != json.loads((args.run/"run.json").read_text()):
            errors.append("audit belongs to a different capture")
        errors.extend(audit["failures"])
    else:
        errors.append("missing audit.json: run audit.py before product.py")
    history={}
    if args.previous or args.dest or args.revision:
        if not (args.previous and args.dest and args.revision):
            parser.error("--previous, --dest and --revision must be supplied together")
        compare_history(args.previous,args.run,args.dest,args.revision)
        history=json.loads((args.run/"history.json").read_text())
    result=decide("product-"+lang,dest,args.run,selected=selected,errors=errors,
                  differences=history.get("changes") or (),previous=history.get("previous"))
    sys.exit(int(bool(result["blockers"])))
