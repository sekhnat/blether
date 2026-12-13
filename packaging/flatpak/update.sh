#!/bin/sh
# Points packaging/flatpak/io.github.sekhnat.Blether.yml at a release: the URL and sha256 of
# each architecture's archive, downloaded from the release.
#
#   packaging/flatpak/update.sh 0.18.0
set -eu

version=${1:?usage: update.sh <X.Y.Z>}
manifest=$(cd "$(dirname "$0")" && pwd)/io.github.sekhnat.Blether.yml
url=https://github.com/sekhnat/blether/releases/download/v$version
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

for arch in x86_64 aarch64; do
  curl -fsSL --retry 2 -o "$tmp/$arch.tar.gz" "$url/blether-$arch.tar.gz" || { echo "update.sh: no $url/blether-$arch.tar.gz" >&2; exit 1; }
  sum=$(sha256sum "$tmp/$arch.tar.gz" | cut -d' ' -f1)
  # The url line of this architecture's archive, then the sha256 line after it.
  awk -v arch="$arch" -v url="$url/blether-$arch.tar.gz" -v sum="$sum" '
    /only-arches: \[/ { mine = index($0, "[" arch "]") > 0 }
    mine && /^ *url: / { sub(/url: .*/, "url: " url) }
    mine && /^ *sha256: / { sub(/sha256: .*/, "sha256: " sum); mine = 0 }
    { print }
  ' "$manifest" > "$tmp/manifest" && cat "$tmp/manifest" > "$manifest"
  echo "$arch: $sum"
done
