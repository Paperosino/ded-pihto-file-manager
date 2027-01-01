#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
export TMPDIR=${TMPDIR:-/var/tmp/dpfm/tmp}
mkdir -p "$TMPDIR"
task_build=$(mktemp -d)
trap 'rm -rf "$task_build"' EXIT
qt_moc="$(pkg-config --variable=libexecdir Qt6Core)/moc"
"$qt_moc" crates/hics-fm-qt/cpp/portal_client.h -o "$task_build/moc_portal_client.cpp"
"$qt_moc" tests/portal.cpp -o "$task_build/portal.moc"
private=()
for module in Core Gui WaylandClient; do
    qtroot=$(pkg-config --variable=includedir Qt6"$module")
    version=$(pkg-config --modversion Qt6"$module")
    private+=(-I"$qtroot/Qt$module/$version" -I"$qtroot/Qt$module/$version/Qt$module")
done
private+=(-I"$qtroot/QtWaylandGlobal/$version")
c++ "${private[@]}" -std=c++23 -fPIC -Icrates/hics-fm-qt/cpp -I"$task_build" tests/portal.cpp \
    crates/hics-fm-qt/cpp/portal_client.cpp "$task_build/moc_portal_client.cpp" \
    $(pkg-config --cflags --libs Qt6Core Qt6DBus Qt6Gui Qt6WaylandClient) -o "$task_build/test-portal"
cat > "$task_build/bus.conf" <<CONFIG
<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN" "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig><type>session</type><listen>unix:tmpdir=$task_build</listen><auth>EXTERNAL</auth>
<policy context="default"><allow send_destination="*"/><allow receive_sender="*"/><allow own="*"/></policy>
</busconfig>
CONFIG
if [[ ${HICS_PORTAL_SANDBOX:-0} == 1 ]]; then
    exec_sandbox=(bwrap --die-with-parent --unshare-net --ro-bind / / --dev-bind /dev/null /dev/null --bind "$task_build" "$task_build" --setenv TMPDIR "$task_build" --setenv HOME "$task_build" --unsetenv DBUS_SESSION_BUS_ADDRESS)
else
    exec_sandbox=()
fi
"${exec_sandbox[@]}" dbus-run-session --config-file="$task_build/bus.conf" -- "$task_build/test-portal"
HICS_TEST_PROTECTED=1 "${exec_sandbox[@]}" dbus-run-session --config-file="$task_build/bus.conf" -- "$task_build/test-portal"
