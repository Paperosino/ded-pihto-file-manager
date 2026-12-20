#!/usr/bin/env python3
"""REQ-API-013: compile Send + Sync assertions against the actual library artifacts."""
from html import unescape
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]
FLAGS = ["--locked", "--offline"]
ITEM = re.compile(r'href="((?:\w+/)*)(enum|struct|union|type|trait)\.(\w+)\.html"')
# Prove parametric bounds instead of instantiating each type with a convenient scalar.
PARAMETERS = {
    "hics_fm_core::SelectionContext": "<T>",
    "hics_fm_core::SelectionRename": "<T>",
    "hics_fm_ops::RetirementExecutionError": "<T>",
}
REQUIRED = set(PARAMETERS) | {
    "hics_fm_backend_archive::Archive", "hics_fm_backend_archive::Extraction",
    "hics_fm_storage::Cancellable", "hics_fm_storage::native::Browser",
    *("hics_fm_vfs::" + name for name in (
        "RegisteredWatch", "StreamSource", "StreamCursor", "StreamRead",
        "WatchSubscription", "WatchRegistration", "OpenRequest", "ReadRequest",
        "StreamSourceRequest", "StatGroup", "AclRequest", "PermissionRequest")),
}


def cargo(*args):
    return subprocess.check_output(["cargo", *args, *FLAGS], cwd=ROOT, text=True)


def inventory(doc, libraries):
    items = {}
    for lib in sorted(libraries):
        page = (doc / lib / "all.html").read_text(encoding="utf-8")
        if "List of all items" not in page:
            raise ValueError(f"{lib}: unknown Rustdoc index format")
        for module, kind, name in ITEM.findall(page):
            path = lib + "::" + module.replace("/", "::") + name
            items[path] = ("dyn " if kind == "trait" else "") + path + PARAMETERS.get(path, "")
    if missing := REQUIRED - items.keys():
        raise ValueError(f"missing public declarations: {sorted(missing)}")
    return items


def erased_requests(doc):
    """Also check the erased futures returned directly by VFS methods."""
    count = 0
    for page in (doc / "hics_fm_vfs").glob("trait.*.html"):
        body = page.read_text(encoding="utf-8")
        for raw in re.findall(r'<h4 class="code-header">(.*?)</h4>', body, re.S):
            sig = "".join(unescape(re.sub(r"<[^>]*>", "", raw)).split())
            for future in sig.split("dynFuture<")[1:]:
                # Bounds belong to the outer object, not a nested Output.
                level = 1
                for pos, char in enumerate(future):
                    level += (char == "<") - (char == ">")
                    if not level:
                        break
                if level or not future[pos+1:].startswith("+Send+Sync"):
                    raise ValueError(f"{page.name}: incomplete bounds {sig}")
                count += 1
    if not count:
        raise ValueError("missing erased VFS method declarations")
    return count


def verify(meta, libraries, mode, extra):
    flags = ["--workspace", "--lib", *extra]
    cargo("doc", "--no-deps", *flags)
    target = Path(meta["target_directory"])
    items = inventory(target / "doc", libraries)
    requests = erased_requests(target / "doc")
    artifacts = {}
    for raw in cargo("check", "--message-format=json", *flags).splitlines():
        obj = json.loads(raw)
        if obj["reason"] != "compiler-artifact" or obj["package_id"] not in meta["workspace_members"]:
            continue
        if "lib" in obj["target"]["kind"]:
            artifacts[obj["target"]["name"]] = next(f for f in obj["filenames"] if f.endswith(".rmeta"))
    if artifacts.keys() != libraries:
        raise ValueError(f"incomplete library artifacts: {libraries ^ artifacts.keys()}")
    code = ["fn shared<T: ?Sized + Send + Sync>() {}", "pub fn check<T: Send + Sync>() {"]
    code.extend(f"    shared::<{item}>();" for item in items.values())
    code.append("}")
    with tempfile.TemporaryDirectory(dir=target, prefix="api013-") as work:
        cmd = ["rustc", "--edition=2024", "--crate-type=lib", "--emit=metadata",
               "--out-dir", work, "-L", f"dependency={target}/debug/deps"]
        for lib, artifact in sorted(artifacts.items()):
            cmd.extend(["--extern", f"{lib}={artifact}"])
        subprocess.run([*cmd, "-"], cwd=ROOT, text=True, input="\n".join(code), check=True)
        for bad, trait in (("std::cell::Cell<u8>", "Sync"), ("std::sync::MutexGuard<'static, ()>", "Send")):
            probe = code[:2] + [f"shared::<{bad}>();", "}"]
            result = subprocess.run([*cmd, "-"], cwd=ROOT, text=True, input="\n".join(probe),
                                    capture_output=True)
            if not result.returncode or "E0277" not in result.stderr or f"`{trait}`" not in result.stderr:
                raise ValueError(f"negative control for {trait} failed: {result.stderr[:400]}")
    print(f"PASS REQ-API-013 {mode}: {len(items)} public types in {len(libraries)} libraries, {requests} request signatures")


def main():
    meta = json.loads(cargo("metadata", "--no-deps", "--format-version", "1"))
    libraries = {t["name"] for p in meta["packages"] if p["id"] in meta["workspace_members"]
                 for t in p["targets"] if "lib" in t["kind"]}
    verify(meta, libraries, "default", [])
    verify(meta, libraries, "all", ["--all-features"])
    print("SUMMARY api-013: 2 PASS, 0 FAIL/GAP; 1 ids covered")


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        sys.exit(f"FAIL REQ-API-013 {error}")
