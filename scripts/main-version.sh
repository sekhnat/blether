#!/bin/sh
# The version of a build of main: the next patch release after the one in tauri.conf.json,
# with -main.<n>. 0.4.0 and n=57 give 0.4.1-main.57, which semver orders after 0.4.0 and
# before 0.4.1, so installs following main move on to every newer build, and to the release.
#
#   scripts/main-version.sh <n>     (in CI: $GITHUB_RUN_NUMBER)
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
n=${1:?usage: main-version.sh <build-number>}
version=$(sed -n 's/^  "version": "\([0-9]*\.[0-9]*\.[0-9]*\)",$/\1/p' "$root/src-tauri/tauri.conf.json")
[ -n "$version" ] || { echo "main-version: no X.Y.Z version in tauri.conf.json" >&2; exit 1; }
echo "$version" | awk -F. -v n="$n" '{ printf "%d.%d.%d-main.%d\n", $1, $2, $3 + 1, n }'
