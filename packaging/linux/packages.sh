#!/usr/bin/env bash
# Private x86-64 test packages. Build only from our own trusted makepkg output.
set -euo pipefail
export LC_ALL=C
input=$(realpath "${1:?trusted pacman package}")
out=$(realpath "${2:?existing output directory}")
work=$(mktemp -d "${TMPDIR:-/var/tmp}/dpfm-bundle.XXXXXXXX")
trap 'rm -rf -- "$work"' EXIT
version=$(awk -F= '/^pkgver=/{print $2}' packaging/arch/PKGBUILD)
release=$(awk -F= '/^pkgrel=/{print $2}' packaging/arch/PKGBUILD)
[[ $(pacman -Qp "$input") == "dpfm $version-$release" ]]
mkdir "$work/arch"
bsdtar -xf "$input" -C "$work/arch" usr
python3 -B packaging/linux/runtime.py "$work/arch" "$work/stage"
cd "$work"
tar --sort=name --owner=0 --group=0 -C stage -cf - usr | zstd -T2 -6 -o "$out/dpfm-$version-$release-linux-x86_64.tar.zst"
mkdir stage/DEBIAN
cat >stage/DEBIAN/control <<DEB
Package: dpfm
Version: $version-$release
Architecture: amd64
Section: utils
Priority: optional
Maintainer: DPFM developers <dpfm@example.invalid>
Depends: libc6 (>= 2.44)
Recommends: bubblewrap, xdg-desktop-portal, gvfs, fonts-dejavu-core, dbus-user-session
Conflicts: ded-pihto
Installed-Size: $(du -sk stage/usr | cut -f1)
Description: Ded Pihto File Manager for Wayland (preview)
 Standalone Qt Quick file manager with a private runtime. Requires Linux 6.18+.
DEB
dpkg-deb --root-owner-group -Zzstd -z5 --threads-max=2 -b stage "$out/dpfm_${version}-${release}_amd64.deb"
rpm --dbpath "$work/rpmdb" --initdb
for target in fc45 suse; do
    if [[ $target == fc45 ]]; then
        extras='bubblewrap, xdg-desktop-portal, gvfs, dejavu-sans-fonts'
    else
        extras='bubblewrap, xdg-desktop-portal, gvfs, dejavu-fonts'
    fi
    cat >dpfm.spec <<SPEC
%global __os_install_post %{nil}
%global _build_id_links none
%global _binary_payload w5.zstdio
Name: dpfm
Version: $version
Release: $release.$target
Summary: Ded Pihto File Manager for Wayland (preview)
License: GPL-3.0-or-later
URL: https://github.com/Paperosino/ded-pihto-file-manager
ExclusiveArch: x86_64
AutoReqProv: no
Requires: glibc >= 2.44
Recommends: $extras
Conflicts: ded-pihto
%description
Standalone Qt Quick file manager with a private runtime. Requires Linux 6.18+.
%install
mkdir -p "%{buildroot}"
cp -a "$work/stage/usr" "%{buildroot}/"
%files
%defattr(-,root,root,-)
/usr/bin/dpfm*
/usr/lib/dpfm/runtime
/usr/libexec/dpfm
/usr/share/applications/org.dpfm.DPFM.desktop
/usr/share/icons/hicolor/*/apps/org.dpfm.DPFM*
/usr/share/licenses/dpfm
/usr/share/dpfm
SPEC
    rpmbuild --dbpath "$work/rpmdb" --define "_topdir $work/rpmbuild" --define "_rpmdir $out" \
      --define '_rpmfilename %{NAME}-%{VERSION}-%{RELEASE}.%{ARCH}.rpm' -bb dpfm.spec
done
mkdir stage/install
printf '%s\n' "dpfm: dpfm (Ded Pihto File Manager)" "dpfm:" \
    "dpfm: Wayland preview. Requires x86-64, glibc 2.44 and Linux 6.18+." >stage/install/slack-desc
tar --sort=name --owner=0 --group=0 -C stage -cf - usr install | xz -T2 -2 >"$out/dpfm-$version-x86_64-${release}_local.txz"
