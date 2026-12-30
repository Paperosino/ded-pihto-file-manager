"""Plan and verify flamegraph.pl attachments for the §4 chapter report."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import xml.etree.ElementTree as ET

from major_gate import chapter_rows, load_report

SVG = "{http://www.w3.org/2000/svg}"


def plan(report):
    sha = report["profile"]["sha"]
    rows = chapter_rows(report, sha)
    digest = hashlib.sha256(json.dumps(report, sort_keys=True, allow_nan=False).encode()).hexdigest()
    entries = []
    for row in rows:
        name = row["name"]
        key = hashlib.sha256((digest + name).encode()).hexdigest()
        entries.append(dict(name=name, route=row["route"], file=key + ".svg",
                            title=f"{row['route']} / {sha[:12]} / {key}"))
    return dict(sha=sha, report_sha256=digest, graphs=entries)


SHORT_OPS = frozenset({"undo", "cancel", "memory"})


def inspect(path, title, route=None):
    if path.is_symlink() or not path.is_file():
        raise ValueError(f"expected regular SVG: {path.name}")
    limit = 32 * 1024 * 1024
    with path.open("rb") as stream:
        data = stream.read(limit + 1)
    if len(data) > limit:
        raise ValueError(f"oversized graph: {path.name}")
    root = ET.fromstring(data)
    if root.tag != SVG + "svg" or root.findtext(f"{SVG}text[@id='title']") != title:
        raise ValueError(f"wrong flame graph title: {path.name}")
    frames = root.find(f"{SVG}g[@id='frames']")
    process = rust = False
    if frames is not None:
        for group in frames.findall(SVG + "g"):
            label = group.findtext(SVG + "title", "")
            rect = group.find(SVG + "rect")
            if (rect is not None and float(rect.get("width", "0")) > 0
                    and not label.startswith("all (")
                    and re.fullmatch(r".+ \([1-9][0-9,]* samples?, [0-9.]+%\)", label)):
                process |= label.startswith("chapter_ops (")
                rust |= "hics_fm_" in label or "chapter_ops::" in label
                if route not in SHORT_OPS or (process and rust):
                    return hashlib.sha256(data).hexdigest()
    if route in SHORT_OPS:
        raise ValueError(f"missing sampled chapter_ops workload: {path.name}")
    raise ValueError(f"no sampled frames: {path.name}")


def verify(report, directory):
    manifest = plan(report)
    for entry in manifest["graphs"]:
        entry["sha256"] = inspect(directory / entry["file"], entry["title"], entry["route"])
    return manifest


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("report", type=Path)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--plan", action="store_true")
    mode.add_argument("--verify", type=Path, metavar="SVG_DIRECTORY")
    args = parser.parse_args()
    try:
        report = load_report(args.report)
        result = plan(report) if args.plan else verify(report, args.verify)
    except (OSError, ValueError, KeyError, TypeError, ET.ParseError) as error:
        parser.error(str(error))
    print(json.dumps(result, ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
