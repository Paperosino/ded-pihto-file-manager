#!/usr/bin/env python3
"""Audit typed error context and the prohibition on anyhow in runtime layers."""
from pathlib import Path
import re

ROOT = Path(__file__).resolve().parents[1]
for manifest in sorted((ROOT / "crates").glob("*/Cargo.toml")):
    if "anyhow" in manifest.read_text():
        raise SystemExit(f"anyhow dependency outside a binary boundary: {manifest}")
for source in sorted((ROOT / "crates").rglob("*.rs")):
    text = source.read_text()
    if re.search(r"\banyhow::|use anyhow\b", text):
        raise SystemExit(f"anyhow use in runtime crate: {source}")
checks = {
    "crates/hics-fm-vfs/src/lib.rs": [
        "WorkerFailure {\n        /// Stable operation or handoff stage, never a user-controlled string.\n        op: &'static str,\n        /// Original asynchronous runtime or channel failure.\n        #[source]\n        source: Box<dyn std::error::Error + Send + Sync>,",
    ],
    "crates/hics-fm-ops/src/engine.rs": [
        "WorkerFailure {\n        /// Stable operation stage; never user-controlled text.\n        op: &'static str,\n        /// Original asynchronous or serialization failure.\n        #[source]\n        source: Box<dyn std::error::Error + Send + Sync>,",
        "pub fn worker_failure(",
    ],
    "crates/hics-fm-ops/src/retirement.rs": [
        "WorkerFailure {\n        /// Stable operation stage; never user-controlled text.\n        op: &'static str,\n        /// Original supervisor or channel failure.\n        source: Box<dyn std::error::Error + Send + Sync>,",
        "impl<T: std::fmt::Debug + 'static> std::error::Error for RetirementExecutionError<T>",
    ],
    "crates/hics-fm-ops/src/journal.rs": [
        "Entropy(#[source] std::io::Error)",
    ],
}
for relative, needles in checks.items():
    text = (ROOT / relative).read_text()
    missing = [needle for needle in needles if needle not in text]
    if missing:
        raise SystemExit(f"{relative}: missing typed context/source: {missing}")
print("PASS REQ-ENG-039 no anyhow in runtime crates; typed context and source fields present")
print("PASS REQ-ENG-037 sources preserved for worker/retirement/journal failures")
