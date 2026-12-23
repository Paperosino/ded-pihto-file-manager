#!/usr/bin/env python3
"""Exercise Qt's real Wayland clipboard on private headless Weston; never the host socket."""
from fixture_checks import fixture_check
import argparse
import hashlib
import json
import os
from pathlib import Path
import signal
import re
import subprocess
import sys

root = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(root / "tooling/qt-wayland-runtime"))
from runtime_validation import validate_runtime, RuntimeValidationError
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--weston-prefix", type=Path, default=Path("/usr"))
parser.add_argument("--binary", type=Path, default=root / "target/debug/hics-fm-app")
parser.add_argument("--output", type=Path, required=True, help="Fresh evidence directory")
parser.add_argument("--peer-binary", type=Path, help="Independent Qt Wayland peer; requires app peer smoke wiring")
parser.add_argument("--qt-wayland-runtime", type=Path, help="Private exact-version runtime prefix with lib/ and manifest.json; never installs system Qt")
parser.add_argument("--protocol-log", action="store_true", help="Record only this private session's protocol")
args = parser.parse_args()
prefix = args.weston_prefix.resolve(strict=True)
binary = args.binary.resolve(strict=True)
peer = args.peer_binary.resolve(strict=True) if args.peer_binary else None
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
(home / "folder").mkdir()
(home / "file2.txt").write_bytes(b"second file")
(home / "file10.txt").write_bytes(b"tenth file")
runtime = output / "run"
runtime.mkdir(mode=0o700)
(output / "tmp").mkdir(mode=0o700)
environment = dict(
    # This fixture deliberately has no session bus. Exercise raw URIs on stock Qt.
    HICS_PEER_RAW_URI="1", CUDA_CACHE_PATH=str(output / "cache" / "cuda"),
    QT_FFMPEG_DECODING_HW_DEVICE_TYPES=",", QT_FFMPEG_ENCODING_HW_DEVICE_TYPES=",",
    PATH="/usr/bin:/bin", LANG="C.UTF-8", HOME=str(home), TMPDIR=str(output / "tmp"),
    XDG_RUNTIME_DIR=str(runtime), XDG_CONFIG_HOME=str(output / "config"),
    XDG_DATA_HOME=str(output / "data"), XDG_CACHE_HOME=str(output / "cache"),
    XDG_STATE_HOME=str(output / "state"), WAYLAND_DISPLAY="hics-fm-private-clipboard",
    DBUS_SESSION_BUS_ADDRESS="unix:path=" + str(output / "absent-session-bus"),
    DBUS_SYSTEM_BUS_ADDRESS="unix:path=" + str(output / "absent-system-bus"),
    QT_QPA_PLATFORM="wayland", QT_QPA_PLATFORMTHEME="", QT_QUICK_BACKEND="software",
    QT_WAYLAND_DISABLE_WINDOWDECORATION="1", QT_FORCE_STDERR_LOGGING="1",
    HICS_FM_SMOKE_NATIVE_CLIPBOARD="1", HICS_FM_SMOKE_OUTPUT=str(output / "frame.png"),
    HICS_FM_EXPECTED_ROWS="3",
)
if peer:
    environment["HICS_FM_NATIVE_CLIPBOARD_PEER"] = str(peer)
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
    scope="Private Weston headless/pixman/fake seat; own Qt publication and immutable owned snapshot, not foreign FD receive, Hyprland or external FM interoperability",
)
if peer:
    result["peerSha256"] = sha(peer)
    result["scope"] = "Private Weston: stock Qt peer cut -> actual FolderModel own Copy -> stock Qt peer copy with raw URIs; transport only, no user Paste workflow/Hyprland/external FM acceptance"
    result["peerExpectedStockQt"] = True
if qt_manifest:
    result["qtWaylandRuntime"] = qt_manifest
record = output / "result.json"
record.write_text(json.dumps(result, indent=2) + "\n")
process = None
try:
    with (output / "session.log").open("w") as log:
        # Weston's built-in launch waits for compositor readiness, then exits with the client.
        process = subprocess.Popen([
            str(weston), "--backend=headless", "--renderer=pixman", "--fake-seat",
            "--shell=kiosk-shell.so", "--width=1100", "--height=760", "--idle-time=0",
            "--no-config", "--socket=hics-fm-private-clipboard", "--", str(binary), "--smoke-test",
        ], env=environment, stdout=log, stderr=log, start_new_session=True)
        status = process.wait(timeout=25)
    log = (output / "session.log").read_text()
    assert status == 0, f"Private session exited {status}; see {output / 'session.log'}"
    assert "PASS: native Wayland pending Copy -> sync -> owned snapshot" in log, log[-4000:]
    if peer and args.protocol_log:
        requests = re.findall(r'-> wl_data_offer#\d+\.receive\("text/uri-list",', log)
        fixture_check(len(requests), '>=', 2, invariant="missing both raw URI receives")
    if peer:
        assert "PASS: independent native Wayland peer -> exact raw URI cut/copy receive cycles" in log, log[-4000:]
        assert "PASS: independent stock Wayland peer -> second exact raw URI copy after own publication lost" in log, log[-4000:]
        assert "PASS: native peer-cycle actual FolderModel Copy -> owned snapshot" in log, log[-4000:]
    assert "hics-fm-qml:" not in log and "hics-fm-app: GUI exited" not in log, log[-4000:]
    fixture_check((output / "frame.png").read_bytes().startswith(b"\x89PNG\r\n\x1a\n"))
    result["status"] = "passed"
    if peer:
        result["peerUsesStockQt"] = True
        print("PASS: private Weston stock peer cut -> actual own Copy -> stock peer copy; exact raw URIs")
    else:
        print("PASS: private Weston native pending Copy -> publication -> sync -> owned snapshot")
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
