"""Report product differences with the previous build. This cache is not a trusted baseline."""
import argparse
import html
import json
from pathlib import Path
import shutil

from catalog import evaluate, manifest


def run(previous, current, dest, revision):
    language = json.loads((current/"run.json").read_text())["locale"]
    if language not in ("ru", "en"):
        raise ValueError("unexpected language")
    frames = current/"candidate"/language
    record = dict(revision=revision, language=language, previous=None, changes=None)
    if (previous/"build.json").exists():
        old = json.loads((previous/"build.json").read_text())
        if old["language"] != language:
            raise ValueError("locale mismatch")
        record["previous"] = old["revision"]
        record["changes"] = evaluate(previous/"frames",frames,current/"history-diff")
        print(len(record["changes"]), "historical differences recorded")
    else:
        print("NO HISTORY: initial capture")
    (current/"history.json").write_text(json.dumps(record,indent=2))
    if dest.exists():
        raise FileExistsError(dest)
    manifest(frames)
    shutil.copytree(frames,dest/"frames")
    (dest/"build.json").write_text(json.dumps(dict(revision=revision,language=language)))
    if record["changes"]:
        with (current/"index.html").open("a") as page:
            page.write("<h2>Сравнение с "+html.escape(record["previous"])+"</h2>")
            for key in record["changes"]:
                page.write("<p>"+html.escape(key))
                if (current/"history-diff"/key).exists():
                    page.write(f' · <a href="history-diff/{key}">Δ</a>')
                page.write("</p>")


if __name__=="__main__":
    p=argparse.ArgumentParser()
    p.add_argument("--previous",type=Path,required=True)
    p.add_argument("--current",type=Path,required=True)
    p.add_argument("--dest",type=Path,required=True)
    p.add_argument("--revision",required=True)
    args=p.parse_args()
    run(args.previous,args.current,args.dest,args.revision)
