#!/bin/sh
# Removes a Blether installed by install.sh: the program, its menu entry and icons.
#
#   ~/.local/lib/blether/uninstall.sh [--prefix DIR] [--purge] [--yes]
#
# Options:
#   --prefix DIR  The install to remove (default: the one this script belongs to, else ~/.local).
#   --purge       Also remove your settings, profiles and Blether's cache. Passwords kept in
#                 the desktop keyring stay there.
#   --yes         Do not ask before purging.
set -eu

prefix=
purge=
yes=

die() { printf 'blether uninstall: %s\n' "$*" >&2; exit 1; }

while [ $# -gt 0 ]; do
  case $1 in
    --prefix) prefix=${2:?--prefix needs a directory}; shift ;;
    --prefix=*) prefix=${1#*=} ;;
    --purge) purge=1 ;;
    --yes | -y) yes=1 ;;
    -h | --help)
      if [ -f "$0" ]; then sed -n '2,/^set -eu/p' "$0" | sed '$d; s/^# \{0,1\}//'
      else echo "usage: uninstall.sh [--prefix DIR] [--purge] [--yes]"; fi
      exit 0 ;;
    *) die "unknown option $1 (see --help)" ;;
  esac
  shift
done

if [ -z "$prefix" ]; then
  here=$(cd "$(dirname "$0")" 2>/dev/null && pwd || true)
  if [ -n "$here" ] && [ -f "$here/.blether-install" ]; then
    prefix=$(sed -n 's/^prefix=//p' "$here/.blether-install")
  fi
  prefix=${prefix:-$HOME/.local}
fi
lib=$prefix/lib/blether
# Only ever remove what install.sh put there.
[ -f "$lib/.blether-install" ] || die "no Blether installed by install.sh in $prefix"

if command -v pgrep >/dev/null 2>&1 && pgrep -x blether >/dev/null 2>&1; then
  echo "Blether is running; it keeps running until you quit it."
fi

if [ -f "$lib/manifest" ]; then
  while IFS= read -r path; do
    [ -n "$path" ] || continue
    if [ -L "$path" ]; then
      # The command link, only while it still points here.
      [ "$(readlink "$path")" = "$lib/blether" ] && rm -f "$path"
    else
      rm -f "$path"
    fi
  done < "$lib/manifest"
fi
rm -rf "$lib"
# The login entry Blether's "Start Blether when I log in" wrote, while it starts this install
# (an AppImage's entry is kept).
autostart=${XDG_CONFIG_HOME:-$HOME/.config}/autostart/blether.desktop
if [ -f "$autostart" ] && grep '^Exec=' "$autostart" | grep -qF "$lib/blether"; then
  rm -f "$autostart"
fi

apps=$prefix/share/applications
icons=$prefix/share/icons/hicolor
# As install.sh does: the desktop file database, an icon cache, KDE's menu and icon loaders.
if command -v update-desktop-database >/dev/null 2>&1 && [ -d "$apps" ]; then update-desktop-database -q "$apps" 2>/dev/null || true; fi
if command -v gtk-update-icon-cache >/dev/null 2>&1 && { [ -f "$icons/index.theme" ] || [ -f "$icons/.icon-theme.cache" ]; }; then
  gtk-update-icon-cache -f -q -t "$icons" >/dev/null 2>&1 || true
fi
for k in kbuildsycoca6 kbuildsycoca5; do
  if command -v "$k" >/dev/null 2>&1; then "$k" >/dev/null 2>&1 || true; break; fi
done
if [ -n "${DBUS_SESSION_BUS_ADDRESS:-}" ] && command -v dbus-send >/dev/null 2>&1; then
  dbus-send --session --type=signal /KIconLoader org.kde.KIconLoader.iconChanged int32:0 2>/dev/null || true
fi
echo "Blether removed from $prefix."

config=${XDG_CONFIG_HOME:-$HOME/.config}/blether
data=${XDG_DATA_HOME:-$HOME/.local/share}/io.github.sekhnat.Blether
cache=${XDG_CACHE_HOME:-$HOME/.cache}/io.github.sekhnat.Blether
if [ -n "$purge" ]; then
  if [ -z "$yes" ]; then
    printf 'Also remove your settings and profiles (%s) and Blether'"'"'s data and cache? [y/N] ' "$config"
    answer=
    read -r answer < /dev/tty || true
    case $answer in y | Y | yes | YES) ;; *) echo "Kept them."; exit 0 ;; esac
  fi
  rm -rf "$config" "$data" "$cache"
  echo "Settings, data and cache removed. Passwords in the desktop keyring are kept (look for Blether in your keyring app)."
else
  [ -d "$config" ] && echo "Your settings are kept in $config (remove them with --purge)."
fi
exit 0
