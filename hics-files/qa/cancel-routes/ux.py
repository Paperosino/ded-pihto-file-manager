"""Cross-check product frames and held-operation traces on one application build."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess
import sys


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def timing(log, *, listing=False):
    traces = [line for line in log.splitlines() if line.startswith("UX003 ")]
    require(len(traces) == 1, f"expected one frame measurement, got {traces}")
    match = re.fullmatch(r"UX003 ready_ns=(\d+) frame_ns=(\d+)", traces[0])
    require(match, f"malformed trace {traces}")
    ready, frame = map(int, match.groups())
    require(0 < ready <= frame <= 200_000_000, f"invalid order or late frame {traces}")
    if listing:
        require(ready >= 175_000_000, f"early listing controls {traces}")
    return ready, frame


def action_evidence(work, name, mode, log):
    operation = "trash" if name == "trash-cancel" else "refresh" if mode in (3, 4) else "listing"
    action = {1: "button", 2: "escape", 3: "button", 4: "escape", 5: "timeout"}[mode]
    events = [line for line in log.splitlines() if line.startswith("CANCEL_ACTION ")]
    require(events == [f"CANCEL_ACTION {operation} {action}"], f"{work}: unexpected action {events}")
    if operation == "refresh":
        for marker in ("retry-armed", "retry-blocked", "retry-release", "retry-released"):
            require((work / marker).is_file(), work / marker)
        require(log.splitlines().count("PASS F5 retry read after cancellation") == 1, work)


def split_evidence(work, log):
    side, mode = divmod(int(work.name), 10)
    require(side in (1, 2) and mode in (1, 2, 3, 4), work)
    ready, frame = timing(log, listing=True)
    action_evidence(work, "listing-cancel", mode, log)
    records = [line for line in log.splitlines() if line.startswith(
        ("DEFERRED ", "CANCEL_ACTION ", "PASS isolated pane=", "UX003 "))]
    action = "button" if mode in (1, 3) else "escape"
    operation = "refresh" if mode >= 3 else "listing"
    expected = [f"DEFERRED F5 during sort pane={side}"] if mode >= 3 else []
    expected += [f"UX003 ready_ns={ready} frame_ns={frame}", f"CANCEL_ACTION {operation} {action}",
                 f"PASS isolated pane={side} mode={mode}"]
    require(records == expected, f"{work}: unexpected pane or event order {records}")
    return ready, frame


def png(path):
    from PIL import Image
    with Image.open(path) as image:
        require(image.format == "PNG", path)
        image.verify()


HARD = (6, 7, 8, 9)
SPLIT = (11, 12, 13, 14, 21, 22, 23, 24)


def hard_events(mode, log):
    selected, action = {
        6: (0, "button"), 7: (0, "escape"), 8: (1, "button"), 9: (1, "escape"),
    }[mode]
    prefixes = ("UX003 ", "CANCEL_ACTION ", "PASS hard refresh ", "PASS F5 ", "PASS listing ")
    records = [line for line in log.splitlines() if line.startswith(prefixes)]
    if len(records) != 4 or not records[0].startswith("UX003 ") or records[1:] != [
        f"CANCEL_ACTION hard-refresh {action}",
        f"PASS hard refresh cancel retained snapshot selected={selected}",
        f"PASS hard refresh retry applied once selected={selected}",
    ]:
        raise ValueError(f"hard refresh mode {mode}: unexpected events {records}")


def extended_events(work, log):
    scenario = int(work.name)
    side, mode = divmod(scenario, 10)
    if scenario in HARD:
        hard_events(scenario, log)
        ready, frame = timing(log, listing=True)
    else:
        ready, frame = split_evidence(work, log)
        outcomes = [line for line in log.splitlines() if line.startswith(
            ("PASS F5 ", "PASS listing ", "PASS hard refresh ", "PASS isolated pane="))]
        expected = (["PASS F5 cancel retained snapshot", "PASS F5 retry read after cancellation"]
                    if mode >= 3 else ["PASS listing cancel and retry"])
        require(outcomes == expected + [f"PASS isolated pane={side} mode={mode}"], work)
    operation = "refresh" if mode >= 3 else "listing"
    armed = f"LISTING_ARMED mode={scenario} pane={side} operation={operation}"
    prefixes = ("LISTING_ARMED ", "UX003 ", "DEFERRED ", "CANCEL_ACTION ",
                "PASS F5 ", "PASS listing ", "PASS hard refresh ", "PASS isolated pane=")
    records = [line for line in log.splitlines() if line.startswith(prefixes)]
    index = int(side != 0 and mode >= 3)
    require(records[index:index+2] == [armed, f"UX003 ready_ns={ready} frame_ns={frame}"]
            and records[index+2].startswith("CANCEL_ACTION ")
            and sum(line.startswith("LISTING_ARMED ") for line in records) == 1,
            f"{work}: missing or mismatched frame owner {records}")
    return ready, frame


def extended_capture(work):
    markers = ["blocked", "release", "released", "probe.log"]
    if int(work.name) % 10 >= 3:
        markers.extend(("armed", "retry-armed", "retry-blocked", "retry-release", "retry-released"))
    for name in markers:
        path = work / name
        require(not path.is_symlink() and path.is_file(), path)
    result = extended_events(work, (work / "probe.log").read_text())
    for suffix in ("", ".loading.png", ".cancelled.png"):
        path = work / ("output.png" + suffix)
        require(not path.is_symlink(), path)
        png(path)
    return result


def extended_frames(base):
    paths = [base / str(mode) for mode in (*HARD, *SPLIT)]
    for work in paths:
        require(work.is_dir() and not work.is_symlink(), work)
    return {work.name: extended_capture(work) for work in paths}


def alternate_capture(app, run, locale, selected):
    py = [sys.executable, "-B"]
    subprocess.run([*py, "scripts/visual/run.py", "--binary", app, "--output", run,
                    "--locale", locale, "--cases", "TRASH", "VIEWS"], check=True)
    subprocess.run([*py, "scripts/visual/audit.py", run], check=True)
    subprocess.run([*py, "scripts/visual/product.py", run, "--mode", selected], check=True)
    policy = json.loads((run / "policy.json").read_text())
    require(policy["status"] == "PASS" and policy["mode"] == selected, run)


def verify(app, root, alternate=None, selected=None):
    with app.open("rb") as stream:
        digest = hashlib.file_digest(stream, "sha256").hexdigest()
    for locale in ((alternate,) if alternate else ("ru", "en")):
        run = root / ("ux-" + locale if alternate else locale)
        if alternate:
            require(selected, "missing visual policy mode")
            alternate_capture(app, run, locale, selected)
        manifest = json.loads((run / "run.json").read_text())
        require(manifest["locale"] == locale and manifest["binary"] == digest, run)
        for case in ("TRASH", "VIEWS"):
            folder = run / case / "frames"
            frames = list(folder.glob("*.json"))
            code = manifest["cases"][case]
            require(type(code) is int and code == 0 and frames, folder)
            for path in frames:
                require(json.loads(path.read_text()), path)
                png(path.with_suffix(".png"))
        if alternate:
            print("UX003 alternate", locale, digest)
    for name, modes in (("listing-cancel", (1, 2, 3, 4)), ("trash-cancel", (1, 2)),
                        ("mounted-cancel", (1, 2, 5))):
        base = root / name
        require((base / "app.sha256").read_text().split()[0] == digest, base)
        for mode in modes:
            work = base / str(mode)
            for marker in ("blocked", "release", "released"):
                require((work / marker).is_file(), work / marker)
            log = (work / "probe.log").read_text()
            action_evidence(work, name, mode, log)
            if name == "mounted-cancel":
                require((work / "retried").is_file(), work / "retried")
            if name == "trash-cancel":
                expected = "PASS purge cancel after first pair"
                png(work / "output.png.progress.png")
            else:
                expected = {1: "PASS listing cancel and retry", 2: "PASS listing cancel and retry",
                            3: "PASS F5 cancel retained snapshot", 4: "PASS F5 cancel retained snapshot",
                            5: "PASS listing timeout and retry"}[mode]
                png(work / "output.png.loading.png")
                png(work / "output.png.cancelled.png")
            require(log.splitlines().count(expected) == 1, work)
            png(work / "output.png")
            print(f"UX003 {name}/{mode}", *timing(log, listing=name != "trash-cancel"))
    for scenario, stamp in extended_frames(root / "listing-cancel").items():
        print(f"UX003 listing-cancel/{scenario}", *stamp)


if __name__ == "__main__":
    if len(sys.argv) == 3 and sys.argv[1] == "--listing-log":
        print("listing ready and frame (ns)", *timing(Path(sys.argv[2]).read_text(), listing=True))
    elif len(sys.argv) == 3 and sys.argv[1] == "--split-log":
        path = Path(sys.argv[2])
        require(path.name == "probe.log" and int(path.parent.name) in SPLIT, path)
        result = extended_capture(path.parent)
        print("split ready and frame (ns)", path.parent.name, *result)
    else:
        parser = argparse.ArgumentParser()
        parser.add_argument("app", type=Path)
        parser.add_argument("root", type=Path)
        parser.add_argument("--alternate", choices=("ru", "en"))
        parser.add_argument("--mode")
        args = parser.parse_args()
        verify(args.app, args.root, args.alternate, args.mode)
