#!/usr/bin/env bash
# Linux. Pass an unmodified successful tests/install.sh workspace and a fresh output directory.
set -euo pipefail
umask 077
export LC_ALL=C
source_dir=$(realpath "$(dirname "$0")/..")
installed=$(realpath -e "$1")
out=$(realpath -m "$2")
mkdir "$out"
cd "$out"
cp -r "$source_dir/examples/core" sample
cmake -S "$source_dir" -B build -G Ninja -DHICS_MOTION_QUICK=OFF -DHICS_MOTION_LAB=OFF \
    -DCMAKE_BUILD_TYPE=Release -DCMAKE_INSTALL_PREFIX="$out/prefix"
cmake --build build -j2
cmake --install build
cmake -S sample -B client -G Ninja -DCMAKE_PREFIX_PATH="$out/prefix" --graphviz="$out/core.dot"
cmake --build client -j2
grep -F 'standalone -> Hics::MotionCore' core.dot
if grep -F 'Hics::MotionCore ->' core.dot; then
    echo 'Unexpected Core dependency' >&2
    exit 1
fi
nm -uC prefix/lib/libMotionCore.a >core.symbols
readelf -d client/standalone >core.dynamic
ldd client/standalone | tee core.ldd
ldd "$installed/client/plugin_consumer" >quick.ldd
# The interpreter and linux-vdso are not shared library dependencies.
loader=$(readelf -l client/standalone | sed -n 's/.*Requesting program interpreter: \([^]]*\)].*/\1/p')
test -n "$loader"
awk -v loader="$loader" '
    /=>/ && $1 != loader && ($3 == "not" || $1 !~ /^lib(c|m|stdc\+\+|gcc_s)\.so\.[0-9]+$/) {
        print "Unexpected runtime dependency:", $1
        exit 1
    }
' core.ldd
if grep -E 'not found|lib(KF[56]|gtk|quickshell|hics-fm|rustc)' quick.ldd; then
    exit 1
fi

# No host runtime, sockets, home, services or display. Only font configuration is shared.
# Keep the plugin at the exact absolute prefix compiled into the standalone client.
mkdir reports
sandbox=(bwrap --unshare-all --new-session --die-with-parent --cap-drop ALL
    --ro-bind /usr /usr --symlink usr/lib /lib --symlink usr/lib /lib64
    --ro-bind /etc/fonts /etc/fonts --ro-bind-try /var/cache/fontconfig /var/cache/fontconfig
    --dev /dev --proc /proc --tmpfs /tmp --dir /home/test --perms 0700 --dir /run/test
    --bind "$out/reports" /reports --ro-bind "$out/client/standalone" /standalone
    --ro-bind "$installed/relocated" "$installed/relocated"
    --ro-bind "$installed/client/Probe.qml" /client/Probe.qml
    --ro-bind "$installed/client/plugin_consumer" /client/plugin_consumer
    --chdir /tmp /usr/bin/env -i PATH=/usr/bin LANG=C.UTF-8 HOME=/home/test
    XDG_RUNTIME_DIR=/run/test QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software
    QT_FORCE_STDERR_LOGGING=1)
timeout 20 "${sandbox[@]}" strace -f -qq -e trace=%network,execve -o /reports/core /standalone
test "$(grep -c 'execve(' reports/core)" = 1
if grep -v 'execve(' reports/core; then
    echo 'Core attempted to use network or IPC' >&2
    exit 1
fi
timeout 20 "${sandbox[@]}" /client/plugin_consumer
timeout 20 "${sandbox[@]}" "$installed/relocated/bin/MotionLab" --smoke
echo 'PASS isolated core, plugin consumer and lab'
