"""Cross-crate Rust API inventory. Parse the source even for disabled features."""
from collections import Counter
from pathlib import Path
import os
import sys
import re
import subprocess
import tempfile
import tomllib

from presentation_contracts import require, rejects

MANIFEST = Path("qa/rust-contracts/Cargo.toml")
LONG = re.compile(r"(?m)(?:^[ \t]*//(?![!/]).*(?:\n|\Z)){6,}")


# All workspace src modules, even when disabled by platform or feature flags.
def check(kind, filename, line):
    if kind in {"index", "macro_index"}:
        raise ValueError(f"{filename}:{line}: use checked collection access")
    source = filename.read_text()
    if kind in {"mutex", "construct"}:
        previous = source.splitlines()[max(0,line - 3):line - 1]
        comment = next((s.strip() for s in reversed(previous) if s.strip().startswith("// LOCK: ")), "")
        require(comment.startswith("// LOCK: ") and len(comment) >= 36,
                f"{filename}:{line}: explain shared exclusive access")
    if kind == "console":
        require("hics-fm-cli" in filename.parts or
                filename == Path("crates/hics-fm-core/src/test_support.rs"),
                f"{filename}:{line}: console macro in application")
    require(kind not in {"owned", "ignored", "config", "closed"}, f"{filename}:{line}: {kind}")


def check_placement(observed, known):
    added = sorted((observed - known).elements())
    removed = sorted((known - observed).elements())
    require(not added, f"ENG-100: move tests into inline mod tests: {added}")
    require(not removed, f"ENG-100: remove resolved entries from test-placement.txt: {removed}")


def main():
    workspace = tomllib.loads(Path("Cargo.toml").read_text())["workspace"]
    require(workspace["lints"]["rust"]["unused_must_use"] == "deny", "unused result policy")
    files = []
    for name in workspace["members"]:
        root = Path(name)
        require(tomllib.loads((root / "Cargo.toml").read_text())["lints"]["workspace"],
                f"missing workspace lint inheritance: {name}")
        sources = sorted((root / "src").rglob("*.rs"))
        require(sources, f"missing Rust sources: {root}")
        files.extend(sources)
        for file in root.rglob("*.rs"):
            require(not LONG.search(file.read_text()), f"move long comment into module docs: {file}")
    require(len(files) >= 300, "incomplete workspace")
    require(LONG.search("// detail\n"*6) and not LONG.search("/// detail\n"*6),
            "long comment counterexample")
    with tempfile.TemporaryDirectory() as work:
        sample = Path(work) / "negative.rs"
        sample.write_text('''pub trait Example { fn parse(
            path: std::path::PathBuf); }
            pub enum Status { Active }
            pub struct BufferLimits { pub max: usize }
            #[non_exhaustive] pub enum Allowed { Ready }
            #[non_exhaustive] pub struct ValidOptions { pub max: usize }
            fn nested(path: &[u8]) { write!(out, "{}", format_args!("{}", path[0])); }
            #[cfg(test)] mod tests { mod inline { mod separate; } }
            fn leaf(path: &[u8]) -> u8 { path[0] }
            fn open() -> Result<(), ()> { Ok(()) }
            fn example() { let x = Arc::new(Mutex::new(1)); println!("bad"); }
            type Counter = std::sync::Arc<std::sync::Mutex<u32>>;
        ''')
        command = ["cargo", "run", "--quiet", "--offline", "--locked", "--manifest-path",
                   MANIFEST, "--", sample, *files]
        rows = subprocess.check_output(command, text=True, timeout=90)
        trapped = set()
        counts = Counter()
        edges = set()
        placement = Counter()
        known = Counter(MANIFEST.with_name("test-placement.txt").read_text().splitlines())
        rejects(check_placement, known + Counter(["inline_test example.rs regressions"]), known)
        rejects(check_placement, Counter(), Counter(["external_test example.rs tests"]))
        for row in rows.splitlines():
            kind, location, detail = row.split(" ", 2)
            path, number = location.rsplit(":", 1)
            if Path(path) == sample:
                if kind in {"inline_test", "nested_external_test"}:
                    require((kind, detail) in {("inline_test", "tests"), ("nested_external_test", "separate")},
                            "incorrect nested test placement")
                    trapped.add(kind)
                    continue
                rejects(check, kind, sample, int(number))
                if kind in {"closed", "config"}:
                    require(detail in {"Status", "BufferLimits"}, "non_exhaustive rejected")
                trapped.add(kind)
            else:
                if kind == "edge":
                    root = Path(path).parts
                    src = Path(root[3]).stem
                    if src != detail and src not in {"lib", "main"}:
                        edges.add((root[1], src, detail))
                    continue
                if kind in {"external_test", "nested_external_test"} or (
                    kind == "inline_test" and detail != "tests"
                ):
                    placement[f"{kind} {path} {detail}"] += 1
                counts[kind] += 1
                check(kind, Path(path), int(number))
        check_placement(placement, known)
        print("INFO ENG-100 nonstandard test declarations", placement.total())
        require(trapped == {"inline_test","nested_external_test","owned","ignored","construct","mutex","console","index","macro_index","closed","config"}, "incomplete controls")
        require(counts["checked"] >= 19 and counts["mutex"] and counts["construct"], "missing sites")
        # Direct crate:: paths are witnesses only. Reexports and aliases need
        # name resolution before a negative result could certify the graph.
        pairs = sorted((crate, src, dst) for crate, src, dst in edges
                       if src < dst and (crate, dst, src) in edges)
        print("INFO reciprocal crate paths", len(pairs), pairs[:3])
        print("INFO Rust sources", len(files), dict(counts))
        # No interactive session or user profile is needed to exercise a real
        # startup error. The diagnostics must not share the JSON output channel.
        if len(sys.argv) == 2:
            env = dict(os.environ, HOME=work, XDG_STATE_HOME=work,
                       XDG_CACHE_HOME=work, XDG_DATA_HOME=work, XDG_CONFIG_HOME=work)
            probe = subprocess.run([sys.argv[1], "--places", "--invalid"], env=env,
                                   capture_output=True, timeout=10)
            require(probe.returncode == 1 and not probe.stdout and
                    b'component="startup"' in probe.stderr and
                    b"usage: hics-fm-app --places --json" in probe.stderr,
                    f"startup diagnostic contract: {probe.stderr[-350:]!r}")
            print("PASS structured startup error")
    print("PASS Rust interface contracts")


if __name__ == "__main__":
    main()
