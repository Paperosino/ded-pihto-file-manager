"""Check workspace declarations, graph coverage and the exact scope of license exceptions."""
import json
from pathlib import Path
import sys

from supply_scan import CERTS, FILES, GPL, XXHASH, licenses, read_toml, require, unique


def inventory(data, lock, expected_members):
    packages = {p["id"]: p for p in data["packages"]}
    nodes = data["resolve"]["nodes"]
    members = set(data["workspace_members"])
    require(len(packages) == len(data["packages"]) == len(nodes)
            and set(packages) == {n["id"] for n in nodes}, "incomplete metadata")
    graph = {}
    for node in nodes:
        edges = {d["pkg"] for d in node["deps"]}
        graph[node["id"]] = edges
        require(edges == set(node["dependencies"]) and edges <= packages.keys(),
                "inconsistent dependency edges")
    require(len(members) == len(data["workspace_members"]) == len(expected_members)
            and members <= packages.keys()
            and {packages[k]["name"] for k in members} == expected_members,
            "workspace member mismatch")
    require(all(packages[k]["license"] == GPL and packages[k]["source"] is None for k in members),
            "effective workspace license mismatch")
    # Matching node counts alone can hide a disconnected subgraph.
    reached = members.copy()
    pending = list(members)
    while pending:
        for dep in graph[pending.pop()]:
            if dep not in reached:
                reached.add(dep)
                pending.append(dep)
    require(reached == packages.keys(), "unreachable metadata packages")
    require(all(p["license"] and p["license"].strip() for p in packages.values()),
            "missing SPDX declaration")
    locked = {(r["name"], r["version"], r.get("source")) for r in lock}
    resolved = {(p["name"], p["version"], p["source"]) for p in packages.values()}
    require(len(locked) == len(lock) and len(resolved) == len(packages) and resolved <= locked, "metadata differs from lock")
    omitted = locked - resolved
    if omitted:
        registry = "registry+https://github.com/rust-lang/crates.io-index"
        require(omitted == {("cxxbridge-cmd", "1.0.206", registry)}
                and any(p["name"] == "cxx" and p["version"] == "1.0.206" and p["source"] == registry
                        and any(d["name"] == "cxxbridge-cmd" and d["target"] == "cfg(any())"
                                for d in p["dependencies"]) for p in packages.values()),
                "unreviewed lock-only packages")
    exceptions = [p for p in packages.values() if any(token in p["license"] for token in CERTS["allow"])]
    require(len(exceptions) == 1 and exceptions[0]["name"] == CERTS["name"]
            and exceptions[0]["license"] in CERTS["allow"]
            and "=" + exceptions[0]["version"] == CERTS["version"], "CDLA exception mismatch")
    certs = exceptions[0]
    parents = [(packages[node["id"]]["name"], dep["dep_kinds"])
               for node in nodes for dep in node["deps"] if dep["pkg"] == certs["id"]]
    require(parents == [("rustls-platform-verifier",
                         [{"kind": None, "target": 'cfg(target_arch = "wasm32")'}])],
            "CDLA data outside reviewed target")
    require(Path(certs["manifest_path"]).with_name("LICENSE").read_bytes()
            == (FILES / "vendor/webpki-root-certs/LICENSE").read_bytes(), "CDLA notice mismatch")
    hashes = [p for p in packages.values() if p["license"] in XXHASH["allow"]]
    require(len(hashes) == 1 and hashes[0]["name"] == XXHASH["name"]
            and "=" + hashes[0]["version"] == XXHASH["version"]
            and hashes[0]["license"] in XXHASH["allow"], "BSL exception mismatch")
    hashed = hashes[0]
    parents = [packages[node["id"]]["name"] for node in nodes for dep in node["deps"]
               if dep["pkg"] == hashed["id"]]
    require(parents == ["notify"], "BSL outside reviewed dependency")
    require(Path(hashed["manifest_path"]).with_name("LICENSE").read_bytes()
            == (FILES / "vendor/xxhash-rust/LICENSE").read_bytes(), "BSL notice mismatch")
    return len(packages), len(omitted)


if __name__ == "__main__":
    graph = json.load(sys.stdin, object_pairs_hook=unique)
    total, excluded = inventory(graph, read_toml(FILES / "Cargo.lock")["package"], licenses())
    print("SPDX declarations", total, "lock-only", excluded, "CDLA restricted to wasm32")
