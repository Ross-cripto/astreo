#!/bin/bash
# Makes the .deb and the tarball of Astreo, in target/dist. The tarball installs for one person
# and updates itself; the .deb is updated by whoever installed it.
#
#   packaging/linux/package.sh [x86_64-unknown-linux-gnu | aarch64-unknown-linux-gnu]
#
# The program needs a glibc at least as new as that of the system it is built on.
set -euo pipefail
cd "$(dirname "$0")/../.."

target=${1:-$(rustc -vV | sed -n 's/^host: //p')}
case $target in
	x86_64-unknown-linux-gnu) arch=x86_64 deb_arch=amd64 ;;
	aarch64-unknown-linux-gnu) arch=aarch64 deb_arch=arm64 ;;
	*) echo "not a target of Linux: $target" >&2 && exit 2 ;;
esac
version=$(cargo pkgid -p astreo | sed 's/.*[#@]//')
built=${CARGO_TARGET_DIR:-target}
out=$built/dist
work=$built/package/$target
rm -rf "$work"
mkdir -p "$work" "$out"

python3 packaging/notices.py --target "$target" --out "$work/notices.txt"
ASTREO_NOTICES="$(cd "$work" && pwd)/notices.txt" \
	cargo build --release --locked -p astreo --target "$target"
binary=$built/$target/release/astreo

# What the desktop needs to know of Astreo, under `share`.
describe() {
	mkdir -p "$1/applications" "$1/metainfo"
	cp packaging/linux/astreo.desktop "$1/applications/"
	sed "s/@VERSION@/$version/; s/@DATE@/$(date -u +%F)/" packaging/linux/astreo.metainfo.xml \
		>"$1/metainfo/astreo.metainfo.xml"
	for icon in packaging/icons/linux/*.png; do
		size=$(basename "$icon" .png)
		mkdir -p "$1/icons/hicolor/${size}x$size/apps"
		cp "$icon" "$1/icons/hicolor/${size}x$size/apps/astreo.png"
	done
}

tarball=$work/tarball/astreo
mkdir -p "$tarball"
cp "$binary" LICENSE "$work/notices.txt" packaging/linux/install.sh \
	packaging/linux/bwrap.apparmor "$tarball/"
chmod 755 "$tarball/astreo" "$tarball/install.sh"
# This file is what lets a copy replace itself.
: >"$tarball/self-update"
describe "$tarball/share"
tar -czf "$out/astreo-$version-linux-$arch.tar.gz" -C "$work/tarball" astreo

deb=$work/deb
mkdir -p "$deb/DEBIAN" "$deb/usr/bin" "$deb/usr/share/doc/astreo" "$deb/usr/share/astreo"
cp packaging/linux/bwrap.apparmor "$deb/usr/share/astreo/"
cp packaging/linux/postinst packaging/linux/prerm "$deb/DEBIAN/"
chmod 755 "$deb/DEBIAN/postinst" "$deb/DEBIAN/prerm"
cp "$binary" "$deb/usr/bin/astreo"
chmod 755 "$deb/usr/bin/astreo"
cp "$work/notices.txt" "$deb/usr/share/doc/astreo/copyright"
describe "$deb/usr/share"
cat >"$deb/DEBIAN/control" <<CONTROL
Package: astreo
Version: $version
Architecture: $deb_arch
Maintainer: The Astreo authors
Section: devel
Priority: optional
Homepage: https://github.com/Ross-cripto/astreo
Depends: bubblewrap (>= 0.8), util-linux, curl, git, libc6, libfontconfig1, libvulkan1, libwayland-client0, libx11-xcb1, libxcb1, libxkbcommon0, libxkbcommon-x11-0
Recommends: mesa-vulkan-drivers
Installed-Size: $(du -sk "$deb/usr" | cut -f1)
Description: work with coding agents
 Astreo puts coding agents to work on your projects, each task in its own
 copy and fenced in, and shows you what they change before it goes anywhere.
CONTROL
dpkg-deb --build --root-owner-group "$deb" "$out/astreo_${version}_$deb_arch.deb"
