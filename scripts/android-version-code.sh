#!/bin/sh
# The Android versionCode of a version, so that every build installs over the ones before it:
#
#   X.Y.Z           → (X·10⁶ + Y·10³ + Z)·1000 + 999   a release, or a build made here
#   X.Y.Z-main.N    → (X·10⁶ + Y·10³ + Z)·1000 + N mod 999   a build of main (scripts/main-version.sh)
#
# A build of main is X.Y.Z-main.N with X.Y.Z the release that follows it, so its code sorts
# after the release before it and before the release it leads to; builds of one version
# follow their run numbers (N), wrapping only after 999 of them. A build made here has the
# release's code, so it installs over the CI build of the same version (Android refuses to go
# to a lower code). Android allows codes up to 2100000000: versions up to 2.99.x.
#
#   scripts/android-version-code.sh <version>
set -eu

v=${1:?usage: android-version-code.sh <version>}
echo "$v" | awk '
  match($0, /^([0-9]+)\.([0-9]+)\.([0-9]+)(-main\.([0-9]+))?$/) {
    split($0, p, /[.-]/)
    base = (p[1] * 1000000 + p[2] * 1000 + p[3]) * 1000
    if (index($0, "-main.")) { n = substr($0, index($0, "-main.") + 6); printf "%d\n", base + n % 999 }
    else printf "%d\n", base + 999
    ok = 1
  }
  END { if (!ok) { print "android-version-code: not X.Y.Z or X.Y.Z-main.N: " $0 > "/dev/stderr"; exit 1 } }'
