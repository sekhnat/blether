#!/bin/sh
# Makes a release: moves CHANGELOG.md's Unreleased section under the new version, sets the
# version everywhere it is kept, commits "Version X: <summary>" and tags vX ("Blether X").
# Pushing the tag makes .github/workflows/packages.yml build and publish the release, with
# that changelog section as its notes (scripts/changelog-notes.sh).
#
#   scripts/release.sh [--push] <X.Y.Z> "<summary>"
#
# The summary is the commit's subject after "Version X: ", a short list of the changes.
# Without --push nothing leaves this computer: check the commit, then
#   git push origin main && git push origin vX.Y.Z
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"

push=
if [ "${1:-}" = --push ]; then push=1; shift; fi
version=${1:?usage: release.sh [--push] <X.Y.Z> "<summary>"}
summary=${2:?usage: release.sh [--push] <X.Y.Z> "<summary>"}

fail() { echo "release: $*" >&2; exit 1; }

echo "$version" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+$' || fail "$version is not X.Y.Z"
[ "$(git rev-parse --abbrev-ref HEAD)" = main ] || fail "not on main"
git diff --quiet && git diff --cached --quiet || fail "the working tree has changes; commit or stash them"
git rev-parse -q --verify "refs/tags/v$version" > /dev/null && fail "v$version exists already"

current=$(sed -n 's/^  "version": "\([0-9]*\.[0-9]*\.[0-9]*\)",$/\1/p' src-tauri/tauri.conf.json)
[ -n "$current" ] || fail "no X.Y.Z version in src-tauri/tauri.conf.json"
newest=$(printf '%s\n%s\n' "$current" "$version" | sort -t. -k1,1n -k2,2n -k3,3n | tail -1)
[ "$newest" = "$version" ] && [ "$version" != "$current" ] || fail "$version is not after $current"

# The Unreleased section must say something.
notes=$(scripts/changelog-notes.sh Unreleased) || fail "CHANGELOG.md has no Unreleased section"
echo "$notes" | grep -q '^- ' || fail "CHANGELOG.md's Unreleased section lists no changes"

today=$(date -u +%Y-%m-%d)
awk -v v="$version" -v d="$today" -v cur="$current" '
  /^## \[Unreleased\]$/ { print; print ""; printf "## [%s] - %s\n", v, d; next }
  /^\[Unreleased\]: / {
    sub(/v[0-9]+\.[0-9]+\.[0-9]+\.\.\.HEAD$/, "v" v "...HEAD"); print
    printf "[%s]: https://github.com/sekhnat/blether/compare/v%s...v%s\n", v, cur, v
    next
  }
  { print }
' CHANGELOG.md > CHANGELOG.md.new
mv CHANGELOG.md.new CHANGELOG.md

# The release in the AppStream metadata, which software centres and Flathub list: the summary,
# with a capital and escaped for XML.
meta=packaging/linux/io.github.sekhnat.Blether.metainfo.xml
said=$(printf '%s' "$summary" | sed 's/&/\&amp;/g; s/</\&lt;/g; s/>/\&gt;/g')
awk -v v="$version" -v d="$today" -v s="$said" '
  { print }
  /^  <releases>$/ {
    printf "    <release version=\"%s\" date=\"%s\">\n      <description>\n        <p>%s%s.</p>\n      </description>\n    </release>\n", v, d, toupper(substr(s, 1, 1)), substr(s, 2)
  }
' "$meta" > "$meta.new"
mv "$meta.new" "$meta"

# The version: the workspace (every crate inherits it), the Tauri app and the page.
sed -i "0,/^version = \"$current\"$/s//version = \"$version\"/" Cargo.toml
sed -i "s/^  \"version\": \"$current\",$/  \"version\": \"$version\",/" src-tauri/tauri.conf.json ui/package.json
grep -q "^version = \"$version\"$" Cargo.toml || fail "Cargo.toml's version was not changed"
# Android's versionCode (scripts/android-version-code.sh), which F-Droid reads from
# tauri.conf.json, and the release's line in F-Droid's listing (fastlane/).
code=$(scripts/android-version-code.sh "$version")
sed -i "s/^      \"versionCode\": [0-9]*$/      \"versionCode\": $code/" src-tauri/tauri.conf.json
grep -q "^      \"versionCode\": $code$" src-tauri/tauri.conf.json || fail "src-tauri/tauri.conf.json's versionCode was not changed"
fastlane=fastlane/metadata/android/en-US/changelogs/$code.txt
printf '%s%s.\n' "$(printf '%s' "$summary" | cut -c1 | tr '[:lower:]' '[:upper:]')" "$(printf '%s' "$summary" | cut -c2-)" > "$fastlane"
for f in src-tauri/tauri.conf.json ui/package.json; do
  grep -q "^  \"version\": \"$version\",$" "$f" || fail "$f's version was not changed"
done
cargo update -w --quiet

git add CHANGELOG.md Cargo.toml Cargo.lock src-tauri/tauri.conf.json ui/package.json "$meta" "$fastlane"
git commit -q -m "Version $version: $summary"
git tag -a "v$version" -m "Blether $version"
echo "release: committed and tagged v$version"

if [ -n "$push" ]; then
  git push origin main
  git push origin "v$version"
else
  echo "release: push with: git push origin main && git push origin v$version"
fi
