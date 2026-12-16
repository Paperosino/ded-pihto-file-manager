#!/usr/bin/env python3
"""Build each package independently. Run from hics-files on the Linux CI host."""
import os
from pathlib import Path
import re
import subprocess
import tomllib


def require(condition, reason):
    if not condition:
        raise SystemExit(reason)


def run(*args, **kwargs):
    return subprocess.run(args, check=True, text=True, **kwargs)


def main():
    workspace = tomllib.loads(Path("Cargo.toml").read_text())["workspace"]
    target = Path(os.environ.get("CARGO_TARGET_DIR", "target")) / "debug"
    policy = Path("docs/spec/29-engineering-guidelines.md").read_text()
    approved = set(re.findall(r"^\| `(\w+)` \| `allow` \| .*?\(workspace\) \|$", policy, re.M))
    for group, rules in workspace["lints"].items():
        for key, spec in rules.items():
            level = spec.get("level") if isinstance(spec, dict) else spec
            if level == "allow":
                require(group == "clippy" and key in approved, f"undocumented global allow: {group}.{key}")
    for folder in workspace["members"]:
        root = Path(folder)
        manifest = tomllib.loads((root / "Cargo.toml").read_text())
        pkg = manifest["package"]
        name = pkg["name"]
        for field in ("version", "rust-version", "edition"):
            require(pkg[field] == {"workspace": True}, f"{name}: must inherit {field}")
        require(manifest["lints"] == {"workspace": True}, f"{name}: independent lint policy")
        for path in root.rglob("*.rs"):
            require(not re.search(r"#!\s*\[\s*allow\s*\(", path.read_text()), f"{path}: global allow")
        if name not in ("hics-fm-app", "hics-fm-cli"):
            for key, spec in manifest.get("dependencies", {}).items():
                actual = spec.get("package", key) if isinstance(spec, dict) else key
                require(actual != "anyhow", f"{name}: anyhow in library")
        print("Building", name, flush=True)
        run("cargo", "build", "--locked", "--offline", "-p", name)
    graph = run("cargo", "tree", "--locked", "--offline", "-p", "hics-fm-core",
                "--prefix", "none", "-e", "normal,build", stdout=subprocess.PIPE).stdout
    for line in graph.splitlines():
        require(not re.match(r"(?:tokio|qt|cxx-qt)", line, re.I), f"core dependency: {line}")
    current = run("uname", "-r", stdout=subprocess.PIPE).stdout.strip()
    print("Current Linux release", current)
    old = run("setarch", "--uname-2.6", "uname", "-r", stdout=subprocess.PIPE).stdout.strip()
    require(old.startswith("2.6."), f"unexpected personality result {old}")
    for name in ("hics-fm-app", "hics-fm-cli"):
        result = subprocess.run(["setarch", "--uname-2.6", target / name, "--help"],
                                capture_output=True, text=True, timeout=10)
        require(result.returncode == (3 if name == "hics-fm-cli" else 1) and "Linux 6.18" in result.stderr and old in result.stderr,
                f"{name}: expected rejection of {old}, got {result}")
    print("PASS standalone packages, core isolation, manifest policy and kernel startup refusal")


if __name__ == "__main__":
    main()
