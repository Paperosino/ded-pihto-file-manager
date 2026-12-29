"""Local and CI regression suite for the quality controls."""
import datetime as dt
import json
import os
from pathlib import Path
import tempfile
from unittest.mock import patch

import quality_coverage as cov
import quality_health as health
import quality_report as report


def reject(code, fn, *args):
    try:
        fn(*args)
    except ValueError as exc:
        if code in str(exc):
            return
        raise
    raise AssertionError("incorrectly accepted "+code)


def stability(tmp):
    today = dt.date.today()
    (tmp/"owners.toml").write_text(f'''["copy.py"]
owner = "fixture"
ticket = "ISSUE-3"
test = "copy::fills_disk"
priority = "P0"
created = {today}
expires = {today + dt.timedelta(days=3)}
''')
    case = tmp/"copy.py"
    case.write_text("# @flaky(ISSUE-3)")
    records = health.roster(tmp)
    health.gate("test copy::regular ... ok",records)
    reject("TEST-140",health.gate,"test copy::fills_disk ... ok",records)
    reject("TEST-140",health.gate,"test @flaky(ISSUE-3) ... ok",{})
    case.write_text("# no issue")
    reject("TEST-140",health.roster,tmp)
    print("PASS TEST-140")
    health.first_attempt({"GITHUB_RUN_ATTEMPT":"1"})
    reject("TEST-141",health.first_attempt,{"GITHUB_RUN_ATTEMPT":"2"})
    print("PASS TEST-141")
    a = health.parse("test a ... ok\ntest b ... FAILED\ntest c ... FAILED")
    child = health.parse("test child ... FAILED\ntest child ... ok")
    assert child == {"child":False}, f"quality fixture {child!r}"
    b = dict(a,b=True)
    s = health.classify([a,b,b])
    assert s == dict(total=3,flaky=["b"],failed=["c"]), f"quality fixture {s!r}"
    reject("TEST-143",health.classify,[a,b])
    reject("TEST-143",health.classify,[a,b,{"a":True}])
    correct = dict(total=100,flaky=[])
    assert "1/1903" in health.weekly([s,s]+[correct]*19), f"quality fixture {health.weekly([s,s]+[correct]*19)!r}"
    assert "OVER BUDGET" in health.weekly([s]), f"quality fixture {health.weekly([s])!r}"
    print("PASS TEST-143")


def coverage_preflight(tmp):
    tools = tmp / "bin"
    tools.mkdir()
    with patch.dict(os.environ, {"QUALITY_RUSTUP_HOME": str(tmp)}), \
            patch.object(cov.subprocess, "check_output") as query:
        query.return_value = "rustc 1.99.0 (b940084d7 2026-09-28)"
        reject("TEST-151", cov.coverage_tools)
        version = "rustc 1.103.0-nightly (7e1da703d 2026-12-22)"
        for name in ("llvm-profdata", "llvm-cov"):
            path = tools / name
            path.touch(mode=0o600)
            query.side_effect = [version, str(tmp / "lib")]
            reject("TEST-151", cov.measure, tmp / "unavailable")
            if (tmp / "unavailable").exists():
                raise AssertionError("coverage started without executable " + name)
            path.chmod(0o700)
        query.side_effect = [version, str(tmp / "lib")]
        env, resolved = cov.coverage_tools()
        if (resolved != tools or env["RUSTUP_HOME"] != str(tmp)
                or env["RUSTUP_TOOLCHAIN"] != "nightly-2026-12-23"):
            raise AssertionError("wrong coverage toolchain")


def coverage(tmp):
    path = tmp/"crates/hics-fm-core/src/lib.rs"
    path.parent.mkdir(parents=True)
    path.write_text("fn keep() {}\n#[cfg(test)]\nmod tests { fn helper() {} }\n")
    data = [f"SF:{path}","DA:1,1","DA:3,1","BRDA:1,0,1,1","BRDA:1,0,2,-","BRDA:3,0,0,1",
            f"SF:{path.with_name('ffi_stub.rs')}","DA:10,1",
            f"SF:{path.parent}/generated/cxx.rs","DA:4,1"]
    raw = [str(path)+":\n","  1|  1.04k|fn keep() {}\n","  |  Branch (1:1): [True: 1, False: 0]\n",
           "  |  Branch (1:2): [Folded, False: 0]\n","  |  Branch (2:1): [Folded - Ignored]\n"]
    assert cov.counts(cov.source_records(raw),tmp,lambda _:set())["hics-fm-core/branches"] == [1,3], f"quality fixture {raw!r}"
    with path.open("a") as source:
        source.write("#[cfg(test)]\nmod boundaries;\n")
    data.extend([f"SF:{path.with_name('boundaries.rs')}", "DA:5,1"])
    metrics = cov.counts(data,tmp,lambda path:{2,3})
    assert metrics == {"hics-fm-core/lines":[1,1],"hics-fm-core/branches":[1,2]}, f"quality fixture {metrics!r}"
    try:
        import tree_sitter_rust
    except ImportError:
        pass
    else:
        assert cov.counts(data,tmp)==metrics, f"quality fixture {data!r}"
    reasons = (cov.ROOT/"docs/qa/coverage-exclusions.md").read_text()
    cov.exclusions(reasons)
    for name in ("generated","cfg(test)","ffi-stubs"):
        reject("TEST-152",cov.exclusions,reasons.replace(name,"missing"))
    print("PASS TEST-152")
    reject("TEST-153",cov.exclusions,reasons.replace("uncovered","missing"))
    print("PASS TEST-153")
    key = "hics-fm-core/lines"
    previous = {f"hics-fm-{crate}/{kind}":[82,100] for crate in ("core","ops") for kind in ("lines","branches")}
    for manifest in (cov.ROOT/"crates").glob("hics-fm-*/Cargo.toml"):
        previous.setdefault(manifest.parent.name+"/lines",[70,100])
    reject("TEST-151",cov.complete,{k:v for k,v in previous.items() if "vfs" not in k})
    reject("TEST-151",cov.validate,metrics)
    reject("TEST-151",cov.validate,previous | {key:[1,0]})
    cov.validate(previous)
    print("PASS TEST-151")
    current = previous | {key:[80,100]}
    cov.compare(current,current,True,"",(1,0,0))
    reject("TEST-150",cov.compare,current,previous,True)
    low = previous | {key:[7999,10000]}
    reject("TEST-150",cov.compare,low,low,True,"",(1,0,0))
    print("PASS TEST-150")
    cov.compare(current,previous)
    reject("TEST-154",cov.compare,low,previous)
    cov.compare(low,previous,False,key+" regression from unsupported disk fixture")
    print("PASS TEST-154")
    source = tmp/"outcomes.json"
    baseline = dict(scenario="Baseline",summary="Success")
    case = dict(scenario={"Mutant":{"package":cov.CORE}},summary="CaughtMutant")
    raw = dict(outcomes=[baseline,case],total_mutants=1,caught=1,timeout=0,missed=0,unviable=0,end_time="end")
    source.write_text(json.dumps(raw))
    result = cov.mutants(source)
    source.write_text(json.dumps(raw | dict(end_time=None)))
    reject("TEST-029",cov.mutants,source)
    source.write_text(json.dumps(raw | dict(outcomes=[baseline | dict(summary="Failure"),case])))
    reject("TEST-029",cov.mutants,source)
    print("PASS TEST-029")
    source.write_text(json.dumps(raw | dict(caught=0,missed=1)))
    reject("TEST-155",cov.mutants,source)
    text = cov.summary(previous,result)
    assert key in text and "Core caught 1" in text, f"quality fixture {text!r}"
    card = dict(current=dict(metrics=current,commit="head",mutation=result),
                previous=dict(metrics=previous,commit="base"))
    body = "\x60\x60\x60hics-coverage\n"+json.dumps(card)+"\n\x60\x60\x60"
    import contextlib
    import io
    with contextlib.redirect_stdout(io.StringIO()), contextlib.ExitStack() as stack:
        stack.enter_context(patch.dict(os.environ, GITHUB_STEP_SUMMARY=""))
        report.verify_pair(body,"base","head")
    reject("TEST-154",report.verify_pair,body,"base","stale")
    measured = json.loads((cov.ROOT/"docs/qa/quality-20261223.json").read_text())
    cov.validate(measured["metrics"])
    for run in (measured, measured["before_stem_test"], measured["before_stem_test"]["before_elision_fix"]):
        mutation = run["mutation"]
        assert sum(mutation.values()) == 112 and mutation["missed"] == len(run["missed"]), f"quality fixture {mutation!r}"
        assert "Core caught " + str(mutation["caught"]) in cov.summary(run["metrics"],mutation), f"quality fixture {mutation!r}"
    print("PASS TEST-155")


if __name__=="__main__":
    with tempfile.TemporaryDirectory() as tmp:
        coverage_preflight(Path(tmp))
    with tempfile.TemporaryDirectory() as tmp:
        stability(Path(tmp))
        coverage(Path(tmp))
