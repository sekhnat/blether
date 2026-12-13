#!/bin/sh
# Installs Blether for this user, without an AppImage: the program, a menu entry and icons
# under ~/.local. Installed this way, Blether updates itself (Settings → About).
#
#   curl -fsSL https://raw.githubusercontent.com/sekhnat/blether/main/scripts/install.sh | sh
#   sh install.sh [--channel releases|main] [--prefix DIR] [--file blether-<arch>.tar.gz]
#
# Options:
#   --channel releases|main  What to install and then update to: the latest release (default),
#                            or the latest build of the main branch.
#   --prefix DIR             Where to install (default ~/.local): DIR/lib/blether, DIR/bin,
#                            DIR/share/applications and DIR/share/icons.
#   --file TARBALL           Install this blether-x86_64.tar.gz (or -aarch64) instead of
#                            downloading the one for this machine.
#   --ignore-deps            Install even if libraries Blether needs are missing.
#   --quiet                  Only print errors.
#
# Run from an unpacked blether-<arch>.tar.gz, it installs that copy (Blether updates itself
# this way). Uninstall with DIR/lib/blether/uninstall.sh.
set -eu

REPO=https://github.com/sekhnat/blether
# The key Blether's builds are signed with (tauri.conf.json, plugins.updater.pubkey).
PUBKEY=RWSHeFlC7yiKB/X5YyxKUvlK371BiDTa0byUXE/xkqG7dkQA5Onnr4qu

channel=
prefix=
file=
from=
ignore_deps=
quiet=

say() { [ -n "$quiet" ] || printf '%s\n' "$*"; }
die() { printf 'blether install: %s\n' "$*" >&2; exit 1; }

while [ $# -gt 0 ]; do
  case $1 in
    --channel) channel=${2:?--channel needs releases or main}; shift ;;
    --channel=*) channel=${1#*=} ;;
    --prefix) prefix=${2:?--prefix needs a directory}; shift ;;
    --prefix=*) prefix=${1#*=} ;;
    --file) file=${2:?--file needs a tarball}; shift ;;
    --file=*) file=${1#*=} ;;
    --from-dir) from=${2:?--from-dir needs a directory}; shift ;;
    --ignore-deps) ignore_deps=1 ;;
    --quiet) quiet=1 ;;
    -h | --help)
      if [ -f "$0" ]; then sed -n '2,/^set -eu/p' "$0" | sed '$d; s/^# \{0,1\}//'
      else echo "usage: install.sh [--channel releases|main] [--prefix DIR] [--file TARBALL] [--ignore-deps] [--quiet]"; fi
      exit 0 ;;
    *) die "unknown option $1 (see --help)" ;;
  esac
  shift
done

case ${channel:-releases} in releases | main) ;; *) die "--channel is releases or main, not $channel" ;; esac
arch=$(uname -m)
case $arch in
  x86_64 | aarch64) ;;
  arm64) arch=aarch64 ;;
  *) die "builds are for x86_64 and aarch64; this is $arch" ;;
esac
if [ -z "$prefix" ]; then
  [ "$(id -u)" != 0 ] || die "this installs for one user; run it as that user (or give --prefix)"
  prefix=$HOME/.local
fi
mkdir -p "$prefix" 2>/dev/null || die "cannot create $prefix"
prefix=$(cd "$prefix" && pwd)
[ -w "$prefix" ] || die "$prefix is not writable"

lib=$prefix/lib/blether
bindir=$prefix/bin
apps=$prefix/share/applications
icons=$prefix/share/icons/hicolor

# Keep the channel of an earlier install unless one is given.
if [ -z "$channel" ] && [ -f "$lib/.blether-install" ]; then
  channel=$(sed -n 's/^channel=//p' "$lib/.blether-install")
fi
channel=${channel:-releases}

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT INT TERM

fetch() {
  if command -v curl >/dev/null 2>&1; then curl -fsSL --retry 2 -o "$2" "$1"
  elif command -v wget >/dev/null 2>&1; then wget -q -O "$2" "$1"
  else die "needs curl or wget to download"
  fi
}

# Where the files to install are: given, next to this script (an unpacked tarball), or downloaded.
here=$(cd "$(dirname "$0")" 2>/dev/null && pwd || true)
if [ -z "$from" ] && [ -z "$file" ] && [ -n "$here" ] && [ -f "$here/VERSION" ] && [ -x "$here/blether" ] && [ "$here" != "$lib" ]; then
  from=$here
fi
if [ -z "$from" ]; then
  if [ -z "$file" ]; then
    case $channel in
      main) base=$REPO/releases/download/latest-main ;;
      *) base=$REPO/releases/latest/download ;;
    esac
    # For tests: another server with the same files.
    base=${BLETHER_DOWNLOAD_BASE:-$base}
    say "Downloading Blether ($channel) from $base …"
    fetch "$base/blether-$arch.tar.gz" "$tmp/blether.tar.gz" || die "download failed: $base/blether-$arch.tar.gz"
    if command -v minisign >/dev/null 2>&1; then
      fetch "$base/blether-$arch.tar.gz.sig" "$tmp/blether.tar.gz.sig.b64" || die "download failed: the signature"
      base64 -d "$tmp/blether.tar.gz.sig.b64" > "$tmp/blether.minisig" || die "the signature is not readable"
      minisign -Vq -P "$PUBKEY" -m "$tmp/blether.tar.gz" -x "$tmp/blether.minisig" || die "the signature does not match: not installing"
      say "Signature checked."
    else
      say "minisign is not installed: the download was checked by HTTPS only. (Updates are always checked against Blether's signing key.)"
    fi
    file=$tmp/blether.tar.gz
  fi
  [ -f "$file" ] || die "no such file: $file"
  tar -xzf "$file" -C "$tmp" || die "$file is not a Blether archive"
  from=$tmp/blether
fi
[ -x "$from/blether" ] && [ -f "$from/VERSION" ] || die "$from does not hold a Blether build"
version=$(cat "$from/VERSION")

# Libraries: checked before anything is replaced, so a failed update keeps the working copy.
missing=$(ldd "$from/blether" 2>/dev/null | sed -n 's/^[[:space:]]*\([^ ]*\) => not found.*/\1/p' | sort -u)
if [ -n "$missing" ]; then
  id_like=
  # shellcheck source=/dev/null
  if [ -r /etc/os-release ]; then id_like=$(. /etc/os-release && echo "${ID:-} ${ID_LIKE:-}"); fi
  case " $id_like " in
    *" arch "*) cmd="sudo pacman -S --needed webkit2gtk-4.1 libayatana-appindicator libsecret" ;;
    *" fedora "* | *" rhel "*) cmd="sudo dnf install webkit2gtk4.1 libayatana-appindicator-gtk3 libsecret" ;;
    *" suse "* | *" opensuse "*) cmd="sudo zypper install libwebkit2gtk-4_1-0 libayatana-appindicator3-1 libsecret-1-0" ;;
    *" debian "* | *" ubuntu "*) cmd="sudo apt install libwebkit2gtk-4.1-0 libayatana-appindicator3-1 libsecret-1-0" ;;
    *) cmd="your package manager: WebKitGTK 4.1, libayatana-appindicator and libsecret" ;;
  esac
  printf 'blether install: these libraries are missing:\n' >&2
  # shellcheck disable=SC2086 # one library per word
  printf '  %s\n' $missing >&2
  printf 'Install them with:\n  %s\n' "$cmd" >&2
  [ -n "$ignore_deps" ] || exit 1
  printf 'Installing anyway (--ignore-deps).\n' >&2
fi

# Tell the desktop about the menu entry and the icons: the desktop file database, an icon
# cache if there is one (left stale, it would hide the new icon from GTK), and KDE's menu
# database and icon loaders.
refresh_desktop() {
  if command -v update-desktop-database >/dev/null 2>&1; then update-desktop-database -q "$apps" 2>/dev/null || true; fi
  touch "$icons" 2>/dev/null || true
  if command -v gtk-update-icon-cache >/dev/null 2>&1 && { [ -f "$icons/index.theme" ] || [ -f "$icons/.icon-theme.cache" ]; }; then
    gtk-update-icon-cache -f -q -t "$icons" >/dev/null 2>&1 || true
  fi
  for k in kbuildsycoca6 kbuildsycoca5; do
    if command -v "$k" >/dev/null 2>&1; then "$k" >/dev/null 2>&1 || true; break; fi
  done
  if [ -n "${DBUS_SESSION_BUS_ADDRESS:-}" ] && command -v dbus-send >/dev/null 2>&1; then
    dbus-send --session --type=signal /KIconLoader org.kde.KIconLoader.iconChanged int32:0 2>/dev/null || true
  fi
}

# Replace each file by renaming a new copy over it: a running Blether keeps its old file.
put() { # mode source destination
  cp "$2" "$3.new" && chmod "$1" "$3.new" && mv -f "$3.new" "$3"
}

mkdir -p "$lib" "$bindir" "$apps"
put 755 "$from/blether" "$lib/blether"
put 755 "$from/install.sh" "$lib/install.sh"
put 755 "$from/uninstall.sh" "$lib/uninstall.sh"
put 644 "$from/VERSION" "$lib/VERSION"
printf 'prefix=%s\nchannel=%s\n' "$prefix" "$channel" > "$lib/.blether-install.new"
mv -f "$lib/.blether-install.new" "$lib/.blether-install"

manifest=$lib/manifest.new
: > "$manifest"

# The command, unless something else already has the name.
link=$bindir/blether
if [ -L "$link" ] || [ ! -e "$link" ]; then
  ln -sfn "$lib/blether" "$link"
  echo "$link" >> "$manifest"
else
  say "Not linking $link: a file of that name already exists."
fi

# Icons before the menu entry: a desktop that sees the entry at once (KDE does) looks up the
# icon right then, and remembers it missing.
for png in "$from"/icons/*.png; do
  size=$(basename "$png" .png)
  mkdir -p "$icons/$size/apps"
  put 644 "$png" "$icons/$size/apps/blether.png"
  echo "$icons/$size/apps/blether.png" >> "$manifest"
done
# Menu entry, starting the program by its full path (~/.local/bin is not always on the
# desktop session's PATH).
case $lib in
  *[[:space:]]*) exec_line="\"$lib/blether\"" ;;
  *) exec_line=$lib/blether ;;
esac
sed "s|@EXEC@|$exec_line|" "$from/blether.desktop" > "$apps/blether.desktop.new"
mv -f "$apps/blether.desktop.new" "$apps/blether.desktop"
echo "$apps/blether.desktop" >> "$manifest"

mv -f "$manifest" "$lib/manifest"

refresh_desktop

say "Blether $version installed in $lib (updates: $channel)."
case ":$PATH:" in
  *":$bindir:"*) say "Start it from the menu, or run: blether" ;;
  *) say "Start it from the menu, or run: $lib/blether ($bindir is not on your PATH)" ;;
esac
if [ -e /usr/bin/blether ]; then
  say "Note: a packaged Blether is also installed (/usr/bin/blether); the menu now starts this one."
fi
say "Uninstall: $lib/uninstall.sh"
