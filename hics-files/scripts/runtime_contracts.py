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
    tests = timers = guards = 0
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
            timers += int("start_paused" in body)
            guards += int("timeout(" in body and "start_paused" not in body)
    require(tests > 500 and timers >= 10, "test discovery unexpectedly small")
    listing(Path("crates/hics-fm-qt/src/model/collection.rs").read_text())
    rejects(listing,"unknown.chunks(1024) stat_batch( for entry in batch.entries { f().await;")
    rejects(runtime, "tokio::spawn(task);", "qt", "detached")
    rejects(runtime, "use tokio::runtime::Handle;", "ops", "runtime")
    rejects(test_clock, "std::thread::sleep(delay);", "sleep")
    rejects(test_clock, "time::advance(delay).await;", "timer")
    print(f"INFO Rust tests={tests} paused={timers} real timeout candidates={guards}")
    print("PASS runtime contracts")


if __name__ == "__main__":
    main()
