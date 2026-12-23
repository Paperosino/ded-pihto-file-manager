#!/usr/bin/env python3
"""Exercise stock Qt foreign clipboard and actual GUI Paste on private headless Weston; private files only."""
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
parser.add_argument("--cut", action="store_true")
parser.add_argument("--expect-unsupported", action="store_true", help="Require explicit rejection on stock Qt, without mutations")
parser.add_argument("--profile", choices=["nautilus","dolphin","thunar"])
parser.add_argument("--peer-binary", type=Path, required=True)
parser.add_argument("--trigger", choices=["context", "keyboard"], required=True)
parser.add_argument("--qt-wayland-runtime", type=Path, help="Private exact-version runtime prefix with lib/ and manifest.json; never installs system Qt")
parser.add_argument("--raw-uri", action="store_true", help="Bus-less wire URI fixture, without portal synthesis")
parser.add_argument("--protocol-log", action="store_true", help="Record only this private session's protocol")
args = parser.parse_args()
prefix = args.weston_prefix.resolve(strict=True)
binary = args.binary.resolve(strict=True)
peer = args.peer_binary.resolve(strict=True)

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
destination = home / "destination"
destination.mkdir()
decoy = destination / "decoy.txt"
decoy.write_bytes(b"must stay")
source = Path(os.fsdecode(os.fsencode(home) + b"/raw-\xff%#.bin"))
expected = b"actual GUI paste fixture\x00\xff\n"
source.write_bytes(expected)
source_identity = (source.stat().st_dev, source.stat().st_ino)
target = destination / source.name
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
    HICS_FM_SMOKE_FOREIGN_PASTE="1", HICS_FM_FOREIGN_PASTE_PEER=str(peer),
    HICS_FM_TEST_PASTE_SOURCE=source.as_uri(), HICS_FM_TEST_PASTE_TARGET=destination.as_uri(),
    HICS_FM_TEST_PASTE_DECOY=decoy.as_uri(), HICS_FM_TEST_PASTE_RESULT=target.as_uri(),
    HICS_FM_TEST_PASTE_CUT="1" if args.cut else "0", HICS_FM_TEST_PASTE_TRIGGER=args.trigger, HICS_FM_SMOKE_OUTPUT=str(output / "frame.png"),
    HICS_FM_EXPECTED_ROWS="2",
)
# Allows a verified, extracted package without installing or changing system libraries.
if args.profile:
    environment["HICS_TEST_OFFER_PROFILE"] = args.profile
environment["LD_LIBRARY_PATH"] = str(prefix / "lib") + ":" + str(prefix / "lib/weston")
environment["HICS_FM_NATIVE_PEER_LD_LIBRARY_PATH"] = environment["LD_LIBRARY_PATH"]
if qt_runtime:
    environment["LD_LIBRARY_PATH"] += ":" + validated_qt.library_path
    environment["QT_QPA_PLATFORM_PLUGIN_PATH"] = str(validated_qt.qpa_platform_plugin_path)
modules = list((prefix / "lib/libweston-15").glob("*.so")) + list((prefix / "lib/weston").glob("*.so"))
environment["WESTON_MODULE_MAP"] = ";".join(path.name + "=" + str(path) for path in modules)
if args.expect_unsupported:
    if qt_runtime:
        parser.error("unsupported gate requires stock Qt")
    environment["HICS_TEST_UNSUPPORTED_PASTE"] = "1"
if args.raw_uri:
    environment["HICS_PEER_RAW_URI"] = "1"
    if not args.protocol_log:
        parser.error("raw URI acceptance requires protocol evidence")
if args.protocol_log:
    environment["WAYLAND_DEBUG"] = "1"
def sha(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


result = dict(
    status="running", appSha256=sha(binary), peerSha256=sha(peer),
    westonSha256=sha(weston),
    scope="Synthetic private Weston actual own Cut -> stock Qt peer owner replacement -> native clipboard reader -> context Paste/CtrlV; real filesystem bytes and committed journal. Peer lacks HICS clipboard extension. Not Hyprland/external FM interoperability or cancel acceptance.",
    cut=args.cut, trigger=args.trigger, sourceUri=source.as_uri(), destinationUri=target.as_uri(),
)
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
    marker = "PASS foreign GUI unsupported" if args.expect_unsupported else "PASS foreign GUI Paste"
    assert marker in log, log[-5000:]
    assert "PASS foreign GUI prelude actual own Cut exact source and visible cut state" in log, log[-5000:]
    assert "PASS foreign GUI real compositor owner loss cleared own Cut before Paste" in log, log[-5000:]
    if args.raw_uri:
        wire = log.split("PASS foreign GUI real compositor owner loss cleared own Cut before Paste", 1)[-1]
        fixture_check(any(" -> wl_data_offer" in line and '.receive("text/uri-list",' in line
                          for line in wire.splitlines()), invariant="client receives actual URI offer")
        result["rawUriReceived"] = True
    result["actualOwnCutOwnerLoss"] = True
    fixture_check('"hicsClipboardExtension":false' in log, invariant="peer did not attest stock Qt")
    fixture_check('"pointerEntered":true' in log, invariant="peer did not receive native pointer Enter")
    fixture_check('"published":true' in log, invariant="peer did not publish")
    if args.profile:
        marker = next(line for line in log.splitlines() if '"offerProfile"' in line)
        offer = json.loads(marker[marker.index('{'):])
        gnome = 'x-special/gnome-copied-files'
        profile_formats = {'nautilus': {gnome,'text/uri-list'}, 'thunar': {gnome},
                    'dolphin': {'text/uri-list','application/x-kde-cutselection'}}
        assert offer['offerProfile'] == args.profile and set(offer['offered']) == profile_formats[args.profile], offer
        result['offer'] = offer
    result["peerUsesStockQt"] = True
    result["peerNativePointerEnter"] = True
    assert "hics-fm-qml:" not in log and "hics-fm-app: GUI exited" not in log, log[-5000:]
    fixture_check((output / "frame.png").read_bytes().startswith(b"\x89PNG\r\n\x1a\n"))
    if args.expect_unsupported:
        fixture_check(not os.path.lexists(target))
        fixture_check(decoy.read_bytes() == b"must stay" and source.read_bytes() == expected)
        fixture_check((source.stat().st_dev, source.stat().st_ino), '==', source_identity)
        journal = output / "state/hics-fm/undo.jsonl"
        fixture_check(not journal.exists() or not journal.read_bytes())
        result.update(status="passed", scope="Owner replacement followed by visible unsupported-runtime rejection")
        print("PASS owner loss, explicit unsupported-runtime error, untouched source and destination")
    else:
        fixture_check(target.read_bytes(), '==', expected)
        fixture_check(decoy.read_bytes(), '==', b"must stay")
        events = [json.loads(line) for line in (output / "state/hics-fm/undo.jsonl").read_text().splitlines()]
        begins = [event for event in events if event.get("k") == "op.begin" and event.get("kind") == ("rename" if args.cut else "copy")]
        fixture_check(begins, invariant="actual Paste did not journal the requested operation")
        operation = begins[-1]["op"]
        fixture_check(any(event.get("k") == "op.commit" and event.get("op") == operation for event in events), invariant="Paste was not committed")
        if args.cut:
            fixture_check(not source.exists(), invariant="committed Cut Paste left the original path")
            fixture_check((target.stat().st_dev, target.stat().st_ino) == source_identity, invariant="same-filesystem move lost identity")
        else:
            fixture_check(source.read_bytes(), '==', expected)
            fixture_check((source.stat().st_dev, source.stat().st_ino), '==', source_identity)
        result["status"] = "passed"
        print("PASS foreign GUI", "Cut" if args.cut else "Copy", "Paste", args.trigger, "raw URI, bytes and committed journal")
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
