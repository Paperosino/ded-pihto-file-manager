"""Reject silent removal, unexpected files and unverified visual baseline sets."""
from pathlib import Path
import argparse
import subprocess
from policy import SUITES, configure, mode, stable, trusted

ROOT=Path(__file__).resolve().parents[2]


def check(base, selected=None):
    selected=mode(selected)
    required=stable() if selected=="release" else {}
    library=ROOT/"visual-baselines"
    if library.is_symlink():
        raise ValueError("symlinked baseline root")
    old=subprocess.check_output(["git","-C",ROOT,"ls-tree","-r","--name-only","-z",base,
                                 "--","visual-baselines"]).decode().split("\0")
    previous={Path(p).parts[1] for p in old if p}
    current={d.name for d in library.iterdir()} if library.exists() else set()
    if previous-current:
        raise ValueError(f"baseline removed: {previous-current}")
    missing = {name for name,scopes in required.items() if scopes} - current
    if missing:
        raise ValueError(f"release: missing reference sets {sorted(missing)}")
    verified=[]
    for name in current:
        entry=library/name
        if entry.is_symlink() or not entry.is_dir() or name not in SUITES:
            raise ValueError(f"unexpected catalog {name}")
        for p in entry.rglob("*"):
            if p.is_symlink() or (p.is_file() and p.suffix!=".png"
                                  and p.relative_to(entry).as_posix() not in ("manifest.json","manifest.json.sig")):
                raise ValueError(f"unexpected file: {p}")
        if trusted(entry):
            verified.append(name)
        else:
            changed = subprocess.check_output(["git","-C",ROOT,"diff","--name-only",base,
                                               "--","visual-baselines/"+name])
            if name in previous and changed:
                raise ValueError(f"unverified modification of existing catalog {name}")
            if required.get(name):
                raise ValueError(f"release: missing signature or trust for {name}")
            print(f"INFO: {name} has no verified signature, not treated as an approved baseline")
    print(f"VISUAL {selected}: verified catalogs",sorted(verified) or "none")


if __name__=="__main__":
    parser=argparse.ArgumentParser()
    parser.add_argument("--base",required=True)
    configure(parser)
    args=parser.parse_args()
    check(args.base,args.mode)
