"""Cross-crate Rust API inventory. Parse the source even for disabled features."""
from collections import Counter
from pathlib import Path
import json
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


def ownership(observed):
    # Count duplicates as well: CXX signatures occur in both bridge and implementation.
    approved = Counter()
    for line in Path("qa/rust-contracts/string-ownership.txt").read_text().splitlines():
        site, reason = line.split(" | ", 1)
        require(len(reason) >= 20, "missing String ownership rationale")
        approved[site] += 1
    require(approved == observed,
            f"ENG-026 unreviewed {observed - approved}, obsolete {approved - observed}")


def check_perf_tags(source, labels):
    for label in labels:
        require(f"// PERF: {label}." in source, f"missing hot path measurement {label}")


def repeat_clones(observed):
    # A closure may be one-shot. Freeze even those sites so additions require
    # classification. Keep multiplicity and expression, never source offsets.
    bound = Counter(Path("qa/rust-contracts/repeated-clones.txt").read_text().splitlines())
    require(bound == observed, f"ENG-025 review repeated clones: new {observed-bound}, removed {bound-observed}")


def check_placement(observed):
    require(not observed, f"ENG-100: move tests into inline mod tests: {sorted(observed)}")


def check_integration(path, crate, root):
    source = path.resolve()
    require(source.suffix == ".rs" and any(source.is_relative_to(base / "tests")
                                            for base in (crate, root)),
            f"ENG-100: integration test outside tests/: {path}")


def integration_targets():
    metadata = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--locked", "--offline", "--no-deps", "--format-version=1"],
        timeout=30))
    root = Path(metadata["workspace_root"]).resolve()
    rejects(check_integration, root / "src/bad.rs", root, root)
    total = 0
    for package in metadata["packages"]:
        crate = Path(package["manifest_path"]).resolve().parent
        for target in package["targets"]:
            if "test" in target["kind"]:
                check_integration(Path(target["src_path"]), crate, root)
                total += 1
    require(total > 0, "missing Cargo integration targets")
    print("PASS ENG-100 integration targets", total)


def main():
    integration_targets()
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
            fn avoidable(label: String) {}
            struct BadRow { name: String }
            pub enum Status { Active }
            pub struct BufferLimits { pub max: usize }
            #[non_exhaustive] pub enum Allowed { Ready }
            #[non_exhaustive] pub struct ValidOptions { pub max: usize }
            fn nested(path: &[u8]) { write!(out, "{}", format_args!("{}", path[0])); }
            #[test] fn loose() {}
            #[tokio::test] async fn loose_async() {}
            #[cfg(test)] mod tests { #[test] fn valid() {} mod inline { mod separate; } }
            fn leaf(path: &[u8]) -> u8 { path[0] }
            fn open() -> Result<(), ()> { Ok(()) }
            fn copies() { loop { x.clone(); } let f = || Arc::clone(&y); while ok { z.cloned(); } }
            fn example() { let x = Arc::new(Mutex::new(1)); println!("bad"); }
            type Counter = std::sync::Arc<std::sync::Mutex<u32>>;
        ''')
        command = ["cargo", "run", "--quiet", "--offline", "--locked", "--manifest-path",
                   MANIFEST, "--", sample, *files]
        rows = subprocess.check_output(command, text=True, timeout=90)
        copies = Counter()
        controls = Counter()
        inputs = Counter()
        trapped = set()
        counts = Counter()
        edges = set()
        placement = Counter()
        loose = set()
        rejects(check_placement, {"inline_test example.rs regressions"})
        rejects(check_placement, {"external_test example.rs tests"})
        for row in rows.splitlines():
            kind, location, detail = row.split(" ", 2)
            path, number = location.rsplit(":", 1)
            if kind == "repeat_clone":
                if Path(path) == sample:
                    controls[detail] += 1
                else:
                    copies[f"{path} {detail}"] += 1
                continue
            if kind in {"string_input", "string_name"}:
                if Path(path) == sample:
                    trapped.add(kind)
                else:
                    inputs[f"{kind} {path} {detail}"] += 1
                continue
            if Path(path) == sample:
                if kind == "loose_test":
                    loose.add(detail)
                    continue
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
                if kind in {"loose_test", "external_test", "nested_external_test"} or (
                    kind == "inline_test" and detail != "tests"
                ):
                    placement[f"{kind} {path} {detail}"] += 1
                counts[kind] += 1
                check(kind, Path(path), int(number))
        require(loose == {"loose", "loose_async"}, "incorrect standalone test detection")
        check_placement(placement)
        print("INFO ENG-100 nonstandard test declarations", placement.total())
        require(controls == Counter(["x.clone()", "Arc::clone(&y)", "z.cloned()"]), "missing clone control")
        hot_modules = {
            "core/src/selection_context": ["selection/range_100k"],
            "core/src/batch_rename": ["batch/pattern", "batch/transliteration"],
            "core/src/tree": ["uri/clone_1m"],
            "qt/src/row": ["row/ownership_100k", "scripts/view-perf.py"],
            "qt/src/model/listing": ["row/ownership_100k"],
            "qt/src/model/tree": ["scripts/view-perf.py"],
            "qt/src/model/window": ["qa/listing/window.sh"],
        }
        for module, labels in hot_modules.items():
            source = Path(f"crates/hics-fm-{module}.rs").read_text()
            check_perf_tags(source, labels)
            rejects(check_perf_tags, source.replace("// PERF:", "//"), labels)
        repeat_clones(copies)
        rejects(repeat_clones, copies + Counter([next(iter(copies))]))
        print("PASS ENG-025 repeated clone inventory", copies.total())
        ownership(inputs)
        rejects(ownership, inputs + Counter({"unexpected String": 1}))
        print("PASS ENG-026 reviewed inputs and name storage", inputs.total())
        require(trapped == {"string_input","string_name","inline_test","nested_external_test","owned","ignored","construct","mutex","console","index","macro_index","closed","config"}, "incomplete controls")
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
