"""REQ-ARC-001. Validate workspace edges without invoking Cargo from build.rs."""
from graphlib import TopologicalSorter
from pathlib import Path
import sys
import tomllib

ROOT = Path(__file__).resolve().parents[1]
PREFIX = "hics-fm-"

# 04-architecture §3.1, including the concrete services and facades in §3.3.
EDGES = {
    "unicode": set(),
    "core": {"unicode"},
    "vfs": {"core"},
    "backend-local": {"core", "vfs"},
    "backend-gvfs": {"core", "vfs"},
    "backend-archive": {"core", "vfs"},
    "ops": {"core", "vfs"},
    "meta": {"vfs"},
    "storage": {"core", "vfs"},
    "search": {"core", "unicode", "vfs", "backend-local"},
    "api": {"core", "vfs", "ops", "search"},
    "hics": set(),
    "qt": {"hics", "core", "unicode", "vfs", "api", "ops", "meta", "storage", "search",
           "backend-local", "backend-gvfs", "backend-archive"},
    "cli": {"core", "vfs", "api", "ops", "meta", "search",
            "backend-local", "backend-gvfs", "backend-archive"},
    "app": {"qt", "vfs"},
    "testkit": {"core", "vfs", "backend-local"},
    "test-fs": {"core"},
}

# Only integration tests link sibling implementations. Cargo does not propagate
# dev-dependencies into downstream builds, so they do not form production cycles.
DEV_EDGES = {
    "api": {"test-fs", "backend-local"},
    "backend-archive": {"ops", "backend-local"},
    "backend-local": {"backend-archive", "test-fs"},
    "cli": {"test-fs"},
    "ops": {"test-fs", "backend-local"},
    "qt": {"test-fs"},
    "search": {"test-fs"},
    "storage": {"test-fs"},
}


def read_manifest(directory):
    with (directory / "Cargo.toml").open("rb") as stream:
        return tomllib.load(stream)


def check_member(manifest, shared, members):
    name = manifest["package"]["name"]
    source = name.removeprefix(PREFIX)
    if not name.startswith(PREFIX) or source not in EDGES:
        raise ValueError(f"unclassified workspace package {name}")
    policies = {
        "dependencies": EDGES[source],
        "build-dependencies": set(),
        "dev-dependencies": DEV_EDGES.get(source, set()),
    }
    for block in (manifest, *manifest.get("target", {}).values()):
        for kind, allowed in policies.items():
            for alias, spec in block.get(kind, {}).items():
                if isinstance(spec, dict) and spec.get("workspace"):
                    spec = shared[alias]
                package = spec.get("package", alias) if isinstance(spec, dict) else alias
                if package.startswith(PREFIX):
                    permitted = package in members and package.removeprefix(PREFIX) in allowed
                elif isinstance(spec, dict) and "path" in spec:
                    raise ValueError(f"{name}: unclassified local dependency {package}")
                else:
                    qt_binding = package.replace("_", "-").startswith(
                        ("cxx-qt", "qt-", "qmetaobject")
                    )
                    permitted = not qt_binding or source in {"qt", "app"}
                if not permitted:
                    raise ValueError(f"{name} [{kind}] -> {package} is forbidden by §3.1")


def check_workspace():
    # Keep the entire allowlist acyclic even for inactive, target-specific edges.
    TopologicalSorter(EDGES).prepare()
    workspace = read_manifest(ROOT)["workspace"]
    directories = [ROOT / member for member in workspace["members"]]
    manifests = [read_manifest(directory) for directory in directories]
    members = {manifest["package"]["name"] for manifest in manifests}
    for manifest in manifests:
        check_member(manifest, workspace["dependencies"], members)
    if "--cargo" in sys.argv:
        for directory in [ROOT, *directories]:
            print(f"cargo:rerun-if-changed={directory / 'Cargo.toml'}")


if __name__ == "__main__":
    try:
        check_workspace()
    except (ValueError, KeyError, OSError) as error:
        raise SystemExit(f"REQ-ARC-001: {error}") from error
    print("PASS REQ-ARC-001 workspace dependency graph")
