# Sourced by isolated Qt probes before bwrap. Caller supplies preload.
display=()
platform=(QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software)
if [[ -n ${HICS_UX_FRAMES:-} ]]; then
    [[ -S "$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY" ]]
    display+=(--ro-bind "$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY" /work/run/display
              --ro-bind "$HICS_UX_FRAMES" /frames.so --ro-bind /sys /sys --dev-bind /dev/dri /dev/dri)
    for node in /dev/nvidia[0-9]* /dev/nvidiactl /dev/nvidia-modeset /dev/nvidia-uvm; do
        if [[ -c $node ]]; then display+=(--dev-bind "$node" "$node"); fi
    done
    platform=(QT_QPA_PLATFORM=wayland QT_FORCE_STDERR_LOGGING=1 WAYLAND_DISPLAY=display QSG_RHI_BACKEND=opengl
              HICS_FM_REDUCED_MOTION="${HICS_FM_REDUCED_MOTION:-0}")
    preload="/frames.so:$preload"
fi
