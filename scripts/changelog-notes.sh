#!/bin/sh
# Prints one version's section of CHANGELOG.md, without its heading: a release's notes.
#
#   scripts/changelog-notes.sh <X.Y.Z | Unreleased>
#
# Fails when the changelog has no section for that version.
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
version=${1:?usage: changelog-notes.sh <X.Y.Z | Unreleased>}

awk -v v="$version" '
  index($0, "## [" v "]") == 1 { found = 1; inside = 1; next }
  inside && (/^## \[/ || /^\[[^]]+\]: /) { inside = 0 }
  inside { lines[++n] = $0 }
  END {
    if (!found) exit 1
    first = 1; while (first <= n && lines[first] == "") first++
    last = n; while (last >= first && lines[last] == "") last--
    for (i = first; i <= last; i++) print lines[i]
  }
' "$root/CHANGELOG.md"
