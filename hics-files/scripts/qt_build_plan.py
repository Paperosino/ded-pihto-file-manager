"""Plan app-only builds for one integrator. Never executes Cargo or probes."""
import hashlib
import os
import stat
import json
from pathlib import Path
import re
import sys

LOCK = "/var/tmp/dpfm/qa.lock"
FEATURES = {"gvfs", "archive-rar", "native-sftp", "media-preview"}
DIGESTS = {"cargo_lock", "checkout", "toolchain", "native", "config"}
FIELDS = DIGESTS | {"id", "batch", "revision", "clean", "profile", "target_dir",
                    "features", "defaults", "package", "triple"}


def require(ok):
    if not ok:
        raise ValueError("invalid Qt build request")


def unique(pairs):
    result = dict(pairs)
    require(len(pairs) == len(result))
    return result


def matches(pattern, value):
    return isinstance(value, str) and re.fullmatch(pattern, value)


def validate_target(target):
    require(isinstance(target, str))
    path = Path(target)
    require(matches(r"target-[a-zA-Z0-9][a-zA-Z0-9_.-]{0,63}", path.name))
    if path.parent != Path("/var/tmp/dpfm"):
        root = os.environ.get("HICS_QA_TARGET_ROOT")
        require(root and root == str(path.parent) and path.is_absolute())
        require(not root.startswith(("/tmp/", "/dev/shm/")) and root not in ("/tmp", "/dev/shm"))
        require(path.parent.is_dir() and str(path.parent.resolve()) == root)
        info = path.parent.stat()
        require(info.st_uid == os.geteuid() and stat.S_IMODE(info.st_mode) == 0o700)
    require(not path.is_symlink() and (not path.exists() or path.is_dir()))
    require(str(path.resolve()) == target)


def build_spec(request):
    require(set(request) == FIELDS and request["clean"] is True)
    require(matches(r"[a-z][a-z0-9_-]{0,47}", request["batch"]))
    require(matches("[0-9a-f]{40}", request["revision"]))
    for field in DIGESTS:
        require(matches("[0-9a-f]{64}", request[field]))
    require(request["package"] == "hics-fm-app")
    require(request["profile"] in ("dev", "release"))
    require(request["triple"] in ("host", "x86_64-unknown-linux-gnu", "aarch64-unknown-linux-gnu"))
    target = request["target_dir"]
    validate_target(target)
    features = request["features"]
    require(type(request["defaults"]) is bool and isinstance(features, list))
    require(all(isinstance(f, str) and f in FEATURES for f in features))
    require(len(set(features)) == len(features))
    return {**{k: v for k, v in request.items() if k != "id"}, "features": sorted(features)}


def compile_args(spec):
    args = ["cargo", "build", "--locked", "--offline", "-j1", "-p", spec["package"],
            "--target-dir", spec["target_dir"]]
    if spec["triple"] != "host":
        args.extend(["--target", spec["triple"]])
    if spec["profile"] == "release":
        args.append("--release")
    if not spec["defaults"]:
        args.append("--no-default-features")
    if spec["features"]:
        args.extend(["--features", ",".join(spec["features"])])
    return args


def add_consumer(groups, steps, spec, name):
    key = hashlib.sha256(json.dumps(spec, sort_keys=True).encode()).hexdigest()
    if key not in groups:
        groups[key] = {"key": key, "build": compile_args(spec), "consumers": []}
        steps.append(groups[key])
    groups[key]["consumers"].append(name)


def plan(requests):
    """Only adjacent requests with the same explicit batch permit reordering."""
    require(isinstance(requests, list) and 0 < len(requests) <= 1024)
    seen = set()
    groups = {}
    batch = None
    steps = []
    for request in requests:
        require(isinstance(request, dict) and matches(r"[a-zA-Z0-9][a-zA-Z0-9_.-]{0,63}", request.get("id")))
        name = request["id"]
        require(name not in seen)
        seen.add(name)
        if set(request) == {"id", "barrier"} and request["barrier"] is True:
            steps.append({"separate": name})
            groups.clear()
            batch = None
            continue
        spec = build_spec(request)
        # A checkout/environment transition is a barrier even if the caller
        # accidentally repeated a batch name. Only build variants can move.
        context = {k: spec[k] for k in DIGESTS | {"revision", "batch"}}
        if batch != context:
            groups.clear()
            batch = context
        add_consumer(groups, steps, spec, name)
    builds = sum("build" in step for step in steps)
    return {"plan_only": True, "required_lock": LOCK, "requests": len(requests),
            "builds": builds, "merged": len(requests) - len(steps), "steps": steps}


def main():
    try:
        raw = sys.stdin.buffer.read(1_048_577)
        require(len(raw) <= 1_048_576)
        result = plan(json.loads(raw, object_pairs_hook=unique))
    except (ValueError, OSError, RuntimeError):
        print("Invalid Qt build plan input. No actions taken.", file=sys.stderr)
        return 2
    print(json.dumps(result, indent=2))
    return 0


def smoke_plan(levels, target):
    """One invocation, one frozen host context. Never import an external plan."""
    require(tuple(levels) in ((5, 6), (6, 5)))
    spec = {"package": "hics-fm-app", "target_dir": str(target), "profile": "dev",
            "triple": "host", "defaults": True, "features": []}
    validate_target(str(target))
    groups, steps = {}, []
    for level in levels:
        add_consumer(groups, steps, spec, level)
    step, = steps
    return step["build"] + ["--message-format=json-render-diagnostics"], step["consumers"]


if __name__ == "__main__":
    sys.exit(main())
