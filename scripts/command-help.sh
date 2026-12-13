#!/bin/sh
# Writes ui/src/lib/command-help.json: WeeChat's own help for its commands (core and the
# standard plugins), shown under the command suggestions as they are typed. Run it again when
# WeeChat's major version changes:
#
#   scripts/command-help.sh
#
# It needs weechat-headless; the help is in English, from WeeChat's --doc-gen.
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/home" "$tmp/out"
weechat-headless --dir "$tmp/home" --doc-gen "$tmp/out" > "$tmp/log" 2>&1 || { cat "$tmp/log" >&2; exit 1; }
version=$(weechat-headless --version)
node "$root/ui/scripts/command-help.mjs" "$tmp/out/autogen_user_commands.en.adoc" "$version" > "$root/ui/src/lib/command-help.json"
echo "command-help: $(grep -c '"description"' "$root/ui/src/lib/command-help.json") commands from WeeChat $version" >&2
