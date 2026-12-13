<div align="center">

<img src="assets/icon.svg" width="128" height="128" alt="Blether's icon: a yellow channel bubble with a # and a cyan reply bubble with a prompt">

# Blether

**A modern client for [WeeChat](https://weechat.org/), for the Linux desktop and Android.**

[![Latest release](https://img.shields.io/github/v/release/sekhnat/blether?label=release&color=f3e600&labelColor=07080b)](https://github.com/sekhnat/blether/releases/latest)
[![CI](https://github.com/sekhnat/blether/actions/workflows/ci.yml/badge.svg)](https://github.com/sekhnat/blether/actions/workflows/ci.yml)
[![End-to-end](https://github.com/sekhnat/blether/actions/workflows/e2e.yml/badge.svg)](https://github.com/sekhnat/blether/actions/workflows/e2e.yml)
![Platforms: Linux and Android](https://img.shields.io/badge/platforms-Linux%20%C2%B7%20Android-02d7f2?labelColor=07080b)
![Needs WeeChat 4.4 or later](https://img.shields.io/badge/WeeChat-4.4%2B-3dffa2?labelColor=07080b)
[![Licence: GPL-3.0-or-later](https://img.shields.io/badge/licence-GPL--3.0--or--later-ff2a6d?labelColor=07080b)](LICENSE)

[Install](#installing) · [Features](#features) · [Themes](#themes) · [Android](#android) · [Relay setup](#setting-up-the-relay) · [Development](docs/development.md)

</div>

WeeChat keeps your IRC connections and logs, on a server or on this computer. Blether connects
to it through WeeChat's relay `api` protocol (HTTP and WebSocket with JSON) and gives it a
native window: buffers, mentions, search, notifications and media, while WeeChat stays the one
place that holds everything. It is built with Tauri 2 and Svelte 5.

![Blether in the Constellation theme: buffers with activity along the top, the buffer list, a channel conversation and its members](docs/screenshots/constellation.webp)

## Highlights

- **Every way to reach WeeChat:** a remote relay (with TLS pinning, a proxy or Tor), SSH, a
  local socket, or a WeeChat that Blether runs for you on this computer.
- **Mentions and search:** every line that mentioned you in one view, and search across all the
  history WeeChat holds, plus an optional history kept on this computer.
- **WeeChat underneath:** its own Tab completion, `/commands` suggested as you type (dangerous
  ones ask first), its filters, colours, tool buffers and read state.
- **Notifications that respect you:** per-buffer muting, a watch list for nicks, do-not-disturb,
  and a tray badge.
- **Media and uploads:** previews for images, video and players that load only when you ask;
  end-to-end encrypted uploads to share.riseup.net or any Up1 server.
- **Eleven themes**, each with its own fonts, textures and sizes.
- **Android** too: notifications with Reply, a background connection, built-in SSH.
- **Private by default:** Blether talks only to your relays unless you turn on previews,
  uploads or updates.

## Contents

- [Installing](#installing)
- [Updates](#updates)
- [Setting up the relay](#setting-up-the-relay)
- [Features](#features)
- [Themes](#themes)
- [Android](#android)
- [Requirements](#requirements)
- [Configuration](#configuration)
- [Privacy and network access](#privacy-and-network-access)
- [Building and contributing](#building-and-contributing)
- [Licence](#licence)

## Installing

Every [release](https://github.com/sekhnat/blether/releases) has an AppImage, a `.deb` and a
`blether-<arch>.tar.gz` for x86_64 and for aarch64 (64-bit ARM) Linux, and APKs for Android.
The Linux builds are made on Ubuntu 22.04, so they run on that release and later.

**Install script.** On any distribution, without root, for the current user:

```sh
curl -fsSL https://raw.githubusercontent.com/sekhnat/blether/main/scripts/install.sh | sh
```

It downloads the latest release for this machine (x86_64 or aarch64), checks it against Blether's signing key if `minisign` is
installed, and puts the program in `~/.local/lib/blether` (with `blether` in `~/.local/bin`), a
menu entry in `~/.local/share/applications` and icons in `~/.local/share/icons`. If a library
Blether needs is missing, it says which, and the command that installs it on this distribution,
before installing anything. Options (after `sh -s --`, or running a downloaded
[`scripts/install.sh`](scripts/install.sh)): `--channel main` installs the latest build of the
`main` branch instead, `--prefix DIR` installs somewhere else, `--file blether-x86_64.tar.gz`
(or `-aarch64`) installs a downloaded archive. Running it again reinstalls or updates. To remove it:

```sh
~/.local/lib/blether/uninstall.sh            # keeps settings and profiles
~/.local/lib/blether/uninstall.sh --purge    # also removes them, and Blether's cache
```

**AppImage.** Download it, make it executable (`chmod +x Blether_*.AppImage`) and run it. It
needs nothing installed except FUSE 2.

**`.deb`.** `sudo apt install ./Blether_*_amd64.deb` (or `_arm64.deb`) on Debian, Ubuntu and
their derivatives.

**Arch Linux.** The [`packaging/aur/blether-bin`](packaging/aur/blether-bin/PKGBUILD) package
installs a release (`makepkg -si` there). To build from a checkout instead:
`cd packaging/arch && makepkg -si`.

**Flatpak.** [`packaging/flatpak`](packaging/flatpak/io.github.sekhnat.Blether.yml) builds one
from a release. In it Blether connects to remote relays and over SSH; WeeChat on this computer
and starting at login are not offered, and Flatpak updates it.

**Android.** Install `blether-<version>-arm64.apk` from the release (details under
[Android](#android)).

## Updates

The AppImage and an install made by the install script update themselves: soon after Blether
starts, and every six hours, it looks for a newer version, checks its signature against the
public key in `src-tauri/tauri.conf.json` and installs it. The new version starts with the next
launch, or right away with "Restart now". The `.deb` and the Arch package are updated by the
package manager instead.

Settings → About shows the version and how Blether was installed, and has:

- **Update automatically** (or `BLETHER_NO_UPDATE=1` for one run).
- **Updates from:** **Releases**, the tagged releases (the default), or **Main**, a build of
  every change pushed to `main`, as soon as it is built. Main builds are numbered after the
  release they follow (`0.4.1-main.57` comes after 0.4.0), so going back to Releases moves on at
  the next release. The install script's `--channel` sets the starting choice.
- **Check now.**

## Setting up the relay

For a remote connection, add an `api` relay in WeeChat:

```
/set relay.network.password "a long random password"
/relay add tls.api 9001
```

For a local socket, use `/relay add unix.api %h/relay-api.sock` instead.

TLS requires `relay.network.tls_cert_key`; see the
[WeeChat relay documentation](https://weechat.org/doc/weechat/user/#relay). To require two-factor
authentication, set `relay.network.totp_secret` to a base32 secret.

"This computer" connections need no manual setup: Blether runs WeeChat itself, and offers to
set up an IRC network on the first connection.

## Features

### Connections

| Type | Description |
|---|---|
| Remote relay | HTTP or HTTPS, optionally under a URL path behind a reverse proxy (for example `https://example.org/weechat`). A self-signed certificate is pinned once its fingerprint is confirmed. Optionally through a SOCKS5 or HTTP proxy (`socks5h://127.0.0.1:9050` for Tor), which link previews and uploads then use too. |
| SSH | Tunnels through the system `ssh`, so the SSH agent, `~/.ssh/config` and `ProxyJump` apply. The tunnel is re-established if it drops. |
| Local socket | Connects to an existing `unix.api` relay. |
| This computer | Blether sets up `weechat-headless` as a systemd user service on a private UNIX socket. WeeChat keeps running when Blether is closed. The service is sandboxed: WeeChat can write in its own directory (`~/.local/share/blether/weechat`) and nowhere else, so a WeeChat script that writes elsewhere does not work under it. (Where user services cannot use mount namespaces, as on Ubuntu 24.04, which restricts unprivileged user namespaces, the sandbox keeps its other limits and the file system stays writable.) On the first connection Blether offers to set up an IRC network (Libera Chat, OFTC, hackint, Snoonet, Rizon or any other, with a NickServ or SASL password kept in WeeChat's secure data), also later from Settings → Connection. |

Authentication supports PBKDF2, SHA-512/256 and plain passwords, and TOTP two-factor codes,
either entered by hand or generated from a stored secret. Passwords are stored in the desktop
keyring (Secret Service, such as KWallet or GNOME Keyring), or are not stored at all if
"Remember password" is turned off for the profile.

**WeeChat's secured data.** When WeeChat started without its `/secure` passphrase (as
`weechat-headless` always does, unless `WEECHAT_PASSPHRASE` or `sec.crypt.passphrase_command`
gives it), the passwords it keeps there stay encrypted. Blether reads WeeChat's notice about it,
or, when the core buffer no longer holds it, asks WeeChat once per connection with a
`/secure decrypt` that cannot succeed (it leaves one line in WeeChat's core buffer; not done
while Blether is off screen on Android). It then asks for the passphrase and decrypts. With
**Remember it**, the passphrase is kept in the keyring (on Android, encrypted with a key in the
Keystore) and used without asking; the connection's settings can forget it. IRC servers that
connected before the data was decrypted need `/reconnect`. If the relay's own password is kept
in the secured data (`${sec.data.…}`, as "This computer" sets it up), WeeChat refuses every
client while the data is encrypted, and Blether cannot connect to decrypt it: give WeeChat its
passphrase another way, or keep the relay password outside `/secure`.

Settings → Connection shows the connected WeeChat's version, the relay API version, the round
trip of the last keepalive ping and the scripts loaded in WeeChat. While Blether waits to
reconnect, **Reconnect now** tries at once. When WeeChat restarts (`/upgrade`) or is stopped
(`/quit`), the status says so instead of showing only a countdown.

**History on this computer** (per connection, off by default; Settings → Connection, or offered
when setting up IRC on "This computer"): every message Blether sees is also kept in
`history.db`, for 90 days by default. With it:

- while WeeChat cannot be reached, the buffers and their last messages are shown under an
  "Offline · history from this computer" note;
- scrolling up continues past what WeeChat still holds, and search covers those older messages;
- after a time away, the messages since the last visit are fetched (as far back as WeeChat holds
  them) and marked "While you were away".

Settings → Connection → **Export…** writes the connections, pinned buffers, per-buffer settings,
watched nicks and preferences to a file, to keep or to move to another computer; passwords,
TOTP secrets, SSH passphrases, WeeChat's `/secure` passphrase and the Up1 API key are never in it. **Import…** adds the
connections that are not here and asks, for each one that is, whether to replace it; the
preferences are replaced only when asked.

### Chat

- Buffer list grouped by server, with unread, private-message and highlight counts.
- A **Mentions** view (at the top of the buffer list, from the top bar's mention count, or Ctrl+K)
  listing every line that mentioned you, and the private messages of the last day, grouped by
  buffer; a click opens the buffer at that line, loading older lines if needed. Mentions are
  kept on this computer for 30 days (can be turned off or deleted in Settings → Notifications).
- **Saved messages:** "Save" in a message's menu keeps it, on this computer, until unsaved; the
  Mentions view's **Saved** tab (or Ctrl+K → "Saved messages") lists them, and a click opens the
  buffer at the message.
- **Message search** (the magnifier in a buffer's header, or Ctrl+K → "Search messages") in the
  buffer shown or in every buffer, by words, nick, date or only mentions of you. It covers every
  line WeeChat still holds (by default 4096 per buffer), not only those loaded, and, with the
  history on this computer, older ones too; a result opens its buffer at that line.
- **Split view:** Ctrl+click a buffer in the list (or "Open beside" in its menu) to show it
  beside the current one, on a window at least 1200 px wide. Each pane has its own header,
  messages and message box; clicking or typing in one makes it the current buffer, and both are
  read while shown. A pane's × closes it.
- **Find in the buffer** (Ctrl+F, Ctrl+K → "Find in this buffer", or a buffer's menu, which
  is how Android offers it): finds a word in the lines loaded, highlights every match in place
  and shows "2 of 7"; Enter goes to the older match, Shift+Enter to the newer one, and Escape
  closes it. **Search older messages** hands the word to message search.
- A **watch list**: "Watch" in a nick's menu stars the nick in member lists and notifies when it
  joins a channel (several channels at once make one notification); optionally also when it
  says something anywhere or leaves IRC (Settings → Notifications, where the list is kept).
- **Words that mention you**, besides your nick, in Settings → Notifications: WeeChat's own
  list (`weechat.look.highlight`), so every client follows it.
- **Away:** "Set away…" in the ⋯ menu above the buffer list (or Ctrl+K) puts `/away -all ` in the
  message box to say why; while away, the connection line says so (and the top bar, in themes
  that have one), and "I'm back" ends it on every server.
- Pinned buffers, an unread-only view and a filter field in the sidebar.
- WeeChat and mIRC colours, links, day separators and a read marker.
- Joins, parts and quits collapsed into a single line.
- Lines hidden by WeeChat's filters (`/filter`) are hidden here too. A `/filter` sent from Blether
  applies to the lines already shown at once (WeeChat tells clients nothing when filters change);
  for filters changed elsewhere, Ctrl+K → "Reapply WeeChat filters". With "Hide lines filtered by
  WeeChat" off (Settings → Messages), filtered lines show dimmed.
- Scrollback that loads older lines as you scroll.
- Quick start with many buffers: the last 300 lines of the first 25 buffers, the pinned ones, the
  one to reopen and those with mentions or private messages come with the connection; the others
  load when first shown.
- Nick list grouped by channel mode. Clicking (or tapping) a member opens a private chat with
  them and switches to it; with "Clicking a member opens a private chat" off, a click mentions
  them instead.
- Right-click menus, all running WeeChat commands:
  - **buffers:** pin, copy the name, notifications here (as in settings, every message, or
    never), clear the messages, close (leaving an IRC channel);
  - **nicks** (in the member list, or a nick or avatar in a message): mention, message, whois,
    op/deop, voice/devoice, kick or kick and ban with a reason, ignore, and show WeeChat's
    ignore list;
  - **messages:** copy the message, the selection or its link, quote it in the input, and save it.

  Leaving, clearing, kicking and ignoring ask first.
- Buffers hidden in WeeChat (`/buffer hide`) can be hidden and unhidden from the buffer menu,
  and optionally listed in a Hidden section; "Unhide all" is in the ⋯ menu.
- WeeChat's tool buffers (`/fset`, `/script`…) show their keys as buttons that do what the key
  does in WeeChat.
- Optionally, what is typed in WeeChat's own interface shows under the message box, to copy here.
- Message input with WeeChat's own Tab completion, input history and a draft kept per buffer;
  drafts and the last 200 sent lines of each buffer are kept across restarts (can be turned off).
- **Command suggestions:** typing a `/command` lists WeeChat's commands that match, above the
  message box (↑ and ↓ move, Tab or a click takes one, Escape hides the list). Commands that cut
  Blether off from WeeChat (`/quit`, `/upgrade`, `/relay stop`, `/plugin unload`…), cannot be
  undone (`/unset`, `/reload`, `/server del`, `/secure del`…), run code on WeeChat's computer
  (`/exec`) or act on other people or many buffers (`/kick`, `/ban`, `/allchan`…) ask before
  they run; their harmless forms (`/upgrade -save`, `/relay list`…) do not. The list marks the
  commands that can ask. Under it, WeeChat's own help for the command selected says what it does
  and shows its syntax, and stays while its arguments are typed (Escape hides it).
- **Emoji:** typing `:` and a few letters (`:thumbsu`) suggests emoji in the same list as
  commands; on the desktop, the smiley button opens a picker with search, groups and the ones
  used last.
- **Formatting and colours** (IRC buffers): Ctrl+B, Ctrl+I and Ctrl+U make the selection
  bold, italic or underlined (or, with nothing selected, what is typed next); the formatting
  button next to the message box adds strikethrough, reverse, the 16 IRC colours for the text or
  its background, and plain text again. These are WeeChat's own input codes (Ctrl+C then b, i,
  _… in WeeChat); the message box shows them as small marks at most, and a preview above it
  shows the message as it will be sent. WeeChat sends them only while
  `irc.network.colors_send` is on (the default).
- Pasting or sending text that IRC would get as more than 5 separate messages (one per line)
  asks first: send them all, or keep the text in the message box. The number of lines is set in
  Settings → Messages; 0 never asks.
- Optional channel links, colour swatches for hex colour codes, and rendering of LaTeX maths.
- Read state can be kept in sync with WeeChat, or kept local to Blether.

### Media and uploads

Both features are optional and can be turned off in Settings.

- **Media previews** for images, audio, video, GitHub Gists, Pastebin, share.riseup.net links
  and players from Spotify, SoundCloud, Mixcloud, Streamable, TikTok, asciinema and Google Maps.
  YouTube links show the video's thumbnail and open in the browser. By default a preview is
  loaded only when clicked. Previews can be switched on or off per buffer, and each provider can
  be disabled.
- **File uploads** to share.riseup.net or another [Up1](https://github.com/Upload/Up1) server.
  Files are encrypted before they leave the computer, and uploads expire after 12 hours. Files
  can be pasted, dropped onto the window or attached with the paperclip button. Image location
  and camera metadata are removed before upload. Pasted text longer than 15 lines or 10 KB can
  be uploaded the same way and sent as a link (Settings → Uploads; 0 never offers it).
  Uploads are off by default.
- A **Shares** list (the ⋯ menu above the buffer list, Ctrl+K, or Settings → Uploads) of the
  files uploaded in the last 12 hours, while "Remember my uploads" is on: each one's link and
  delete link, to copy or open, when it expires, and **Delete now**, which deletes it from the
  server through the same proxy.

### Desktop integration

- Freedesktop notifications for highlights and private messages, with **Open** (also a click on
  the notification) and **Mark read** where the desktop shows notification buttons. A buffer can
  be muted (no notification or sound; its unread counts stay) or notify on every message, from
  its menu in the buffer list.
- Optional notification sound: the desktop sound theme or a custom file. Do-not-disturb is respected.
- Tray icon with an unread and highlight badge, and an optional unread count in the window title;
  its menu has **Mark all as read**.
- Optionally keeps running in the tray when the window is closed.
- Optionally starts when you log in, hidden in the tray or with its window (Settings → Connection; an entry in `~/.config/autostart`).
- Cozy or compact layout, configurable interface and message fonts, and a user style sheet that
  is reloaded on every change.
- Opens `irc://` and `ircs://` links (`irc://irc.libera.chat/#weechat`): the channel is
  selected if open, otherwise joined on the connected server with that address, or on a server
  you choose. The package, the install script and the `.deb`/`.rpm` register Blether for these
  links; an AppImage does so only when integrated into the menu (for example by AppImageLauncher).

### Keyboard shortcuts

| Keys | Action |
|---|---|
| `Ctrl+F` | Find in the buffer shown |
| `Ctrl+K` | Quick switcher: buffers, people (to their query or a channel they are in, with a mention ready), and `/commands` completed by WeeChat, put in the message box without running |
| `Tab` | Complete a nick or command, as WeeChat does (or take the highlighted command suggestion) |
| `Ctrl+B` / `Ctrl+I` / `Ctrl+U` | Bold, italic, underline in the message box (IRC buffers) |
| `Alt+1` … `Alt+9` | Go to buffer 1 to 9 |
| `Alt+↑` / `Alt+↓` | Previous or next buffer |
| `Alt+A` | Next buffer with activity |
| `Ctrl+,` | Settings |

## Themes

Settings → Appearance offers System, Light and Dark, plus Cyber, River, Constellation, Console,
Threads, Riso, Abyss, Concrete and Ember. Each of the eight looks has four accent colours, and
Blether remembers the accent chosen for each theme. Cyber and the eight looks bring their own
fonts, so they look the same on any system.

**Animations** (Settings → Appearance) follows the system's "reduce motion" setting by default,
or can be turned always off or always on. Screen readers are told about new mentions, private
messages and lines arriving in the buffer shown, but not about joins, parts or other events.

Each theme also has a settings section of its own (Settings → Appearance → "<theme> settings"),
remembered per theme:

- **Look:** the accent, a texture over the window (scanlines, paper grain, halftone, film
  grain…), the top bar with mentions, the connection and a clock, and a built-in window frame
  that puts minimize, maximize and close in that bar.
- **Text size:** everything from 50% to 300%, then each region (top bar, buffer list, header,
  messages, composer, members, quick switch, dialogs) and the parts within it, such as nicks,
  timestamps or badges.
- **Layout:** the width of the buffer and member lists, the nick column in IRC-style layouts,
  and the spacing between rows.

<p align="center"><img src="docs/screenshots/theme-settings.webp" width="640" alt="River's own section in Settings: accent, texture, top bar, window frame and text sizes"></p>

<p align="center"><img src="docs/screenshots/theme-picker.webp" width="640" alt="The theme picker in Settings → Appearance, in the Abyss theme"></p>

| | | |
|---|---|---|
| ![River](docs/screenshots/river.webp) | ![Threads](docs/screenshots/threads.webp) | ![Riso](docs/screenshots/riso.webp) |
| **River**: a white chat card on a soft ground, with unread bars | **Threads**: channel tiles and round avatars | **Riso**: halftone sidebar and print-style offset shadows |
| ![Abyss](docs/screenshots/abyss.webp) | ![Ember](docs/screenshots/ember.webp) | ![Concrete](docs/screenshots/concrete.webp) |
| **Abyss**: floating panels and a 24-hour activity gauge | **Ember**: warm and low in blue light, for reading late | **Concrete**: thick rules, a numbered buffer table and the messages of the last hour in large type |
| ![Console](docs/screenshots/console.webp) | ![Cyber](docs/screenshots/cyber.webp) | ![Light](docs/screenshots/light.webp) |
| **Console**: monospace, with a status line and key hints | **Cyber**: yellow and cyan on black, with optional scanlines | **Light**: the plain light theme; Dark is its counterpart |

The screenshots show a conversation staged on a local IRC server; see
[Testing](docs/development.md#testing) to take them again.

## Android

Blether also runs on Android phones and tablets (Android 8 or later), with all of its themes
(Cyber at first).
Every release and the `latest-main` prerelease have `blether-<version>-arm64.apk` for phones and
`blether-<version>-x86_64.apk` for Chromebooks and emulators: open it on the device and allow the
browser or file manager to install apps when Android asks. Later versions install over it,
keeping the connections, and so does an APK built yourself with `scripts/android.sh build` (it
gets the release's version code).

[Obtainium](https://github.com/ImranR98/Obtainium) can install and update it from the GitHub
repository too: add the repository's URL, and filter the APKs with `arm64` (or `x86_64`). Turn
on prereleases to follow `latest-main`.

What differs from the desktop:

- **Connections:** remote relays (with a proxy if needed, such as Orbot's `socks5h://127.0.0.1:9050`)
  and relays reached over SSH. "This computer" and local socket connections are not offered.
- **SSH** is built in (no `ssh` program): Blether can make a key on the phone and show its
  public key to add to the server's `~/.ssh/authorized_keys`, use an imported OpenSSH private
  key (with its passphrase), or sign in with a password. The first connection shows the server's
  host key fingerprint to compare with the server's own
  (`ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub`); once confirmed it is kept with the
  connection, and a different key is refused. The relay's socket is given by its full path (the
  server does not expand `~`; `/eval -n ${weechat_data_dir}` in WeeChat shows what `%h` is).
  A server that refuses the key and takes no password says so, rather than asking for one.
- **Changing networks** (Wi-Fi to mobile data, or back after none): Blether reconnects at once,
  reopening the SSH tunnel, instead of waiting to notice the old connection is gone.
- **In the background:** Android pauses an app soon after it leaves the screen (from a few
  seconds to a minute), so without **Stay connected in the background** (below) highlights and
  private messages notify only in that moment, unless **Push notifications** (below) are set
  up. After five minutes off screen Blether
  disconnects, and reconnects when it is opened again, catching up on what was missed; back sooner, it checks the connection at
  once and replaces it if it died meanwhile. Off screen it checks on the relay every two minutes
  instead of every 30 seconds, to wake the phone's radio less; over SSH that check is the only
  one (it goes through the tunnel, which is reopened when it goes unanswered). Settings →
  Connection → **Stay connected in the background** (off by default) keeps the connection
  instead, with a persistent notification that has a Quit button (which closes the connection
  and writes the local history first); highlights and private messages then notify while
  Blether is closed. If that connection fails (a changed password, the relay gone) or Android
  will not keep it, a **Disconnected** notification says why, with **Reconnect**.
  With it on, **Connect when the phone starts** (off by default) connects to the last connection
  when the phone starts, in the background, without opening Blether; opening it later shows that
  connection. A connection that does not remember its password is not connected that way.
  **Show highlights in the connection notification** (off by default) lists the latest
  highlights and private messages in that notification too, until Blether is opened; tapping
  one opens its buffer. Its card is dark whatever the system theme, which Android allows only
  for this notification, so highlights' own notifications follow the system theme.
- **Push notifications** (Settings → Notifications → Push notifications, Android only, off by
  default) notify highlights and private messages without staying connected, through
  [UnifiedPush](https://unifiedpush.org): turn them on, install a distributor such as
  [ntfy](https://ntfy.sh/docs/subscribe/phone/), choose it in Blether, then **Set up in
  WeeChat** while connected. Off, Blether ignores pushes. That adds a trigger (`blether_push_<id>`, one per phone) that posts
  a fixed "wake" to the address the distributor gave, on each displayed highlight or private
  message that is not your own; the push carries no message text. It wakes Blether, which
  connects for about ten seconds, notifies what arrived (unread lines, at most five per buffer,
  never twice) and disconnects again. WeeChat's machine needs `curl` and WeeChat's `exec`
  plugin, and must reach the push server. ntfy.sh takes up to 250 pushes a day per phone; a busy
  WeeChat may need [its own ntfy server](https://docs.ntfy.sh/install/). **Send test** pings
  the phone from WeeChat and shows when the push came; **Turn off** removes the trigger and the
  registration. A connection that does not remember its password gets one "Open Blether to see
  them" notification instead. With **Stay connected in the background** on, it is not needed.
- **Notifications** are drawn in Cyber's style (a dark chamfered panel, the title in yellow
  capitals, the persistent one with a status light); sound, vibration and whether they show at
  all are set in Android's settings for Blether ("Highlights and private messages", "Connection
  problems"). One per buffer, expanded it shows the buffer's last lines, with **Reply** (sent at
  once; if Blether is not connected, tapping the notification puts the reply in the message box)
  and **Mark read**. It goes once the buffer is read, in Blether, in another client or in
  WeeChat (Blether checks WeeChat's unread list every minute, and soon after new lines).
- **The message box** has two rows on a phone: your nick, a button for WeeChat's completion
  (there is no Tab key) and the attach button above; the text, across the box, beside Send below.
- **Tablets and foldables:** a window at least 720 px wide keeps the buffer list beside the chat
  (from 1000 px the member list too), as on the desktop, with the desktop's one-row message box
  (still with the completion button); the swipe that opens the list on a phone is off then.
- **App lock:** Settings → Connection → **Lock Blether** (off by default): immediately, or after
  one or five minutes off screen, Blether asks for your fingerprint or the phone's PIN, pattern or
  password when it comes back (and when it starts), and Recents shows no picture of it. A
  notification tapped or a share waits until it is open. It needs a screen lock set in Android.
- **Sharing into Blether:** Share → Blether in another app asks which buffer or person it goes
  to. Text goes into that buffer's message box, to edit before sending; a file (an image, or
  anything else) goes to the upload sheet, as an attached file does. With uploads off it says
  so, with a way to Settings → Uploads.
- **Themes:** all of them, each with its own settings, except the window frame and the
  interface and message fonts. The status and navigation bars take the theme's background.
  Notifications keep Cyber's look whatever the theme.
- **Text size** follows Android's font size, times Blether's own setting; the app does not zoom
  on a pinch.
- **Updates:** Settings → About → **Check now** looks for a newer APK on the chosen channel
  (Releases or Main) and offers to download it; Android installs it. With **Check for updates
  automatically** (off by default) Blether looks once a day when it opens, and offers a newer
  version in a banner until it is downloaded or dismissed. The files F-Droid needs are ready
  ([docs/fdroid.md](docs/fdroid.md)); Blether is not on F-Droid yet.
- The Back button closes the open panel or dialog first; with nothing open it leaves Blether
  running, like the Home button. Long-press opens the menus right-click opens on the desktop,
  with a short vibration; it selects no text (the message menu has Copy message and Quote).
- **Swipe right** anywhere on the messages to open the buffer list, and left to close it (Settings
  → Sidebar; a swipe from the very edge stays Android's Back gesture).
- Settings → Cyber → Layout has **Space after the time**, **Nicks beside the time** and **Space
  before the message**, to tighten (or loosen) the time, nick and message on a narrow screen.
  With nicks beside the time, each message follows its own nick, as in a classic IRC client.

## Requirements

Runtime, on Linux:

- webkit2gtk-4.1, GTK 3 and libayatana-appindicator
- libsecret and D-Bus
- WeeChat 4.4 or later, on a server or locally

Optional:

| Package | Needed for |
|---|---|
| `weechat` (headless) | "This computer" connections |
| `openssh` | SSH connections |
| A Secret Service provider | Storing passwords in the keyring. Without one, passwords are stored in a file readable only by the user. |
| `libcanberra` or PipeWire tools | Notification sounds played by Blether itself |

## Configuration

Blether stores its files in `$XDG_CONFIG_HOME/blether/` (usually `~/.config/blether/`):

| File | Contents |
|---|---|
| `settings.json` | Connection profiles and preferences |
| `custom.css` | User style sheet, used when "Use custom CSS" is on |
| `uploads.json` | Links and delete keys for uploads from the last 12 hours (the Shares list), if "Remember my uploads" is on |
| `secrets.json` | Passwords, only when no keyring is used |

Data that holds what was written is kept in `$XDG_DATA_HOME/blether/` (usually
`~/.local/share/blether/`), readable only by you:

| File | Contents |
|---|---|
| `drafts.json` | Unsent text and the last 200 sent lines per buffer, while "Keep unsent text and sent lines after a restart" is on (Settings → Messages, where **Delete saved drafts** removes it) |
| `mentions.jsonl` | Lines that mentioned you (date, buffer, nick, text), kept for 30 days while "Keep a history of mentions on this computer" is on (Settings → Notifications, where **Delete mention history** removes them) |
| `history.db` | Every message seen on the connections with "Keep a history of messages on this computer" on (SQLite; buffer, date, nick, text), kept for 90 days by default (Settings → Connection, where **Delete history** removes a connection's messages, as does deleting the connection). Created only when the history is first turned on |

Command-line options and environment variables:

| Option | Effect |
|---|---|
| `--no-custom-css` or `BLETHER_NO_CUSTOM_CSS=1` | Ignore `custom.css`, for example if it hides the settings |
| `BLETHER_SECRETS=file` | Store passwords in `secrets.json` instead of the keyring |
| `BLETHER_NO_UPDATE=1` | Do not look for updates during this run |

On Android the same files are in the app's private storage, which other apps cannot read and
which is left out of Android's backups. Passwords, TOTP secrets and SSH keys are encrypted with
a key kept in the Android Keystore.

## Privacy and network access

Blether contacts only the WeeChat relays that you configure, unless media previews or uploads
are used, or it looks for updates (below).

- A remote connection with a proxy reaches its relay through it, and while it is used, link
  previews and uploads go through the same proxy (never directly, even if the proxy cannot be
  reached). With `socks5h://` or `http://` proxies, names are resolved by the proxy, so only
  links to IP addresses can be checked for private addresses here. Update checks are not proxied.
- Media previews are fetched by the application, not by the web view, with no cookies and no
  referrer. Requests to private and loopback addresses are refused, including through redirects
  and DNS. Files larger than the configured limit (10 MB by default) are not downloaded.
- Third-party players are loaded only after a click, unless "Load embedded players
  automatically" is turned on. By default, previews in messages that mention NSFW are never
  expanded automatically.
- A user style sheet cannot load remote images or fonts.
- Unsent text and sent lines are stored on this computer only (`drafts.json`, above). Turning
  the setting off stops writing it; deleting it is a separate button.
- Lines that mention you are kept on this computer only (`mentions.jsonl`, above), for 30 days
  by default. Turning the setting off stops writing it; deleting it is a separate button.
- With the history on this computer turned on for a connection (off by default), every message
  of that connection is kept in `history.db` (above), for 90 days by default. Turning it off
  stops writing; **Delete history** removes what is kept.
- Uploaded files are encrypted with a key that is only in the link. The upload server does not
  receive the key.
- With push notifications set up on Android, WeeChat's machine posts a fixed "wake" with no
  message text to the push server the distributor uses (ntfy.sh, or another), on each highlight
  or private message.
- The AppImage and an install made by the install script look for updates on github.com,
  unless Settings → About → Update automatically is off. On Android, github.com is contacted
  only for Settings → About → Check now, and for the download it offers.

## Building and contributing

```sh
pnpm -C ui install
cargo tauri dev
```

[`docs/development.md`](docs/development.md) covers the rest: build requirements and packages
(desktop, Arch and Android), the project layout, how releases are made, and the test suites,
which run against real WeeChat, IRC, SSH and Up1 servers rather than mocks. Bugs and ideas are
welcome in the [issue tracker](https://github.com/sekhnat/blether/issues).
How the pieces fit together is in [`ARCHITECTURE.md`](ARCHITECTURE.md), and what a change must
pass in [`CONTRIBUTING.md`](CONTRIBUTING.md). What changed in each release is in
[`CHANGELOG.md`](CHANGELOG.md).

## Licence

Blether is free software: you can redistribute it and change it under the terms of the
[GNU General Public License](LICENSE), version 3 or (at your option) any later version. It comes
with no warranty. The fonts its themes bring are under the SIL Open Font License 1.1.
