"""ENG-032 and ENG-046: require Clippy coverage of each production target, including optional features."""
import json
import subprocess


def main():
    common = ["--locked", "--offline", "--all-features"]
    metadata = json.loads(subprocess.check_output(
        ["cargo", "metadata", *common, "--format-version=1", "--no-deps"]))
    members = set(metadata["workspace_members"])
    expected = {(pkg["id"], target["src_path"]) for pkg in metadata["packages"]
                if pkg["id"] in members for target in pkg["targets"]
                if set(target["kind"]) & {"bin", "lib", "cdylib", "rlib", "staticlib", "proc-macro"}}
    if not expected:
        raise SystemExit("empty production target inventory")
    result = subprocess.run(
        ["cargo", "clippy", *common, "--workspace", "--lib", "--bins", "--message-format=json",
         "--", "-D", "warnings", "-D", "clippy::let_underscore_must_use", "-D", "clippy::indexing_slicing"],
        stdout=subprocess.PIPE, text=True, check=False)
    seen = set()
    for line in result.stdout.splitlines():
        item = json.loads(line)
        if item["reason"] == "compiler-message" and item["message"]["level"] == "error":
            print(item["message"]["rendered"])
        if item["reason"] == "compiler-artifact" and not item["profile"]["test"]:
            seen.add((item["package_id"], item["target"]["src_path"]))
    result.check_returncode()
    if missing := expected - seen:
        raise SystemExit(f"missing production targets: {sorted(missing)}")
    print(f"PASS ENG-046 production targets={len(expected)} all features")
    print(f"PASS ENG-032 production targets={len(expected)} all features")


if __name__ == "__main__":
    main()
