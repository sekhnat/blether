<div align="center">

<img src="assets/icon.svg" width="128" height="128" alt="Blether's icon: a yellow channel bubble with a # and a cyan reply bubble with a prompt">

# Blether

**A modern client for [WeeChat](https://weechat.org/), for the Linux desktop and Android.**

[![Latest release](https://img.shields.io/github/v/release/sekhnat/blether?label=release&color=f3e600&labelColor=07080b)](https://github.com/sekhnat/blether/releases/latest)
[![CI](https://github.com/sekhnat/blether/actions/workflows/ci.yml/badge.svg)](https://github.com/sekhnat/blether/actions/workflows/ci.yml)
[![End-to-end](https://github.com/sekhnat/blether/actions/workflows/e2e.yml/badge.svg)](https://github.com/sekhnat/blether/actions/workflows/e2e.yml)
![Platforms: Linux and Android](https://img.shields.io/badge/platforms-Linux%20%C2%B7%20Android-02d7f2?labelColor=07080b)
![Needs WeeChat 4.10 or later](https://img.shields.io/badge/WeeChat-4.10%2B-3dffa2?labelColor=07080b)
[![Licence: GPL-3.0-or-later](https://img.shields.io/badge/licence-GPL--3.0--or--later-ff2a6d?labelColor=07080b)](LICENSE)

[Install](#installing) · [Screenshots](#screenshots) · [Features](#features) · [Android](#android) · [Relay setup](#setting-up-the-relay) · [Docs](#documentation)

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
- **WeeChat managed without commands:** networks, channel settings, options, scripts, triggers,
  aliases, ignores, proxies, relay ports and logs, from Settings.
- **Notifications that respect you:** per-buffer muting, a watch list for nicks, do-not-disturb,
  and a tray badge.
- **Media and uploads:** previews for images, video and players that load only when you ask;
  end-to-end encrypted uploads to share.riseup.net or your own Up1 server.
- **Eleven themes**, each with its own fonts, textures and sizes.
- **Android** too: notifications with Reply, a background connection, built-in SSH.
- **Private by default:** Blether talks only to your relays unless you turn on previews,
  uploads or updates.

## Screenshots

| | | |
|:---:|:---:|:---:|
| ![River](docs/screenshots/river.webp) | ![Threads](docs/screenshots/threads.webp) | ![Riso](docs/screenshots/riso.webp) |
| **River**: a white card with unread bars | **Threads**: channel tiles, round avatars | **Riso**: halftone and print shadows |
| ![Abyss](docs/screenshots/abyss.webp) | ![Ember](docs/screenshots/ember.webp) | ![Concrete](docs/screenshots/concrete.webp) |
| **Abyss**: floating panels, a 24-hour gauge | **Ember**: warm, low in blue light | **Concrete**: thick rules, a numbered table |
| ![Console](docs/screenshots/console.webp) | ![Cyber](docs/screenshots/cyber.webp) | ![Light](docs/screenshots/light.webp) |
| **Console**: monospace, a status line | **Cyber**: yellow and cyan on black | **Light**: plain, with Dark its counterpart |

<p align="center">
  <img src="docs/screenshots/theme-picker.webp" width="560" alt="The theme picker in Settings → Appearance, in the Abyss theme">
</p>

On Android:

<p align="center">
  <img src="docs/screenshots/android/chat-cyber.webp" width="200" alt="A channel in the Cyber theme on a phone, with a highlighted mention">
  <img src="docs/screenshots/android/buffers-cyber.webp" width="200" alt="The buffer list open over the chat, with unread and highlight counts">
  <img src="docs/screenshots/android/chat-river.webp" width="200" alt="A private chat in the River theme">
  <img src="docs/screenshots/android/themes.webp" width="200" alt="Settings → Appearance on a phone, with every theme">
</p>

The screenshots show a conversation staged on a local IRC server; see
[Testing](docs/development.md#testing) to take them again.

## Installing

Every [release](https://github.com/sekhnat/blether/releases) has an AppImage, a `.deb` and a
`blether-<arch>.tar.gz` for x86_64 and for aarch64 (64-bit ARM) Linux, and APKs for Android.
The Linux builds are made on Ubuntu 22.04, so they run on that release and later.

| Package | How |
|---|---|
| **Install script** | Any distribution, for the current user, without root: the command below |
| **AppImage** | Download it, `chmod +x Blether_*.AppImage` and run it. Needs only FUSE 2. |
| **`.deb`** (Debian, Ubuntu…) | `sudo apt install ./Blether_*_amd64.deb` (or `_arm64.deb`) |
| **Arch Linux** | [`packaging/aur/blether-bin`](packaging/aur/blether-bin/PKGBUILD): `makepkg -si` there. From a checkout: `cd packaging/arch && makepkg -si` |
| **Flatpak** | [`packaging/flatpak`](packaging/flatpak/io.github.sekhnat.Blether.yml) builds one from a release. Remote relays and SSH only. |
| **Android** | `blether-<version>-arm64.apk` from the release, or Obtainium: see [Android](#android) |

```sh
curl -fsSL https://raw.githubusercontent.com/sekhnat/blether/main/scripts/install.sh | sh
```

The AppImage and the install script's install [update themselves](docs/configuration.md#updates)
(signed, from Releases or from every build of `main`); the packages are updated by their
package manager.

<details>
<summary>More about the install script</summary>

It downloads the latest release for this machine (x86_64 or aarch64), checks it against
Blether's signing key if `minisign` is installed, and puts the program in
`~/.local/lib/blether` (with `blether` in `~/.local/bin`), a menu entry in
`~/.local/share/applications` and icons in `~/.local/share/icons`. If a library Blether needs is
missing, it says which, and the command that installs it on this distribution, before
installing anything. Running it again reinstalls or updates.

Options (after `sh -s --`, or running a downloaded [`scripts/install.sh`](scripts/install.sh)):

| Option | Effect |
|---|---|
| `--channel main` | Install the latest build of the `main` branch instead |
| `--prefix DIR` | Install somewhere else |
| `--file blether-x86_64.tar.gz` (or `-aarch64`) | Install a downloaded archive |

To remove it:

```sh
~/.local/lib/blether/uninstall.sh            # keeps settings and profiles
~/.local/lib/blether/uninstall.sh --purge    # also removes them, and Blether's cache
```

In a Flatpak, WeeChat on this computer and starting at login are not offered.

</details>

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

The built-in WeeChat needs no manual setup: Blether runs WeeChat itself, and offers to set up
an IRC network on the first connection.

## Features

The full list is in [docs/features.md](docs/features.md).

**Connections** ([more](docs/features.md#connections))
- Remote relays over HTTP(S), behind a reverse proxy, through SOCKS5/HTTP proxies or Tor, with
  self-signed certificates pinned.
- SSH through the system `ssh` (agent, `~/.ssh/config`, `ProxyJump`), or a local `unix.api` socket.
- **Built-in WeeChat:** a sandboxed `weechat-headless` user service that Blether sets up and
  runs (start, stop, restart into a new version, start at login, its log), with an IRC network
  offered on the first connection.
- Several connections at once (relays, SSH and the built-in WeeChat), each in its own section of
  the buffer list.
- Passwords in the keyring, TOTP codes, and WeeChat's `/secure` data unlocked from a pop-up.
- An optional history on this computer: offline reading, older scrollback and "While you were away".

**Managing WeeChat** ([more](docs/features.md#managing-weechat)), for any connected WeeChat
- Its IRC networks (add, edit, connect, remove), with NickServ sign-in, registration and
  `GHOST`, and joining channels from the network's list.
- Channel settings: topic, modes, key, limit, autojoin, invites, and the ban and exception lists.
- Every WeeChat option with its help, saved or reloaded, and scripts from WeeChat's repository.
- Its filters, ignores, aliases, triggers, plugins, proxies, relay ports and sockets, logs and the
  names of its secured data.

**Chat and search** ([more](docs/features.md#chat))
- Buffer list grouped by server, pinned buffers, split view and a Ctrl+K quick switcher.
- A Mentions view, saved messages, search across everything WeeChat holds, and find in the buffer.
- WeeChat's Tab completion, `/command` suggestions with WeeChat's help (dangerous ones ask
  first), emoji, and IRC formatting and colours.
- WeeChat's filters, colours, read state and tool buffers (`/fset`, `/script`), and menus for
  buffers, nicks and messages.

**Notifications** ([more](docs/features.md#desktop-integration))
- Desktop notifications with Open and Mark read, per-buffer muting, sounds and do-not-disturb.
- A watch list for nicks, and your own highlight words, kept in WeeChat.
- Tray icon with an unread badge; optionally keeps running in the tray and starts at login.

**Media and uploads** ([more](docs/features.md#media-and-uploads))
- Previews for images, audio, video, Gists, Pastebin and players (Spotify, SoundCloud…), loaded
  when clicked.
- Encrypted uploads to share.riseup.net or another Up1 server (over `https://`), with location
  data removed, and a Shares list to delete them.

**Themes** ([more](docs/features.md#themes))
- System, Light, Dark, Cyber, River, Constellation, Console, Threads, Riso, Abyss, Concrete and
  Ember, with accents, textures, text sizes and layout per theme, and a user style sheet.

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

## Android

Blether runs on Android phones and tablets (Android 8 or later), with all of its themes. Install
`blether-<version>-arm64.apk` from a [release](https://github.com/sekhnat/blether/releases)
(`x86_64` for Chromebooks and emulators), or follow the repository with
[Obtainium](https://github.com/ImranR98/Obtainium).

It connects to remote relays and over SSH, which is built in (keys made on the phone, imported or
a password). Notifications come with Reply and Mark read, from a background connection or from
[UnifiedPush](https://unifiedpush.org) push without one. It also has a tablet layout, an app
lock and Share → Blether (text into a message box, or a file to upload).

Everything that differs from the desktop is in [docs/android.md](docs/android.md).

## Requirements

Runtime, on Linux:

- webkit2gtk-4.1, GTK 3 and libayatana-appindicator
- libsecret and D-Bus
- WeeChat 4.10 or later (its relay `api` 0.6), on a server or locally

Optional:

| Package | Needed for |
|---|---|
| `weechat` (headless) | The built-in WeeChat |
| `openssh` | SSH connections |
| A Secret Service provider | Storing passwords in the keyring. Without one, passwords are stored in a file readable only by the user. |
| `libcanberra` or PipeWire tools | Notification sounds played by Blether itself |

## Documentation

| | |
|---|---|
| [Features](docs/features.md) | Everything Blether does, in detail |
| [Android](docs/android.md) | Installing on Android, and what differs from the desktop |
| [Updates, files and privacy](docs/configuration.md) | Updates, configuration files, options, and what Blether contacts |
| [Development](docs/development.md) | Building (desktop, Arch, Android), the project layout, releases and the test suites |
| [Architecture](ARCHITECTURE.md) | How the pieces fit together |
| [Contributing](CONTRIBUTING.md) | What a change must pass |
| [Changelog](CHANGELOG.md) | What changed in each release |
| [F-Droid](docs/fdroid.md) | The F-Droid listing and build recipe |

## Building and contributing

```sh
pnpm -C ui install
cargo tauri dev
```

The test suites run against real WeeChat, IRC, SSH and Up1 servers rather than mocks; see
[docs/development.md](docs/development.md). Bugs and ideas are welcome in the
[issue tracker](https://github.com/sekhnat/blether/issues).

## Licence

Blether is free software: you can redistribute it and change it under the terms of the
[GNU General Public License](LICENSE), version 3 or (at your option) any later version. It comes
with no warranty. The fonts its themes bring are under the SIL Open Font License 1.1.
