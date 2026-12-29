"""Branch and line counts for production Rust source, with explicit denominators."""
from collections import Counter, defaultdict
from fractions import Fraction
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tomllib

from review_policy import require

ROOT = Path(__file__).resolve().parents[1]
CORE = "hics-fm-core"
OPS = "hics-fm-ops"
NIGHTLY = "nightly-2026-12-23"


def test_lines(path):
    from tree_sitter import Language, Parser
    import tree_sitter_rust
    source = path.read_bytes()
    if b"@generated" in source[:300]:
        return None
    ast = Parser(Language(tree_sitter_rust.language())).parse(source)
    hidden = set()
    todo = [ast.root_node]
    while todo:
        node = todo.pop()
        if node.type == "attribute_item":
            text = re.sub(rb"\s+",b"",node.text)
            if text in (b"#[cfg(test)]",b"#[test]") or text.startswith(b"#[tokio::test"):
                item = node.next_named_sibling
                while item and item.type in {"attribute_item","line_comment","block_comment"}:
                    item = item.next_named_sibling
                require(item is not None, "TEST-152", str(path))
                hidden.update(range(node.start_point.row+1,item.end_point.row+2))
                continue
        todo.extend(node.named_children)
    return hidden


def test_modules(root):
    """External cfg(test) modules can have arbitrary filenames."""
    files = set()
    pattern = re.compile(r'(?m)^\s*#\[cfg\(test\)\]\s*(?:#\[path\s*=\s*"([^"]+)"\]\s*)?'
                         r'(?:pub(?:\(crate\))?\s+)?mod\s+(\w+)\s*;')
    for path in (root/"crates").glob("*/src/**/*.rs"):
        base = path.parent if path.stem in {"lib","main","mod"} else path.parent/path.stem
        for override, name in pattern.findall(path.read_text()):
            if override:
                files.add((path.parent/override).resolve())
            else:
                files.update((base/(name+".rs"),base/name/"mod.rs"))
    return files


def counts(lines,root=ROOT,mask=test_lines):
    values = defaultdict(dict)
    modules = test_modules(root)
    excluded = {}
    file = None
    for line in lines:
        if line.startswith("SF:"):
            file = None
            path = (root/line[3:].strip()).resolve()
            if path.suffix != ".rs" or path in modules or not path.is_relative_to(root/"crates"):
                continue
            rel = path.relative_to(root/"crates")
            if len(rel.parts)<3 or rel.parts[1]!="src":
                continue
            crate = rel.parts[0]
            if (crate in {"hics-fm-testkit","hics-fm-test-fs"} or "tests" in rel.parts
                    or "generated" in rel.parts or rel.stem in {"tests","test_support","ffi_stub","ffi_stubs"}
                    or rel.stem.endswith(("_tests","_test","_stub"))):
                continue
            if path not in excluded:
                excluded[path] = mask(path)
            if excluded[path] is not None:
                file = path
            continue
        if not file or not line.startswith(("DA:","BRDA:")):
            continue
        key = line.strip().split(":",1)[1].split(",")
        if int(key[0]) in excluded[file]:
            continue
        branch = line.startswith("BRDA:")
        metric = "branches" if branch else "lines"
        point = (file,*key[:3 if branch else 1])
        hit = key[3 if branch else 1]
        scores = values[crate,metric]
        scores[point] = scores.get(point,False) or (hit != "-" and int(hit)>0)
    return {f"{crate}/{metric}":[sum(points.values()),len(points)]
            for (crate,metric),points in sorted(values.items())
            if metric=="lines" or crate in (CORE,OPS)}


def source_records(stream):
    """Emit hit flags by location, unioning duplicate monomorphizations."""
    for line in stream:
        if line.startswith("/") and line.endswith(":\n"):
            yield "SF:"+line[:-2]
        elif match := re.match(r"^ *(\d+)\| *([0-9.]+[a-zA-Z]?)\|",line):
            yield f"DA:{match[1]},{int(match[2]!='0')}"
        elif line.startswith("  |  Branch (") and "Folded - Ignored" not in line:
            branch = re.fullmatch(r"  \|  Branch \((\d+):(\d+)\): \[(?:True: ([\d.]+\w?)|Folded), (?:False: ([\d.]+\w?)|Folded)\]\n",line)
            require(branch,"TEST-151","unrecognized branch format")
            for side,value in enumerate(branch.groups()[2:]):
                if value is not None:
                    yield f"BRDA:{branch[1]},{branch[2]},{side},{int(value!='0')}"


def coverage_tools():
    env = dict(os.environ, RUSTUP_TOOLCHAIN=NIGHTLY)
    if os.getenv("QUALITY_RUSTUP_HOME"):
        env["RUSTUP_HOME"] = os.environ["QUALITY_RUSTUP_HOME"]
    compiler = env.get("RUSTC") or env.get("CARGO_BUILD_RUSTC") or "rustc"
    version = subprocess.check_output([compiler, "--version"], text=True, env=env, cwd=ROOT)
    require(version.startswith("rustc 1.103.0-nightly (7e1da703d "), "TEST-151",
            f"expected {NIGHTLY}, got {version.strip()}")
    rust = Path(subprocess.check_output([compiler, "--print", "target-libdir"],
                                        text=True, env=env, cwd=ROOT).strip())
    tools = rust.parent / "bin"
    for name in ("llvm-profdata", "llvm-cov"):
        tool = tools / name
        require(tool.is_file() and os.access(tool, os.X_OK), "TEST-151",
                f"{NIGHTLY} requires llvm-tools, missing executable {tool}")
    return env, tools


def measure(out):
    env, tools = coverage_tools()
    out.mkdir(parents=True,exist_ok=False)
    profiles = out/"raw"
    profiles.mkdir()
    target = os.environ["QUALITY_TARGET"]
    # Instrumented helpers compete for the same disk and short product deadlines.
    # Keep production timeouts and execute one instrumented case at a time.
    env.update(CARGO_TARGET_DIR=target, RUST_TEST_THREADS="1",
               RUSTFLAGS="-Cinstrument-coverage -Zcoverage-options=branch",
               LLVM_PROFILE_FILE=str(out/"build-%p-%m.profraw"))
    cargo = ["cargo","test","--workspace","--locked","--offline","--lib","--tests"]
    build = subprocess.check_output(cargo+["--no-run","--message-format=json"],cwd=ROOT,env=env,text=True)
    objects = sorted({m["executable"] for m in map(json.loads,build.splitlines())
                      if m.get("executable") and m["profile"]["test"]})
    require(objects,"TEST-151","empty workspace")
    env["LLVM_PROFILE_FILE"] = str(profiles/"%p-%m.profraw")
    # env_clear in CLI subprocess tests restores LLVM's default filename.
    def local_profiles():
        return set((ROOT/"crates").glob("*/default_*.profraw"))
    before = local_profiles()
    try:
        subprocess.run(cargo,cwd=ROOT,env=env,check=True)
    finally:
        for path in local_profiles()-before:
            if re.fullmatch(r"default_[0-9_]+\.profraw",path.name) and not path.is_symlink():
                shutil.move(path,profiles/(path.parent.name+"-"+path.name))
    profile = out/"coverage.profdata"
    subprocess.run([tools/"llvm-profdata","merge","-sparse",profiles,"-o",profile],check=True)
    report = out/"annotated.txt"
    diagnostic = out/"llvm.log"
    with report.open("wb") as stream, diagnostic.open("wb") as log:
        subprocess.run([tools/"llvm-cov","show","-dump","-show-branches=count","-show-instantiations=false",
                        "-use-color=false","-num-threads=2","-instr-profile",profile,
                        "-ignore-filename-regex",r"/(\.cargo|rustc|vendor|target-[^/]+)/",objects[0],
                        *[part for obj in objects[1:] for part in ("-object",obj)]],stdout=stream,stderr=log,check=True)
    with diagnostic.open(errors="replace") as log:
        for line in log:
            if line.startswith("hash-mismatch:"):
                require("hics_fm" not in line and "hics-fm" not in line,
                        "TEST-151","unmatched project profile")
    with report.open() as stream:
        metrics = counts(source_records(stream))
    complete(metrics)
    return metrics


def complete(metrics):
    validate(metrics)
    expected = {p.parent.name+"/lines" for p in (ROOT/"crates").glob("hics-fm-*/Cargo.toml")
                if p.parent.name not in {"hics-fm-testkit","hics-fm-test-fs"}}
    require(expected <= metrics.keys(),"TEST-151","missing production crate")


def validate(metrics):
    required = {f"{name}/{kind}" for name in (CORE,OPS) for kind in ("lines","branches")}
    require(required <= metrics.keys(),"TEST-151","incomplete line or branch data")
    for key,(hits,total) in metrics.items():
        require(re.fullmatch(r"hics-fm-[a-z0-9-]+/(branches|lines)",key), "TEST-151", "unknown metric")
        require(type(hits) is int and type(total) is int and 0<=hits<=total and total>0,"TEST-151",key)


def percent(pair):
    return 100*Fraction(*pair)


def compare(current, previous, release=False, note="", version=(0,1,0)):
    validate(current)
    validate(previous)
    require(previous.keys() <= current.keys(),"TEST-151","removed metrics")
    for key,base in previous.items():
        drop = percent(base)-percent(current[key])
        if release and key.startswith(CORE+"/"):
            require(drop<=0,"TEST-150","release regression "+key)
        if not release and drop>2:
            require(len(note.strip())>=30 and key in note,"TEST-154","explain regression "+key)
    if release and version>=(1,0,0):
        for kind, floor in (("lines",80),("branches",70)):
            require(percent(current[CORE+"/"+kind])>=floor,"TEST-150","core "+kind)


def mutants(report):
    raw = json.loads(report.read_text())
    require(raw["end_time"] and raw["outcomes"][0]["scenario"]=="Baseline"
            and raw["outcomes"][0]["summary"]=="Success","TEST-029","invalid baseline")
    cases = raw["outcomes"][1:]
    require(all(v["scenario"]["Mutant"]["package"]==CORE for v in cases),
            "TEST-029","non-core mutant in report")
    totals = Counter(v["summary"] for v in cases)
    for name,label in (("caught","CaughtMutant"),("missed","MissedMutant"),
                       ("timeout","Timeout"),("unviable","Unviable")):
        require(totals[label]==raw[name],"TEST-155","inconsistent "+name)
    n = raw["total_mutants"]
    require(n == len(raw["outcomes"])-1 and n == sum(raw[k] for k in ("caught","missed","timeout","unviable"))
            and raw["caught"]+raw["missed"]>0, "TEST-155","incomplete mutation run")
    return {key:raw[key] for key in ("caught","missed","timeout","unviable")}


def summary(metrics, mutation):
    validate(metrics)
    score = 100*mutation["caught"]/(mutation["caught"]+mutation["missed"])
    lines = ["## Rust coverage and core mutations",
             f"Core caught {mutation['caught']}, missed {mutation['missed']}, timed out {mutation['timeout']}, "
             f"unviable {mutation['unviable']}. Score {score:.2f}% (target 60%).",
             "", "| Metric | Covered / measured | Percent |","|---|---:|---:|"]
    for k,v in sorted(metrics.items()):
        lines.append(f"| {k} | {v[0]} / {v[1]} | {float(percent(v)):.2f}% |")
    return "\n".join(lines)+"\n"


def exclusions(text):
    for key in ("generated","cfg(test)","ffi-stubs","uncovered"):
        require(any(row.startswith("- "+key+" — ") and len(row)>55 for row in text.splitlines()),
                "TEST-153" if key=="uncovered" else "TEST-152","missing rationale "+key)


if __name__ == "__main__":
    if sys.argv[1:] == ["--check-tools"]:
        try:
            coverage_tools()
        except (ValueError, OSError, subprocess.CalledProcessError) as error:
            sys.exit(str(error))
        sys.exit(0)
    exclusions((ROOT/"docs/qa/coverage-exclusions.md").read_text())
    out = Path(sys.argv[1]).resolve()
    metrics = measure(out)
    version = tomllib.loads((ROOT/"Cargo.toml").read_text())["workspace"]["package"]["version"]
    sha = subprocess.check_output(["git","rev-parse","HEAD"],text=True,cwd=ROOT).strip()
    (out/"coverage.json").write_text(json.dumps(dict(metrics=metrics,version=version,commit=sha),indent=2)+"\n")
