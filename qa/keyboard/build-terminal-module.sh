#!/usr/bin/env bash
# REQ-KBD-001 §13 #71. Run under the coordinator's qa.lock.
set -euo pipefail
umask 077
export PATH=/usr/bin
readonly commit=8913504fa2ebd220ebe7c680c32954e1b3c035c5
readonly digest=40a1a032a245808588cee6f32f1891a9a3ece7fc1b657fdeb45eda55fa1a5d4b
if [[ $# != 2 ]]; then
    echo "usage: $0 LOCAL_REPOSITORY NEW_DISK_DIRECTORY|--verify-source" >&2
    exit 2
fi
repo=$(realpath -e -- "$1")
gitdir=$(env -i PATH=/usr/bin GIT_CONFIG_NOSYSTEM=1 git -C "$repo" rev-parse --absolute-git-dir)
sandbox=(bwrap --unshare-all --die-with-parent --new-session --cap-drop ALL
         --ro-bind /usr /usr --symlink usr/bin /bin --symlink usr/lib /lib
         --symlink usr/lib /lib64 --dev /dev --proc /proc --clearenv
         --setenv PATH /usr/bin --setenv LC_ALL C --setenv TZ UTC)

archive() {
    # Never consult the checkout, a branch, replace refs or a remote promisor.
    "${sandbox[@]}" --ro-bind "$gitdir" /repo --setenv GIT_CONFIG_NOSYSTEM 1 \
        --setenv GIT_NO_REPLACE_OBJECTS 1 --setenv GIT_NO_LAZY_FETCH 1 \
        /usr/bin/git --git-dir=/repo -c tar.umask=0002 archive --format=tar "$commit"
}

if [[ $2 == --verify-source ]]; then
    sum=$(archive | sha256sum)
    [[ ${sum%% *} == "$digest" ]] || { echo "unexpected git archive digest: $sum" >&2; exit 1; }
    printf '%s  %s\n' "$digest" "$commit"
    exit 0
fi
parent=$(realpath -e -- "$(dirname -- "$2")")
out="$parent/$(basename -- "$2")"
case "$(findmnt -n -T "$parent" -o FSTYPE)" in
    ""|tmpfs|ramfs) echo "need disk-backed output parent" >&2; exit 2 ;;
esac
mkdir -- "$out"
cd "$out"
archive > source.tar
printf '%s  source.tar\n' "$digest" | sha256sum --check -
printf '%s\n' "$commit" > revision
mkdir src build home tmp
tar --extract --file=source.tar --directory=src --no-same-owner --no-same-permissions
# No repository or host home is available to qmake or the compiler.
"${sandbox[@]}" --ro-bind "$out/src" /src --bind "$out/build" /build \
    --bind "$out/home" /home --bind "$out/tmp" /tmp --setenv HOME /home \
    --setenv TMPDIR /tmp --chdir /build /usr/bin/bash -euc '
        qmake6 -v
        g++ --version
        make --version
        qmake6 /src/qmltermwidget.pro
        make -j1
    ' > build.log 2>&1 || { tail -30 build.log >&2; exit 1; }

module=build/QMLTermWidget
test -s "$module/libqmltermwidget.so"
for name in qmldir QMLTermScrollbar.qml; do
    cmp "src/src/$name" "$module/$name"
done
for name in color-schemes kb-layouts; do
    diff -qr "src/lib/$name" "$module/$name"
done
test -s "$module/color-schemes/BreezeModified.colorscheme"
test -s "$module/kb-layouts/default.keytab"
(cd build && find QMLTermWidget -type f -print0 | LC_ALL=C sort -z | xargs -0 sha256sum) > module.sha256
mv -T "$module" QMLTermWidget
sha256sum --check --quiet module.sha256
printf 'QML_IMPORT_PATH=%s\n' "$out"
