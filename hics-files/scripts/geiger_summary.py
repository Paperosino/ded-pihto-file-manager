"""Summarize dependency scan, keeping missing metrics distinct from safe code."""
import json
from pathlib import Path
import sys
from review_policy import require


def risk(report):
    rows = []
    for entry in report["packages"]:
        ident = entry["package"]["id"]
        if ident["name"].startswith("hics-fm-"):
            continue
        block = entry["unsafety"]["used"]
        values = [block[k]["unsafe_"] for k in ("functions","methods","exprs","item_impls","item_traits")]
        require(all(type(x) is int and x>=0 for x in values),"SEC-125","invalid counter")
        rows.append((sum(values),ident["name"],ident["version"]))
    require(rows,"SEC-125","empty dependency assessment")
    return dict(measured=len(rows),with_unsafe=sum(x>0 for x,_,_ in rows),
                missing=len(report["packages_without_metrics"]),
                unscanned_files=len(report["used_but_not_scanned_files"]),
                priorities=sorted(rows,reverse=True)[:12])


if __name__=="__main__":
    result = risk(json.loads(Path(sys.argv[1]).read_text()))
    print("### Dependency unsafe review")
    print("Measured {measured}, with unsafe items {with_unsafe}, missing {missing}, "
          "unscanned files {unscanned_files}. Missing data requires manual review.".format(**result))
    for count,name,version in result["priorities"]:
        print(f"- {name} {version} — {count} used unsafe items")
