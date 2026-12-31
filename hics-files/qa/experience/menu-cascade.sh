#!/usr/bin/env bash
# F06 — submenu cascades within free space, or becomes a Back page when neither side fits.
set -euo pipefail
umask 077
app=$(realpath "$1")
base=$(realpath -m "$2")
locale=${3:-en_US.UTF-8}
scale=${4:-100}
width=${5:-1100}
height=${6:-760}
expect_page=${7:-0}
diagonal=${8:-0}
platform=${9:-offscreen}
case "$platform" in
    offscreen|wayland) ;;
    *) echo "unsupported platform" >&2; exit 2 ;;
esac
mkdir "$base"
mkdir "$base"/{home,run,cache,config,data,state,storage}
chmod 1777 "$base/storage"
export TMPDIR="$base/run"
python3 -B scripts/view_profile.py "$base/config"
case "$scale" in
    100) ;;
    125|150|175|200) printf '\n[a11y]\nui_scale = %s\n' "$scale" >> "$base/config/hics-fm/config.toml" ;;
    *) echo "unsupported UI scale" >&2; exit 2 ;;
esac
expected_back=""
pseudo_catalog=""
app_locale="$locale"
if [[ "$locale" == "qps-ploc" ]]; then
    cp i18n/hics-files_qps-ploc.qm "$base/qps-ploc.qm"
    pseudo_catalog="/work/qps-ploc.qm"
    app_locale="en_US.UTF-8"
    if [[ -z ${HICS_F06_EXPECT_BACK:-} ]]; then
        expected_back=$(python3 -B - <<'PY'
import xml.etree.ElementTree as ET
for context in ET.parse('i18n/hics-files_qps-ploc.ts').getroot().iter('context'):
    if context.findtext('name') != 'HicsMenu':
        continue
    for message in context.iter('message'):
        if message.findtext('source') == 'Back':
            print(message.findtext('translation'), end='')
            raise SystemExit
raise SystemExit('Back translation missing')
PY
)
    fi
fi
if [[ -n ${HICS_F06_EXPECT_BACK:-} ]]; then
    expected_back=$HICS_F06_EXPECT_BACK
fi
labwc_pid=""
if [[ "$platform" == "wayland" ]]; then
    mkdir -p "$base"/labwc-{home,config,cache,data,state}
    printf '<labwc_config/>\n' > "$base/labwc-config/rc.xml"
    env -i PATH=/usr/bin:/bin HOME="$base/labwc-home" XDG_RUNTIME_DIR="$base/run" \
        XDG_CONFIG_HOME="$base/labwc-config" XDG_CACHE_HOME="$base/labwc-cache" \
        XDG_DATA_HOME="$base/labwc-data" XDG_STATE_HOME="$base/labwc-state" TMPDIR="$base/run" \
        LANG=en_US.UTF-8 WLR_BACKENDS=headless WLR_HEADLESS_OUTPUTS=1 WLR_RENDERER=gles2 \
        LIBGL_ALWAYS_SOFTWARE=1 "${HICS_F06_LABWC:-labwc}" -C "$base/labwc-config" \
        -c "$base/labwc-config/rc.xml" >"$base/labwc.log" 2>&1 &
    labwc_pid=$!
    trap 'kill "$labwc_pid" 2>/dev/null || true' EXIT
    for _ in $(seq 1 100); do
        [[ -S "$base/run/wayland-0" ]] && break
        sleep 0.1
    done
    if [[ ! -S "$base/run/wayland-0" ]]; then
        echo "no labwc socket" >&2
        tail -30 "$base/labwc.log" >&2
        exit 1
    fi
fi
g++ -shared -fPIC -o "$base/probe.so" qa/experience/menu-cascade.cpp \
    $(pkg-config --cflags --libs Qt6Quick Qt6Test)
if [[ "$platform" == "wayland" ]]; then
    qpa_env=(QT_QPA_PLATFORM=wayland WAYLAND_DISPLAY=wayland-0
             QT_WAYLAND_DISABLE_WINDOWDECORATION=1)
else
    qpa_env=(QT_QPA_PLATFORM=offscreen)
fi
app_env=(HOME=/work/home XDG_STATE_HOME=/work/state
         XDG_CACHE_HOME=/work/cache XDG_CONFIG_HOME=/work/config XDG_DATA_HOME=/work/data
         XDG_RUNTIME_DIR=/work/run TMPDIR=/work/run PATH=/usr/bin LANG="$app_locale"
         HICS_FM_PSEUDOLOCALE="$pseudo_catalog" TEST_LOCALE="$locale"
         TEST_EXPECT_PAGE="$expect_page" TEST_EXPECT_BACK="$expected_back"
         TEST_UI_SCALE="$scale" TEST_WIDTH="$width" TEST_HEIGHT="$height"
         TEST_DIAGONAL="$diagonal" "${qpa_env[@]}" QT_QUICK_BACKEND=software
         LIBGL_ALWAYS_SOFTWARE=1 LD_PRELOAD=/probe.so)
timeout 180 bwrap --die-with-parent --unshare-all --new-session \
    --ro-bind /usr /usr --ro-bind-try /var/cache/fontconfig /var/cache/fontconfig \
    --symlink usr/lib /lib --symlink usr/lib /lib64 --ro-bind /etc /etc --proc /proc --dev /dev \
    --ro-bind "$app" /app --ro-bind "$(dirname "$app")/hics-fm-preview" /hics-fm-preview \
    --ro-bind "$base/probe.so" /probe.so --bind "$base" /work --chdir /work/home \
    /usr/bin/env -i "${app_env[@]}" /app >"$base/preview.log" 2>&1 || { tail -60 "$base/preview.log" >&2; exit 1; }
if grep -E 'hics-fm-qml:|Ambiguous shortcut' "$base/preview.log" >&2; then
    exit 1
fi
grep -E '^(P |PASS)' "$base/preview.log"
