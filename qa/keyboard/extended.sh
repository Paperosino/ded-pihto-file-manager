#!/usr/bin/env bash
# REQ-KBD-131 §8.2, additional workflows beyond the twenty in §15.
set -euo pipefail
umask 077
mkdir "$2"
for suite in grouping projections tabs search picker split preview template regex vim-ex danger-confirm tree-walk create-link vim-keys vim-dot; do
    bash "qa/keyboard/$suite.sh" "$1" "$2/$suite"
done
bash qa/keyboard/side-preview.sh "$1" "$2/side-preview" | tee "$2/side-preview.log"
bash qa/keyboard/side-preview.sh "$1" "$2/preview-context" context | tee "$2/preview-context.log"
bash qa/keyboard/preview.sh "$1" "$2/navigation" navigation
bash qa/keyboard/copy-pause-f5.sh "$1" "$2/operation-center" center
for mode in dialog-motion tabs-motion search-motion views-motion menu-motion folder-motion motion history history-columns commands; do
    bash qa/keyboard/preview.sh "$1" "$2/$mode" "$mode"
done
bash qa/keyboard/surfaces.sh "$1" "$2/bookmarks" bookmarks
bash qa/keyboard/routes.sh "$1" "$2/ancestors" ancestors
bash qa/keyboard/routes.sh "$1" "$2/transfers" transfers
bash qa/keyboard/ops-extended.sh "$1" "$2/ops-extended" errors
bash qa/keyboard/create-link.sh "$1" "$2/hard-link" hard
bash qa/keyboard/hard-reload.sh "$1" "$2/hard-reload" | tee "$2/hard-reload.log"
bash qa/keyboard/refresh-thumbnails.sh "$1" "$2/refresh-thumbnails" | tee "$2/refresh-thumbnails.log"
TMPDIR=$(realpath "$2") QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software QSG_RENDER_LOOP=basic QML_DISABLE_DISK_CACHE=1 \
    timeout 20 python3 -B qa/keyboard/keymap.py --extended "$2" --qt
