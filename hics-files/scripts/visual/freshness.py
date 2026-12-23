"""Bind a fresh CI capture to exact screen sources, executable and raw PNGs."""
import argparse
import json
from pathlib import Path

from direction import require, sha, sources


def record(run, binary, locale):
    manifest = json.loads((run/"run.json").read_text())
    require(manifest["locale"] == locale and manifest["binary"] == sha(binary),
            "different locale or executable")
    require(manifest.get("qml") == sources(), "missing or changed QML inputs")
    cases = manifest["cases"]
    require(cases and not any(cases.values()), "incomplete capture")
    result = {}
    for case in cases:
        require(case.isidentifier(), "invalid scene")
        frames = sorted((run/case/"frames").glob("*[0-9].png"))
        require(frames and not any(p.is_symlink() for p in frames), "missing PNG for "+case)
        result[case] = {p.name:sha(p) for p in frames}
    return dict(binary=manifest["binary"],locale=locale,qml=manifest["qml"],frames=result)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("run",type=Path)
    parser.add_argument("binary",type=Path)
    parser.add_argument("locale",choices=("en","ru"))
    parser.add_argument("--verify",action="store_true")
    parser.add_argument("--full",action="store_true")
    args = parser.parse_args()
    path = args.run/"freshness.json"
    data = record(args.run,args.binary,args.locale)
    if args.full:
        from run import CASES
        require(set(data["frames"]) == set(CASES)-{"EMPTY","OWNER"}, "incomplete CI scene set")
    if args.verify:
        require(json.loads(path.read_text()) == data, "capture changed before publication")
    else:
        with path.open("x") as f:
            json.dump(data,f,indent=2)
    print("PASS current QML and frame digests", len(data["frames"]),args.locale)
