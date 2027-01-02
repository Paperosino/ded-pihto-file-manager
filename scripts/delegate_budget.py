"""Count reactive bindings, including inherited component roots, in the Qt DOM."""
import json
from pathlib import Path
import re
import sys
from presentation_contracts import QML, objects, parse, require
from style_contracts import check_modules

LIMIT = 12
DEBT = Path("tooling/delegate-debt.json")
CONSTANT = re.compile(r"""(?:"[^"]*"|'[^']*'|true|false|-?[0-9.]+|null|[A-Z]\w+\.[A-Z]\w*)""")


def reactive(bindings):
    keys = []
    for key, group in bindings.items():
        if re.match(r"(?:.*\.)?on[A-Z]", key):
            continue
        for binding in group:
            code = binding["value"].get("code", "").strip()
            if code and not CONSTANT.fullmatch(code):
                keys.append(key)
    return sorted(keys)


def delegate_bindings(base, row):
    # A QML alias is another name for storage, never an expression evaluator.
    # Only skip definitions identified as aliases by Qt, not lookalike RHS text.
    props = {**base.get("propertyDefs", {}), **row["propertyDefs"]}
    merged = {**base.get("bindings", {}), **row["bindings"]}
    return reactive({key: group for key, group in merged.items()
                     if key not in props or not props[key][0]["isAlias"]})


def inspect():
    modules = {p.stem:parse(p) for p in sorted(QML.glob("*.qml"))}
    check_modules(modules)
    rows = {}
    for module, parts in modules.items():
        for parent in objects(parts):
            delegates = [i["value"] for i in parent["bindings"].get("delegate", [])]
            if not delegates and parent["name"] in ("Repeater", "Instantiator"):
                delegates = parent["children"]
            for row in delegates:
                if "name" not in row:
                    ref = row.get("code", "").strip()
                    matches = [node for node in objects(parts)
                               if node["name"] == "Component" and node["idStr"] == ref]
                    require(bool(re.fullmatch(r"[a-z_]\w*", ref)) and len(matches) == 1
                            and len(matches[0]["children"]) == 1,
                            f"{module}: unresolved or ambiguous delegate {ref}")
                    row = matches[0]["children"][0]
                name = row["name"]
                base = modules[name][0] if name in modules else {}
                key = f"{module}/{parent['name']}/{name}"
                number = 1
                while f"{key}/{number}" in rows:
                    number += 1
                key = f"{key}/{number}"
                rows[key] = delegate_bindings(base, row)
                for node in objects([row,base] if base else [row]):
                    for handler in node["bindings"].get("Component.onCompleted", []):
                        code = handler["value"]["code"].strip()
                        require(re.fullmatch(
                                    r"Qt\.callLater\(\w+\)|\{\s*initialized = true;\s*settle\.start\(\);\s*\}",
                                    code,
                                ), f"{key}: review synchronous completion {code}")
    require(len(rows) >= 50, "missing delegate coverage")
    return rows


def verify(rows, debt):
    for key, names in rows.items():
        if len(names) > LIMIT:
            require(names == debt.get(key), f"{key}: {len(names)} > {LIMIT}, {names}")
    require(set(debt)=={k for k,v in rows.items() if len(v)>LIMIT}, "remove stale binding debt")


if __name__ == "__main__":
    rows = inspect()
    if sys.argv[1:] == ["--list"]:
        print(json.dumps({k:v for k,v in rows.items() if len(v)>LIMIT},indent=2))
    else:
        verify(rows, {} if "--strict" in sys.argv else json.loads(DEBT.read_text()))
        print("PASS delegate inventory",len(rows),"over budget",sum(len(v)>LIMIT for v in rows.values()))
