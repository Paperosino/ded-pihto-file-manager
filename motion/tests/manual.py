"""Run independent processes on the same virtual clock without timing sleeps."""
import json
from pathlib import Path
import subprocess
import sys
import tempfile


def case(name, events, **expect):
    return dict(schema=1, scene=name, seed=42, clock="manual",
                events=[dict(ms=t, key="file-" + key, action=a) for t, key, a in events],
                expect=dict(atMs=1700, activeChannels=0, **expect))


def scenarios():
    yield json.loads((Path(__file__).parent.parent / "lab/reverse.json").read_text())
    choose = [(0,"A","choose"), (90,"B","choose"), (180,"C","choose")]
    yield case("preview", choose + [(280,"C","reply"), (370,"A","reply"), (460,"B","reply")],
               key="file-C", result="C")
    yield case("menu", choose + [(480,"C","enter")], calls=1, result="C")
    yield case("layout", [(0,"B","select b"), (90,"B","list + sort"), (260,"B","grid + sort")],
               selected="B", list=False)
    yield case("remove", [(0,"A","open"), (68,"A","remove a")], removed=True, expanded=True)
    yield case("scroll", [(0,"A","open"), (550,"A","scroll"), (700,"A","close")], expanded=False)
    yield case("resize", [(0,"A","narrow"), (100,"A","panel"), (220,"A","wide")], width=900)
    yield case("access", [(0,"A","open"), (350,"A","request"), (600,"A","esc"), (850,"A","esc")], depth=0)
    yield case("load", [(0,"A","load"), (250,"A","cancel"), (500,"A","reply")], cancelled=True, result="")
    yield case("grab", [(0,"A","grab"), (150,"A","move"), (400,"A","lose grab")], calls=0, position=0)
    yield case("copy", [(0,"A","copy"), (220,"A","pause"), (420,"A","hide"), (650,"A","error")],
               visibleError=True)
    yield case("burst", [(i*1000//30,"A","close" if i%2 else "open") for i in range(30)]
               + [(1000,"A","off")], off=True, calls=30)


def check(condition, message):
    if not condition:
        raise ValueError(message)


def reject_defect(name, states, broken, predicate):
    """Run the same oracle on live observations and an isolated faulty double."""
    check(predicate(*states), "live regression: " + name)
    check(not predicate(*broken), "undetected fault: " + name)
    print("detected", name)


def controls(scene, events):
    def at(action):
        matches = [e["state"] for e in events if e["action"] == action]
        check(len(matches) == 1, (scene, action))
        return matches[0]

    if scene == "reverse":
        prior, current = at("before Close"), at("Close")
        check(current["resetV"] == 0, "reset control retained velocity")
        reject_defect("velocity-reset", (prior, current),
                      (prior, dict(current, v=current["resetV"])),
                      lambda a, b: abs(a["v"]) > 1 and abs(a["v"] - b["v"]) < .001)
    elif scene == "preview":
        accepted = at("Reply C")
        for key in ("A", "B"):
            late = at("Reply " + key)
            reject_defect("stale-reply-" + key, (accepted, late),
                          (accepted, dict(late, result=key)),
                          lambda a, b: a["result"] == b["result"] == b["key"] == "C")
    elif scene == "layout":
        sorted_row = at("List + sort")
        reject_defect("wrong-key", (sorted_row,), (dict(sorted_row, selected="A"),),
                      lambda row: row["key"] == row["selected"] == "B")
    elif scene == "menu":
        prior, current = at("before Enter"), at("Enter")
        reject_defect("double-action", (prior, current),
                      (prior, dict(current, calls=current["calls"] + 1)),
                      lambda a, b: a["calls"] == 0 and b["calls"] == 1 and b["result"] == "C")


def verify(root):
    source = root / "input.json"

    def run(spec, name, code=0):
        raw = json.dumps(spec).encode()
        source.write_bytes(raw)
        output = root / name
        proc = subprocess.run([sys.argv[1], "--scenario", source, "--output", output],
                              stderr=subprocess.PIPE, timeout=10)
        check(proc.returncode == code, (spec["scene"], code, proc.returncode, proc.stderr))
        check(source.read_bytes() == raw, "input changed")
        if code in (0, 5):
            report = json.loads(output.read_text())
            check(report["passed"] == (code == 0), "wrong verdict")
            return report
        if code != 4:
            check(not output.exists(), "unexpected output")

    for spec in scenarios():
        scene = spec["scene"]
        a = run(spec, scene + "-1")
        b = run(spec, scene + "-2")
        check(a == b, scene + " diverged")
        events = a["events"]
        controls(scene, events)
        check([e["ms"] for e in events if e["action"].startswith("before ")]
              == [e["ms"] for e in spec["events"]], scene)
        check([e["input"] for e in events if "input" in e] == spec["events"], scene)
        check(events[-1]["ms"] == spec["expect"]["atMs"], "incorrect virtual end time")
        if scene == "reverse":
            check(len({tuple(e["state"]["rect"]) for e in events}) > 15, "static geometry")
            other = run(dict(spec, seed=123), "other")
            check([e["ms"] for e in events] != [e["ms"] for e in other["events"]], "unused seed")
        if scene == "grab":
            check(any(e["state"]["position"] > .5 for e in events), "no drag")
        print(scene, len(events), "identical samples")

    spec = next(scenarios())
    wrong = run(dict(spec, expect=dict(spec["expect"], expanded=False)), "mismatch", 5)
    check(wrong["mismatches"] == ["expanded"], "missing failure")
    for field, value, code in [("ms", -1, 2), ("ms", 100, 2), ("ms", 1.5, 2),
                               ("key", "file-B", 3), ("action", "unknown", 3)]:
        events = [dict(spec["events"][0], **{field:value}), *spec["events"][1:]]
        run(dict(spec, events=events), "invalid", code)
    run(dict(spec, seed=-1), "invalid", 2)
    run(spec, source.name, 4)
    previous = (root / "reverse-1").read_bytes()
    run(spec, "reverse-1", 4)
    check((root / "reverse-1").read_bytes() == previous, "output overwritten")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        verify(Path(tmp))
