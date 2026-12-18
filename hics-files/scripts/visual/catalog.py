"""Generate candidate manifests. Only a detached reviewer signature establishes approval."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile

from PIL import Image
from audit import compare


def manifest(folder):
    frames = {}
    for p in sorted(folder.rglob("*.png")):
        name = p.relative_to(folder).as_posix()
        if not re.fullmatch(r"[a-zA-Z0-9_./-]+",name) or p.resolve().parent != p.parent.absolute():
            raise ValueError(f"invalid path {name}")
        if p.is_symlink() or p.stat().st_size > 16*1024**2:
            raise ValueError(f"invalid reference {name}")
        with Image.open(p) as image:
            if image.format != "PNG" or image.width*image.height > 16_000_000:
                raise ValueError(name)
            image.verify()
        frames[name] = hashlib.sha256(p.read_bytes()).hexdigest()
    if not frames:
        raise ValueError("empty visual catalog")
    return (json.dumps({"schema":1,"frames":frames},sort_keys=True,indent=2)+"\n").encode()


def verify(folder):
    raw = manifest(folder)
    if (folder/"manifest.json").read_bytes() != raw:
        raise ValueError("catalog does not match signed contents")
    signers = os.environ.get("HICS_VISUAL_SIGNERS","").strip()
    if not signers:
        raise ValueError("missing external reviewer trust list HICS_VISUAL_SIGNERS")
    with tempfile.TemporaryDirectory() as tmp:
        allowed = Path(tmp)/"allowed"
        allowed.write_text(signers+"\n")
        subprocess.run(["ssh-keygen","-Y","verify","-f",allowed,"-I","visual-reviewer",
                        "-n","hics-visual-v1","-s",folder/"manifest.json.sig"],
                       input=raw,check=True)
    return json.loads(raw)["frames"]


def evaluate(reference, candidate, out):
    old = json.loads(manifest(reference))["frames"]
    new = json.loads(manifest(candidate))["frames"]
    out.mkdir(parents=True,exist_ok=False)
    report = {}
    for key in sorted(old.keys() | new.keys()):
        if key not in old or key not in new:
            report[key] = {"error":"added" if key in new else "missing"}
            continue
        dest = out/key
        dest.parent.mkdir(parents=True,exist_ok=True)
        with Image.open(reference/key) as a, Image.open(candidate/key) as b:
            report[key] = compare(b.convert("RGB"),a.convert("RGB"),dest)
    (out/"report.json").write_text(json.dumps(report,indent=2))
    return [k for k,v in report.items() if v["error"]]


if __name__=="__main__":
    p=argparse.ArgumentParser()
    p.add_argument("command",choices=["prepare","verify","check"])
    p.add_argument("folder",type=Path)
    p.add_argument("--candidate",type=Path)
    p.add_argument("--output",type=Path)
    a=p.parse_args()
    if a.command=="prepare":
        data=manifest(a.folder)
        with (a.folder/"manifest.json").open("xb") as f:
            f.write(data)
    else:
        verify(a.folder)
        if a.command=="check":
            if not (a.candidate and a.output):
                p.error("check requires --candidate and --output")
            failed=evaluate(a.folder,a.candidate,a.output)
            if failed:
                raise SystemExit(f"unapproved differences: {failed}")
