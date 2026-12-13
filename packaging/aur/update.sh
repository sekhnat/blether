#!/bin/sh
# Points packaging/aur/blether-bin at a release: sets pkgver (pkgrel back to 1), the sha256 of
# each architecture's archive, downloaded from the release, and writes .SRCINFO (makepkg).
#
#   packaging/aur/update.sh 0.18.0
#
# Then publish: copy PKGBUILD and .SRCINFO into a clone of ssh://aur@aur.archlinux.org/blether-bin.git,
# commit and push (from the maintainer's AUR account).
set -eu

version=${1:?usage: update.sh <X.Y.Z>}
dir=$(cd "$(dirname "$0")/blether-bin" && pwd)
url=https://github.com/sekhnat/blether/releases/download/v$version
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

sum() {
  curl -fsSL --retry 2 -o "$tmp/$1" "$url/$1" || { echo "update.sh: no $url/$1" >&2; exit 1; }
  sha256sum "$tmp/$1" | cut -d' ' -f1
}
x86=$(sum blether-x86_64.tar.gz)
arm=$(sum blether-aarch64.tar.gz)

sed -i \
  -e "s/^pkgver=.*/pkgver=$version/" \
  -e "s/^pkgrel=.*/pkgrel=1/" \
  -e "s/^sha256sums_x86_64=.*/sha256sums_x86_64=('$x86')/" \
  -e "s/^sha256sums_aarch64=.*/sha256sums_aarch64=('$arm')/" \
  "$dir/PKGBUILD"
(cd "$dir" && makepkg --printsrcinfo > .SRCINFO)
echo "blether-bin $version: x86_64 $x86, aarch64 $arm"
