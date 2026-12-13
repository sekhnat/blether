#!/bin/sh
# Packs a built Blether into blether-<arch>.tar.gz (x86_64 or aarch64, the machine's unless
# $BLETHER_ARCH says), the archive that scripts/install.sh installs and that installed copies
# update themselves from (src-tauri/src/updates.rs).
#
#   scripts/make-tarball.sh target/release/blether [out-dir]
#
# Layout: blether/{blether, VERSION, LICENSE, blether.desktop, io.github.sekhnat.Blether.metainfo.xml,
# icons/<size>.png, install.sh, uninstall.sh}. (The metainfo is for packages built from it: the
# AUR's and the Flatpak.)
# The version is the one built into the binary's tauri.conf.json, or $BLETHER_VERSION.
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
binary=${1:?usage: make-tarball.sh <binary> [out-dir]}
out=${2:-.}
version=${BLETHER_VERSION:-$(sed -n 's/^  "version": "\(.*\)",$/\1/p' "$root/src-tauri/tauri.conf.json")}
[ -n "$version" ] || { echo "make-tarball: no version" >&2; exit 1; }
arch=${BLETHER_ARCH:-$(uname -m)}
case $arch in x86_64 | aarch64) ;; *) echo "make-tarball: no builds for $arch" >&2; exit 1 ;; esac

stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
dir=$stage/blether
mkdir -p "$dir/icons"
install -m 755 "$binary" "$dir/blether"
printf '%s\n' "$version" > "$dir/VERSION"
sed 's|^Exec=blether|Exec=@EXEC@|' "$root/packaging/linux/blether.desktop" > "$dir/blether.desktop"
install -m 644 "$root/src-tauri/icons/32x32.png" "$dir/icons/32x32.png"
install -m 644 "$root/src-tauri/icons/64x64.png" "$dir/icons/64x64.png"
install -m 644 "$root/src-tauri/icons/128x128.png" "$dir/icons/128x128.png"
install -m 644 "$root/src-tauri/icons/128x128@2x.png" "$dir/icons/256x256.png"
install -m 644 "$root/src-tauri/icons/icon.png" "$dir/icons/512x512.png"
install -m 644 "$root/LICENSE" "$dir/LICENSE"
install -m 644 "$root/packaging/linux/io.github.sekhnat.Blether.metainfo.xml" "$dir/io.github.sekhnat.Blether.metainfo.xml"
install -m 755 "$root/scripts/install.sh" "$dir/install.sh"
install -m 755 "$root/scripts/uninstall.sh" "$dir/uninstall.sh"

mkdir -p "$out"
tar -C "$stage" --owner=0 --group=0 --numeric-owner -czf "$out/blether-$arch.tar.gz" blether
echo "$out/blether-$arch.tar.gz ($version)"
