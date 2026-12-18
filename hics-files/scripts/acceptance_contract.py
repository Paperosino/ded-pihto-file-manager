"""Portable receipt validation. No subprocess supplied by a matrix is ever executed."""
import hashlib
import json
from pathlib import Path
import re
import subprocess

RECEIPTS = "docs/implementation/acceptance"
MATRIX = "docs/implementation/audits/criteria"
HEX = re.compile(r"[0-9a-f]{64}")
OWNER = {"REQ-META-077", "REQ-META-079"}
GUI = re.compile(r"\b(gui|qml|ui|pointer|dialog|viewport|toolbar)\b|интерфейс|мышью|диалог|кнопк|видим.*отч[её]т", re.I)
COMMON = ("requirements", "format", "clippy", "workspace", "build")
STATIC = ("fields", "hierarchy", "contrast", "motion", "translations")
SCENES = ("capture", "audit", "product", "frames")
ACL = ("pointer", "revisions")
ANIMATION = ("normal", "reduced")
PROBE = re.compile(r"gui:[A-Z][A-Z_]*|rust:hics-fm-[a-z0-9-]+:[a-zA-Z0-9_:]+|copy-order|mime-lazy|contrast|motion|script:[a-z0-9-]+")


def digest(value):
    return hashlib.sha256(json.dumps(value, sort_keys=True, ensure_ascii=False,
                                     separators=(",", ":")).encode()).hexdigest()


def required_ids(current, base):
    old, new = base.matrices(), current.matrices()
    prior_receipts = base.matrices(RECEIPTS)
    receipts = current.matrices(RECEIPTS)
    for name in prior_receipts - receipts:
        if current.rows.get(name[:-5],{}).get("status")=="met":
            raise ValueError(f"{name}: removed acceptance receipt")
    result = []
    for key, row in current.rows.items():
        if row["status"] != "met":
            continue
        def claim(r):
            return {k:v for k,v in r.items() if k != "line"}
        filename=key+".json"
        if filename in receipts and (filename not in prior_receipts or
                current.read(f"{RECEIPTS}/{filename}") != base.read(f"{RECEIPTS}/{filename}")):
            result.append(key)
        elif claim(row) != claim(base.rows.get(key, {})):
            result.append(key)
        elif key+".json" in new:
            path = f"{MATRIX}/{key}.json"
            if key+".json" not in old or current.read(path) != base.read(path):
                result.append(key)
    return sorted(result)


def sources(snapshot, root):
    """Match working contents to the exact index/commit, including new nonignored files."""
    def git(*args):
        return subprocess.check_output(["git", *args], cwd=root)
    def relevant(name):
        return not name.startswith("docs/") or name.startswith("docs/implementation/visual-reviews/")
    records = {}
    if snapshot.ref is None:
        for raw in git("ls-files", "-z", "--cached", "--others", "--exclude-standard").split(b"\0"):
            name = raw.decode()
            if not name or not relevant(name):
                continue
            path = root/name
            if path.is_symlink():
                raise ValueError(f"unverified symlink {name}")
            if not path.exists():
                continue
            content = path.read_bytes()
            header = f"blob {len(content)}\0".encode()
            algo = "sha256" if len(snapshot.object_format) == 64 else "sha1"
            records[name] = [100755 if path.stat().st_mode & 0o100 else 100644,
                             hashlib.new(algo, header+content).hexdigest()]
    else:
        entries = git("ls-files", "--stage", "-z") if snapshot.ref == "" else git("ls-tree", "-r", "-z", snapshot.ref, "--", ".")
        for record in entries.split(b"\0"):
            if not record:
                continue
            meta, raw = record.split(b"\t", 1)
            name = raw.decode()
            if not relevant(name):
                continue
            mode, second, third = meta.decode().split()
            if mode not in ("100644", "100755") or (snapshot.ref == "" and third != "0"):
                raise ValueError(f"unsupported index entry {name}")
            records[name] = [int(mode),second if snapshot.ref == "" else third]
    return records


def inputs(snapshot, root):
    if not hasattr(snapshot, "_acceptance"):
        snapshot.object_format = subprocess.check_output(["git","rev-parse","HEAD"], cwd=root).strip()
        snapshot._acceptance = sources(snapshot,root)
    return snapshot._acceptance


def changes(current,base,root):
    now, old = inputs(current,root), inputs(base,root)
    return sorted(k for k in now.keys() | old.keys() if now.get(k)!=old.get(k))


def probes(key, matrix, strict=True):
    result = set()
    for i, item in enumerate(matrix["criteria"],1):
        if item["verdict"] != "PASS":
            continue
        names = item.get("probes", [])
        if not isinstance(names,list) or any(not isinstance(n,str) or not PROBE.fullmatch(n) for n in names):
            raise ValueError(f"{key} criterion {i}: invalid probes")
        if strict and not names:
            raise ValueError(f"{key} criterion {i}: add probes to PASS before acceptance")
        context = " ".join(item.get(k,"") for k in ("condition","route","check"))
        if strict and GUI.search(context) and not any(n.startswith("gui:") for n in names):
            raise ValueError(f"{key} criterion {i}: GUI evidence needs a product scenario")
        result.update(names)
    return result


def plan(key, matrix, paths, strict=True):
    names=probes(key,matrix,strict)
    cases={n[4:] for n in names if n.startswith("gui:")}
    names.update({
        "REQ-UX-009": ("script:ux009-network",),
        "REQ-OPS-133": ("script:progress",),
        "REQ-OPS-134": ("script:long-pause","script:long-cancel"),
        "REQ-OPS-147": ("script:interprogram",),
        "REQ-META-101": ("script:interprogram",),
    }.get(key,()))
    if key in OWNER:
        cases.add("OWNER")
        names.add("copy-order")
    if key=="REQ-META-101":
        names.add("mime-lazy")
        cases.add("PROPERTIES")
    if key=="REQ-META-019":
        cases.update(("ACL","DEFAULT"))
    # Cross-screen smoke for shared changes belongs to GUI contracts only.
    # A sibling dialog touched on a long comparison branch is not a dependency.
    if cases and any(p.startswith(("qml/","i18n/","crates/hics-fm-qt/","data/fonts/")) for p in paths):
        cases.add("VIEWS")
    stages=list(COMMON)
    stages.extend(sorted(n for n in names if not n.startswith("gui:")))
    if cases:
        stages.extend(STATIC+SCENES)
        if cases & {"ACL","DEFAULT"} or any(p.endswith(("Theme.qml","ToolbarButton.qml")) for p in paths):
            stages.extend(ACL)
        if any(p.endswith(("Theme.qml","Motion.qml","ToolbarButton.qml")) for p in paths):
            stages.extend(ANIMATION)
    return dict(stages=list(dict.fromkeys(stages)),cases=sorted(cases))


def identity(current,key,root):
    row={k:v for k,v in current.rows[key].items() if k!="line"}
    return dict(id=key, schema=2, sources=digest({k:v for k,v in inputs(current,root).items() if k!="AGENTS.md"}), requirement=digest(row),
                matrix=digest(current.load(f"{MATRIX}/{key}.json")),spec=digest(current.anchor(key)))


def validate(receipt, expected, required):
    if any(receipt.get(k)!=v for k,v in expected.items()):
        raise ValueError("stale acceptance receipt: source, registry, spec or criteria changed")
    if receipt.get("mode") not in ("development","review","release") or not re.fullmatch(r"[a-f0-9]{40}|[a-f0-9]{64}",receipt.get("base","")):
        raise ValueError("invalid mode or base revision")
    if receipt.get("status")!="PASS" or not HEX.fullmatch(receipt.get("binary","")):
        raise ValueError("missing successful build")
    if expected.get("schema")==2 and not all(HEX.fullmatch(receipt.get(k,"")) for k in ("cli","environment")):
        raise ValueError("missing CLI or environment fingerprint")
    for stage in required["stages"]:
        item=receipt["steps"][stage]
        if item.get("exit")!=0 or item.get("status")!="PASS" or not HEX.fullmatch(item.get("log","")):
            raise ValueError(f"incomplete acceptance stage {stage}")
    for case in required["cases"]:
        frame=receipt["frames"][case]
        path=Path(frame["path"])
        if ".." in path.parts or path.parts[:2]!=(case,"frames") or path.suffix!=".png":
            raise ValueError(f"{case}: invalid frame path")
        if not HEX.fullmatch(frame["png"]) or len(frame["observation"].strip())<20:
            raise ValueError(f"{case}: missing reviewed frame")
        if case=="OWNER" and frame.get("visible")!=["ownerDenied","specialBitsCleared"]:
            raise ValueError("OWNER: no rendered warning proof")


def check_receipt(current,key,root,needed):
    receipt=current.load(f"{RECEIPTS}/{key}.json")
    validate(receipt,identity(current,key,root),needed)
    return receipt


def archived(current, key, root):
    """Only sealed, committed evidence; never a source of local cache hits."""
    import work_guard
    import agent_work as work
    if current.ref not in (None,""):
        return False
    head = work.Snapshot(work.revision("HEAD"))
    if inputs(current,root)!=inputs(head,root):
        return False
    path=f"{RECEIPTS}/{key}.json"
    if key+".json" not in head.matrices(RECEIPTS) or current.read(path)!=head.read(path):
        return False
    for name in reversed(work_guard.session_names(head)):
        journal=f"{work_guard.SESSIONS}/{name}"
        body=head.read(journal)
        if work_guard.active(body) or key not in work_guard.cohort(body,head.rows):
            continue
        sha=work.git("log","-1","--format=%H","HEAD","--",journal).strip()
        sealed=work.Snapshot(sha)
        if key+".json" not in sealed.matrices(RECEIPTS) or sealed.read(path)!=current.read(path):
            return False
        then,now=identity(sealed,key,root),identity(current,key,root)
        if any(then[k]!=now[k] for k in ("requirement","spec","matrix")):
            return False
        start=re.search(r"^База Git — ([0-9a-f]{40,64})$",body,re.M)
        if not start:
            return False
        work.git("merge-base","--is-ancestor",start[1],sha)
        original=work.Snapshot(start[1])
        needed=plan(key,sealed.load(f"{MATRIX}/{key}.json"),changes(sealed,original,root))
        proof=check_receipt(sealed,key,root,needed)
        if "revisions" in needed["stages"] and proof["base"]!=start[1]:
            return False
        print("ARCHIVED",key,sha,"historical only; CI replays current sources")
        return True
    return False


def gate(current,base,root):
    ids=required_ids(current,base)
    if not ids:
        return
    paths=changes(current,base,root)
    errors=[]
    for key in ids:
        try:
            needed=plan(key,current.load(f"{MATRIX}/{key}.json"),paths)
            try:
                receipt=check_receipt(current,key,root,needed)
            except (ValueError,KeyError):
                if archived(current,key,root):
                    continue
                raise
            if "revisions" in needed["stages"] and receipt["base"]!=base.ref:
                raise ValueError("revision comparison changed")
        except (ValueError,TypeError,AttributeError,KeyError,OSError,subprocess.CalledProcessError) as exc:
            errors.append(f"{key}: {exc}. Run python3 -B scripts/acceptance.py --requirements {key}")
    if errors:
        raise ValueError("\n".join(errors))
    print("PASS receipts:",*ids)
