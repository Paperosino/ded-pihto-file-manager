"""Mutation tests for REQ-ARC-001. No source edits or Cargo invocations."""
from dependency_graph import EDGES, PREFIX, check_member, check_workspace
from fixture_checks import expect_equal

MEMBERS = {PREFIX + name for name in EDGES}


def reject(source, section, package, *, target=False, inherited=False):
    spec = {"package": package, "optional": True} if section == "dependencies" else {"package": package}
    block = {section: {"alias": {"workspace": True} if inherited else spec}}
    manifest = {"package": {"name": PREFIX + source}}
    if target:
        manifest["target"] = {"cfg(windows)": block}
    else:
        manifest.update(block)
    try:
        check_member(manifest, {"alias": spec}, MEMBERS)
    except ValueError as error:
        expect_equal(
            str(error), f"{PREFIX}{source} [{section}] -> {package} is forbidden by §3.1",
            case=f"reject {source} -> {package} in {section}",
        )
    else:
        raise AssertionError(f"accepted {source} -> {package} in {section}")


def main():
    check_workspace()
    reject("vfs", "dependencies", "hics-fm-ops")
    reject("core", "dependencies", "hics-fm-hics", target=True, inherited=True)
    reject("ops", "dependencies", "hics-fm-qt", inherited=True)
    reject("backend-local", "dependencies", "hics-fm-backend-archive", target=True)
    reject("meta", "dependencies", "hics-fm-storage")
    reject("search", "build-dependencies", "cxx-qt-build", target=True)
    reject("core", "dev-dependencies", "hics-fm-app")
    reject("ops", "dependencies", "hics-fm-test-fs")
    reject("vfs", "build-dependencies", "hics-fm-core")
    print("PASS REQ-ARC-001 workspace and nine forbidden dependency mutations")


if __name__ == "__main__":
    main()
