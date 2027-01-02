#!/usr/bin/env bash
# REQ-KBD-040. Run under the coordinator's QA lock with a private Weston socket.
set -euo pipefail
umask 077
[[ $# == 3 && -S $3 && -x /usr/bin/kitty ]] || exit 2
app=$(realpath -e "$1")
out=$(realpath -m "$2")
socket=$(realpath -e "$3")
case "$(findmnt -n -T "$(dirname "$out")" -o FSTYPE)" in
    ""|tmpfs|ramfs) exit 2 ;;
esac
mkdir "$out"
export TMPDIR="$out"
sha256sum "$app" /usr/bin/kitty > "$out/inputs.sha256"
bash qa/keyboard/rename.sh "$app" "$out/rename" alt-r
bash qa/keyboard/terminal-panel.sh "$app" "$out/terminal" external-alt "$socket"
sha256sum --quiet -c "$out/inputs.sha256"
echo 'PASS keyboard Alt+R file identity and Alt+T Kitty PTY target'
