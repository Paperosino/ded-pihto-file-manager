"""Reject missing public names or skipped core examples. Review overloaded names separately."""
from collections import Counter
from pathlib import Path
import re
import subprocess


def inventory(root):
    sources = [p.read_text() for p in sorted(root.rglob("*.rs"))]
    text = "\n".join(sources)
    docs = "\n".join(re.findall(r"^\s*/// ?(.*)$", text, re.M))
    if '#![doc = include_str!("variants.md")]' not in (root / "lib.rs").read_text():
        raise ValueError("variants.md is detached")
    docs += "\n" + (root / "variants.md").read_text() + "\n"
    blocks = re.findall(r"^```([^\n]*)\n(.*?)^```$", docs, re.M | re.S)
    if any(flag and not flag.startswith("compile_fail,") for flag, _ in blocks):
        raise ValueError("unexpected fence or skipped example")
    positive = [body for flag, body in blocks if not flag]
    calls = Counter(re.findall(r"^\s*pub (?:const )?fn (\w+)", text, re.M))
    fields = set(re.findall(r"^\s*pub (\w+):", text, re.M))
    code = re.sub(r"(?m)^\s*//.*$", "", "\n".join(positive))
    missing = {name for name in calls if not re.search(rf"\b{name}\s*\(", code)}
    missing.update(name for name in fields if not re.search(rf"\b{name}\b", code))
    if missing:
        raise ValueError(f"unreferenced names: {sorted(missing)}")
    if len(positive) < 50 or len(blocks) - len(positive) < 2:
        raise ValueError("missing core examples")
    print(f"Core examples: {len(positive)} runnable, {len(blocks)-len(positive)} compile-fail")
    print("Review repeated method names:", *sorted(k for k, n in calls.items() if n > 1))
    return len(blocks)


if __name__ == "__main__":
    count = inventory(Path("crates/hics-fm-core/src"))
    run = subprocess.run(
        ["cargo", "test", "--offline", "--locked", "--doc", "-p", "hics-fm-core"],
        text=True, stdout=subprocess.PIPE, check=False,
    )
    log = run.stdout
    print(log, end="")
    run.check_returncode()
    results = re.findall(r"^test result: ok\. (\d+) passed; 0 failed; 0 ignored; 0 measured; 0 filtered out;", log, re.M)
    if len(results) != 1 or int(results[0]) != count or "test result: FAILED" in log:
        raise SystemExit(f"expected exactly {count} executed doctests")
    print(f"PASS core doctests executed={count}")
