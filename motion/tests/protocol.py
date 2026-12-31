"""Generate and independently recheck MotionLab evidence on the target build."""
import argparse
from hashlib import sha256
import json
import os
from pathlib import Path
import platform
import subprocess
import xml.etree.ElementTree as ET

ROOT = Path(__file__).resolve().parents[1]
MATRIX = {
    "HM-TST-001": ["reverse", "themes", "system", "playback"],
    "HM-TST-002": ["scenes", "manual"],
    "HM-TST-003": ["scenes", "manual"],
    "HM-TST-004": ["manual"],
    "HM-TST-005": ["frames"],
    "HM-TST-006": ["manual"],
    "HM-TST-007": ["variants"],
    "HM-TST-009": ["stress"],
}
TESTS = sorted({"MotionLab." + t for group in MATRIX.values() for t in group})
PROFILE = {"platform": "offscreen", "backend": "software", "scale": 1,
           "loop": "basic", "type": "Release"}


def require(ok, message):
    if not ok:
        raise ValueError(message)


def digest(path):
    require(path.is_file() and not path.is_symlink(), f"missing regular file {path}")
    return sha256(path.read_bytes()).hexdigest()


def command(*args):
    return subprocess.check_output(args, cwd=ROOT, text=True).strip()


def identity(build, stand):
    require(stand.strip(), "empty stand")
    require(not command("git", "status", "--porcelain", "--untracked-files=all", "--", "."),
            "commit Motion sources before recording")
    cache = (build / "CMakeCache.txt").read_text().splitlines()
    require("CMAKE_BUILD_TYPE:STRING=Release" in cache
            and f"CMAKE_HOME_DIRECTORY:INTERNAL={ROOT}" in cache, "incompatible build")
    module = Path("lib/qt6/qml/Hics/Motion")
    binaries = [Path(p) for p in ("bin/MotionLab", "libMotionQuick.so",
                                  "MotionSystemTests", "MotionVariantTests", "MotionStressTests", "CTestTestfile.cmake")]
    binaries.extend([module / "libMotionQuickplugin.so", module / "qmldir"])
    binaries.extend(p.relative_to(build) for p in sorted((build / module).glob("*.qml")))
    hashes = {str(p): digest(build / p) for p in binaries}
    # Some Qt SDKs embed import paths without emitting qt.conf. Pin absence too.
    config = build / "bin/qt.conf"
    hashes["bin/qt.conf"] = digest(config) if os.path.lexists(config) else None
    runtime = {}
    for line in command("ldd", build / "bin/MotionLab").splitlines():
        if line.strip().startswith(("libQt6", "libMotionQuick")):
            path = Path(line.split("=>")[1].strip().split(" (")[0]).resolve(strict=True)
            runtime[path.name] = digest(path)
    require(any(k.startswith("libQt6Core.") for k in runtime)
            and runtime.get("libMotionQuick.so") == hashes["libMotionQuick.so"], "wrong runtime")
    return dict(schema=1, revision=command("git", "rev-parse", "HEAD"),
                source=command("git", "rev-parse", "HEAD:motion"), profile=PROFILE,
                stand=stand, machine=platform.machine(), kernel=platform.release(),
                build=hashes, runtime=runtime, ctest=command("ctest", "--version").splitlines()[0],
                versions={str(p.relative_to(ROOT)): digest(p)
                          for p in sorted((ROOT / "tests").glob("*")) if p.is_file()},
                matrix=MATRIX)


def evidence(root):
    junit = root / "results.xml"
    trace = root / "capture/report.json"
    files = [junit, trace] + [root / f"capture/frames/{i}.png" for i in range(12)]
    hashes = {str(p.relative_to(root)): digest(p) for p in files}
    suite = ET.parse(junit).getroot()
    cases = suite.findall("testcase")
    require(suite.tag == "testsuite" and sorted(t.get("name") for t in cases) == TESTS
            and all(t.get("status") == "run" and not any(t.find(tag) is not None
                    for tag in ("failure", "error", "skipped")) for t in cases), "incomplete JUnit")
    trace_data = json.loads(trace.read_bytes())
    require(trace_data["passed"] is True and trace_data["scene"] == "reverse"
            and not trace_data["mismatches"] and [f["file"] for f in trace_data["frames"]]
            == [f"{i}.png" for i in range(12)], "incomplete trace")
    return hashes


def verify(root, expected, pin):
    manifest = root / "manifest.json"
    require(digest(manifest) == pin, "manifest differs from external pin")
    data = json.loads(manifest.read_bytes())
    revision = data.pop("revision")
    require(command("git", "rev-parse", "--verify", revision + ":motion") == expected["source"]
            and command("git", "rev-parse", "--verify", revision + "^{commit}") == revision,
            "unrelated revision")
    current = expected.copy()
    del current["revision"]
    require(data == dict(current, artifacts=evidence(root)), "incompatible or damaged evidence")


def record(build, root, stand):
    root.mkdir()
    subprocess.run(["cmake", "--build", build, "--target", "MotionLab", "MotionSystemTests",
                    "MotionVariantTests", "MotionStressTests", "-j2"], check=True, cwd=ROOT)
    before = identity(build, stand)
    env = dict(os.environ, QT_SCALE_FACTOR="1", QSG_RENDER_LOOP="basic",
               MOTION_EVIDENCE_FRAMES=str(root / "capture"))
    env.pop("MOTION_CAPTURE_DIR", None)
    subprocess.run(["ctest", "--test-dir", build, "-R", "^MotionLab[.]",
                    "--output-junit", root / "results.xml", "--output-on-failure"],
                   env=env, check=True, timeout=220)
    data = dict(before, artifacts=evidence(root))
    require(identity(build, stand) == before, "inputs changed during run")
    manifest = root / "manifest.json"
    with manifest.open("x") as stream:
        json.dump(data, stream, indent=2, sort_keys=True)
    pin = digest(manifest)
    verify(root, before, pin)
    print(pin)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("build", type=Path)
    parser.add_argument("bundle", type=Path)
    parser.add_argument("--stand", required=True)
    parser.add_argument("--verify", metavar="TRUSTED_SHA256")
    args = parser.parse_args()
    build, bundle = args.build.resolve(), args.bundle.resolve()
    if args.verify is None:
        record(build, bundle, args.stand)
    else:
        verify(bundle, identity(build, args.stand), args.verify)
        print("PASS MotionLab evidence", args.verify)
