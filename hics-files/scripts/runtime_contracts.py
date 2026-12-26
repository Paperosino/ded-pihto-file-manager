"""Cross-crate safeguards complementing behavioral tests for timers and admission."""
import re
from pathlib import Path

from presentation_contracts import require, rejects


def runtime(source, layer, label):
    for line in source.splitlines():
        code = line.partition("//")[0]
        if re.search(r"\btokio::spawn\s*\(", code):
            require(bool(re.search(r"\blet\b.*=|\.push\(", code)), f"unowned spawn in {label}")
    if layer in {"ops", "meta", "search"} and not str(label).endswith("_tests.rs"):
        require(not re.search(r"tokio::(?:runtime::(?:Handle|Runtime)|spawn\s*\()", source),
                f"direct executor in {label}")


def paused(body):
    code = re.sub(r"//[^\n]*", "", body).strip()
    if re.match(r"#\[tokio::test\([^\]]*\bstart_paused\s*=\s*true\b", code):
        return True
    # Synchronous API hosts create their own runtime. Only recognize a single
    # explicit current-thread builder and deadlines in that host's async block.
    builder = re.search(r"let\s+(\w+)\s*=\s*tokio::runtime::Builder::new_current_thread\(\)"
                        r"\s*\.enable_all\(\)\s*\.start_paused\(true\)\s*\.build\(\)", code)
    if not builder or code.count("Builder::new_current_thread") != 1:
        return False
    block = re.compile(r"\b" + builder[1] + r"\.block_on\(async\s*\{(.*?)\}\)", re.S)
    blocks = list(block.finditer(code, builder.end()))
    calls = list(re.finditer(r"\b(?:timeout|timeout_at)\s*\(", code))
    return bool(blocks) and all(any(b.start(1) <= c.start() < b.end(1) for b in blocks)
                                for c in calls)


def real_waits(body):
    code = re.sub(r"//[^\n]*", "", body)
    # Tokio's virtual time cannot advance a blocking std channel or a parked thread.
    blocking = re.findall(r"\b(?:recv_timeout|park_timeout|disk_guard!?)\s*\(", code)
    deadlines = re.findall(r"\b(?:timeout|timeout_at)\s*\(", code)
    return len(blocking) + (0 if paused(body) else len(deadlines))


def check_debt(observed, known):
    require(observed == known, f"TEST-060 clock debt changed: {sorted(observed ^ known)}")


def test_clock(body, label):
    require(not re.search(r"\b(?:sleep|sleep_until)\s*\(", body), f"test sleep in {label}")
    if re.search(r"\b(?:advance|debounce)\s*\(", body):
        require(bool(re.search(r"start_paused\s*=\s*true|time::pause\(\)", body)),
                f"uncontrolled clock in {label}")


def listing(source):
    loop = source.split("for entry in batch.entries {", 1)
    require(len(loop) == 2, "tree projection disappeared")
    require(".await" not in loop[1].split("\n            }", 1)[0], "await per row")
    require("stat_batch(" in loop[0] and "unknown.chunks(1024)" in loop[0], "missing sibling batches")


def main():
    tests = timers = 0
    debt = set()
    for path in sorted(Path("crates").glob("hics-fm-*/*/**/*.rs")):
        if path.parts[2] not in {"src", "tests"}:
            continue
        source = path.read_text()
        if path.parts[2] == "src":
            runtime(source, path.parts[1].removeprefix("hics-fm-"), path)
        else:
            require(not re.search(r"\bsleep\s*\(", source), f"test helper sleep in {path}")
        for test in re.finditer(r"(?ms)^( *)#\[(?:tokio::)?test(?:\([^\]]*\))?\].*?^\1}", source):
            body = test.group()
            test_clock(body, path)
            tests += 1
            timers += int(paused(body))
            waits = real_waits(body)
            if waits:
                name = re.search(r"\bfn\s+(\w+)", body)[1]
                debt.add(f"{path}::{name} {waits}")
    # Outstanding findings, not waivers. Removing a wait also requires retiring its entry.
    check_debt(debt, set(Path("tooling/real-test-waits.txt").read_text().splitlines()))
    require(real_waits("#[tokio::test(start_paused = true)] disk_guard!(limit, step)") == 1,
            "virtual time cannot hide the disk watchdog")
    rejects(check_debt, {"new 1"}, {"old 1"})
    rejects(check_debt, {"same 2"}, {"same 1"})
    require(real_waits("#[tokio::test(start_paused = false)] timeout (x)") == 1,
            "disabled virtual clock counted as paused")
    require(real_waits("#[tokio::test(start_paused = true)] timeout_at(x)") == 0,
            "virtual deadline counted as real")
    require(real_waits("    #[tokio::test(start_paused = true)] rx.recv_timeout(x)") == 1,
            "blocking wait incorrectly treated as virtual")
    host = "let rt = tokio::runtime::Builder::new_current_thread().enable_all().start_paused(true).build()?;"
    require(real_waits(host + "rt.block_on(async {timeout(x).await})") == 0,
            "paused API builder missed")
    require(real_waits(host + "other.block_on(async {timeout(x).await})") == 1,
            "a different runtime inherited the paused builder")
    require(real_waits(host + "rt.block_on(async { ok() }); timeout_at (x)") == 1,
            "deadline outside the paused host was missed")
    require(tests > 500 and timers >= 10, "test discovery unexpectedly small")
    listing(Path("crates/hics-fm-qt/src/model/collection.rs").read_text())
    rejects(listing,"unknown.chunks(1024) stat_batch( for entry in batch.entries { f().await;")
    rejects(runtime, "tokio::spawn(task);", "qt", "detached")
    rejects(runtime, "use tokio::runtime::Handle;", "ops", "runtime")
    rejects(test_clock, "std::thread::sleep(delay);", "sleep")
    rejects(test_clock, "time::advance(delay).await;", "timer")
    print(f"INFO Rust tests={tests} paused={timers} real timeout candidates={len(debt)}")
    print("PASS runtime contracts")


if __name__ == "__main__":
    main()
