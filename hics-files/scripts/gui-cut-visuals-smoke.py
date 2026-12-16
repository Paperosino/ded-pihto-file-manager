#!/usr/bin/env python3
"""Exercise actual GUI Cut visuals and Escape cancellation on private headless Weston; private files only."""
from fixture_checks import fixture_check
import argparse
import hashlib
import json
import os
from pathlib import Path
import signal
import subprocess
import sys

root = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(root / "tooling/qt-wayland-runtime"))
from runtime_validation import validate_runtime, RuntimeValidationError
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--weston-prefix", type=Path, default=Path("/usr"))
parser.add_argument("--binary", type=Path, default=root / "target/debug/hics-fm-app")
parser.add_argument("--output", type=Path, required=True, help="Fresh evidence directory")
parser.add_argument("--qt-wayland-runtime", type=Path, help="Private exact-version runtime prefix with lib/ and manifest.json; never installs system Qt")
parser.add_argument("--protocol-log", action="store_true", help="Record only this private session's protocol")
args = parser.parse_args()
prefix = args.weston_prefix.resolve(strict=True)
binary = args.binary.resolve(strict=True)

qt_runtime = args.qt_wayland_runtime.resolve(strict=True) if args.qt_wayland_runtime else None
qt_manifest = None
if qt_runtime:
    try:
        validated_qt = validate_runtime(qt_runtime)
    except RuntimeValidationError as error:
        parser.error(str(error))
    qt_manifest = validated_qt.manifest
weston = (prefix / "bin/weston").resolve(strict=True)
output = args.output.resolve()
if output.exists():
    parser.error("Use a fresh evidence directory")
output.mkdir(mode=0o700, parents=True)
home = output / "home"
home.mkdir(mode=0o700)
source = home / "cut name % # юникод.txt"
expected = b"private Cut visual fixture\x00\xff\n"
source.write_bytes(expected)
source_identity = (source.stat().st_dev, source.stat().st_ino)
frames = output / "frames"
frames.mkdir()
runtime = output / "run"
runtime.mkdir(mode=0o700)
environment = dict(
    PATH="/usr/bin:/bin", LANG="C.UTF-8", HOME=str(home), TMPDIR=str(runtime),
    XDG_RUNTIME_DIR=str(runtime), XDG_CONFIG_HOME=str(output / "config"),
    XDG_DATA_HOME=str(output / "data"), XDG_CACHE_HOME=str(output / "cache"),
    XDG_STATE_HOME=str(output / "state"), WAYLAND_DISPLAY="hics-fm-private-clipboard",
    DBUS_SESSION_BUS_ADDRESS="unix:path=" + str(output / "absent-session-bus"),
    DBUS_SYSTEM_BUS_ADDRESS="unix:path=" + str(output / "absent-system-bus"),
    QT_QPA_PLATFORM="wayland", QT_QPA_PLATFORMTHEME="", QT_QUICK_BACKEND="software",
    QT_WAYLAND_DISABLE_WINDOWDECORATION="1", QT_FORCE_STDERR_LOGGING="1",
    HICS_FM_SMOKE_CUT_VISUALS="1", HICS_FM_SMOKE_OUTPUT=str(output / "frame.png"),
    HICS_FM_TEST_CUT_SOURCE=source.as_uri(), HICS_FM_TEST_CUT_NAME=source.name,
    HICS_FM_TEST_CUT_FRAMES=str(frames), HICS_FM_EXPECTED_ROWS="1",

)
# Allows a verified, extracted package without installing or changing system libraries.
environment["LD_LIBRARY_PATH"] = str(prefix / "lib") + ":" + str(prefix / "lib/weston")
environment["HICS_FM_NATIVE_PEER_LD_LIBRARY_PATH"] = environment["LD_LIBRARY_PATH"]
if qt_runtime:
    environment["LD_LIBRARY_PATH"] += ":" + validated_qt.library_path
    environment["QT_QPA_PLATFORM_PLUGIN_PATH"] = str(validated_qt.qpa_platform_plugin_path)
modules = list((prefix / "lib/libweston-15").glob("*.so")) + list((prefix / "lib/weston").glob("*.so"))
environment["WESTON_MODULE_MAP"] = ";".join(path.name + "=" + str(path) for path in modules)
if args.protocol_log:
    environment["WAYLAND_DEBUG"] = "1"
def sha(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


result = dict(
    status="running", appSha256=sha(binary),
    westonSha256=sha(weston),
    scope="Synthetic private Weston GUI pointer/context Cut and CtrlX, Ctrl1..5 views, visible name opacity/badge, Escape selection and exact clipboard downgrade. Not Hyprland/external FM acceptance.",
    sourceUri=source.as_uri(),

)
if qt_manifest:
    result["qtWaylandRuntime"] = qt_manifest
record = output / "result.json"
record.write_text(json.dumps(result, indent=2) + "\n")
process = None
try:
    for phase in ("seed", "verify"):
        environment["HICS_TEST_CUT_PHASE"] = phase
        with (output / "session.log").open("w" if phase == "seed" else "a") as log:
            # Weston's built-in launch waits for compositor readiness, then exits with the client.
            process = subprocess.Popen([
                str(weston), "--backend=headless", "--renderer=pixman", "--fake-seat",
                "--shell=kiosk-shell.so", "--width=1100", "--height=760", "--idle-time=0",
                "--no-config", "--socket=hics-fm-private-clipboard", "--", str(binary), "--smoke-test",
            ], env=environment, stdout=log, stderr=log, start_new_session=True)
            status = process.wait(timeout=25)
        assert status == 0, f"Private session exited {status}; see {output / 'session.log'}"
    log = (output / "session.log").read_text()
    assert "PASS exit with active Cut" in log and "PASS clean Cut state after restart" in log, log[-5000:]
    for mode in range(5):
        assert f"PASS actual GUI Cut visuals mode {mode} " in log, log[-5000:]
        fixture_check((frames / f"cut-{mode}.png").read_bytes().startswith(b"\x89PNG\r\n\x1a\n"))
    assert "hics-fm-qml:" not in log and "hics-fm-app: GUI exited" not in log, log[-5000:]
    fixture_check(source.read_bytes() == expected, invariant="Cut/Escape changed source bytes")
    fixture_check((source.stat().st_dev, source.stat().st_ino) == source_identity, invariant="Cut/Escape replaced source")
    journal = output / "state/hics-fm/undo.jsonl"
    if journal.exists():
        events = [json.loads(line) for line in journal.read_text().splitlines()]
        fixture_check(not any(event.get("k") == "op.begin" for event in events), invariant="Cut/Escape unexpectedly began a file operation")
    result["status"] = "passed"
    print("PASS actual GUI Cut visuals five modes, Escape, exact URI downgrade and untouched source")
except BaseException:
    result["status"] = "failed"
    raise
finally:
    if process is not None and process.poll() is None:
        os.killpg(process.pid, signal.SIGTERM)
        try:
            process.wait(timeout=5)
        except subprocess.TimeoutExpired:
            os.killpg(process.pid, signal.SIGKILL)
            process.wait(timeout=5)
    record.write_text(json.dumps(result, indent=2) + "\n")
