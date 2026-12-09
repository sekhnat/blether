# Blether

Blether is a desktop client for [WeeChat](https://weechat.org/), built for Linux with Tauri 2 and Svelte 5.

WeeChat runs on a server or on the local machine and holds the IRC connections and logs. Blether
connects to it through the WeeChat relay `api` protocol (HTTP and WebSocket with JSON), which
requires WeeChat 4.4 or later.

![Blether in the Constellation theme: buffers with activity along the top, the buffer list, a channel conversation and its members](docs/screenshots/constellation.webp)

## Contents

- [Features](#features)
- [Themes](#themes)
- [Requirements](#requirements)
- [Packages](#packages)
- [Building and installing](#building-and-installing)
- [Setting up the relay](#setting-up-the-relay)
- [Configuration](#configuration)
- [Privacy and network access](#privacy-and-network-access)
- [Development](#development)
- [Testing](#testing)

## Features

### Connections

| Type | Description |
|---|---|
| Remote relay | HTTP or HTTPS, optionally under a URL path behind a reverse proxy (for example `https://example.org/weechat`). A self-signed certificate is pinned once its fingerprint is confirmed. |
| SSH | Tunnels through the system `ssh`, so the SSH agent, `~/.ssh/config` and `ProxyJump` apply. The tunnel is re-established if it drops. |
| Local socket | Connects to an existing `unix.api` relay. |
| This computer | Blether sets up `weechat-headless` as a systemd user service on a private UNIX socket. WeeChat keeps running when Blether is closed. |

Authentication supports PBKDF2, SHA-512/256 and plain passwords, and TOTP two-factor codes,
either entered by hand or generated from a stored secret. Passwords are stored in the desktop
keyring (Secret Service, such as KWallet or GNOME Keyring), or are not stored at all if
"Remember password" is turned off for the profile.

### Chat

- Buffer list grouped by server, with unread, private-message and highlight counts.
- Pinned buffers, an unread-only view and a filter field in the sidebar.
- WeeChat and mIRC colours, links, day separators and a read marker.
- Joins, parts and quits collapsed into a single line.
- Scrollback that loads older lines as you scroll.
- Nick list grouped by channel mode.
- Message input with WeeChat's own Tab completion, input history and a draft kept per buffer.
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
  and camera metadata are removed before upload. Uploads are off by default.

### Desktop integration

- Freedesktop notifications for highlights and private messages.
- Optional notification sound: the desktop sound theme or a custom file. Do-not-disturb is respected.
- Tray icon with an unread and highlight badge, and an optional unread count in the window title.
- Optionally keeps running in the tray when the window is closed.
- Themes: System, Light and Dark, plus Cyber, River, Constellation, Console, Threads, Riso, Abyss,
  Concrete and Ember, each with its own accent colours. Cozy or compact layout, and configurable
  interface and message fonts.
- A user style sheet that is reloaded on every change.

### Keyboard shortcuts

| Keys | Action |
|---|---|
| `Ctrl+K` | Quick switcher |
| `Alt+1` … `Alt+9` | Go to buffer 1 to 9 |
| `Alt+↑` / `Alt+↓` | Previous or next buffer |
| `Alt+A` | Next buffer with activity |
| `Ctrl+,` | Settings |

## Themes

Settings → Appearance offers System, Light, Dark, Cyber and eight more looks. Each of the eight
has four accent colours, and Blether remembers the accent chosen for each theme. Cyber and the
eight looks bring their own fonts, so they look the same on any system.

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

The screenshots show a conversation staged on a local IRC server; see [Testing](#testing) to
take them again.

## Requirements

Runtime:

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

## Packages

GitHub Actions ([`.github/workflows/packages.yml`](.github/workflows/packages.yml)) builds an
AppImage and a `.deb` for every push to `main` and every pull request. They are
attached to the workflow run as artifacts. Pushing a tag `vX.Y.Z` that matches the version in
`src-tauri/tauri.conf.json` also publishes them as a GitHub release.

The AppImage and `.deb` are built on Ubuntu 22.04, so they run on that release and later.

The AppImage updates itself: soon after it starts, and every six hours, it looks for a newer
release on GitHub, checks its signature against the public key in `src-tauri/tauri.conf.json`
and installs it over the AppImage file; the new version starts with the next launch, or right
away with "Restart now". Settings → Connection → Update automatically (or `BLETHER_NO_UPDATE=1`)
turns this off. Releases are signed in CI with the `TAURI_SIGNING_PRIVATE_KEY` secret. The
`.deb` is updated by the package manager instead.

## Building and installing

Build requirements:

- Rust (2024 edition)
- Node.js and pnpm
- Tauri CLI: `cargo install tauri-cli`
- The runtime libraries listed above, with their development headers

Build the deb, rpm and AppImage packages:

```sh
pnpm -C ui install
cargo tauri build
```

On Arch Linux and CachyOS, set `NO_STRIP=true` when building the AppImage. To build and install
an Arch package from this tree:

```sh
cd packaging/arch
makepkg -si
```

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

"This computer" connections need no manual setup.

## Configuration

Blether stores its files in `$XDG_CONFIG_HOME/blether/` (usually `~/.config/blether/`):

| File | Contents |
|---|---|
| `settings.json` | Connection profiles and preferences |
| `custom.css` | User style sheet, used when "Use custom CSS" is on |
| `uploads.json` | Delete keys for uploads from the last 12 hours, if "Remember my uploads" is on |
| `secrets.json` | Passwords, only when no keyring is used |

Command-line options and environment variables:

| Option | Effect |
|---|---|
| `--no-custom-css` or `BLETHER_NO_CUSTOM_CSS=1` | Ignore `custom.css`, for example if it hides the settings |
| `BLETHER_SECRETS=file` | Store passwords in `secrets.json` instead of the keyring |

## Privacy and network access

Blether contacts only the WeeChat relays that you configure, unless media previews or uploads are used.

- Media previews are fetched by the application, not by the web view, with no cookies and no
  referrer. Requests to private and loopback addresses are refused, including through redirects
  and DNS. Files larger than the configured limit (10 MB by default) are not downloaded.
- Third-party players are loaded only after a click, unless "Load embedded players
  automatically" is turned on. By default, previews in messages that mention NSFW are never
  expanded automatically.
- A user style sheet cannot load remote images or fonts.
- Uploaded files are encrypted with a key that is only in the link. The upload server does not
  receive the key.

## Development

```sh
pnpm -C ui install
cargo tauri dev
```

| Path | Contents |
|---|---|
| `crates/weechat-api` | Relay `api` client: handshake, authentication, TLS pinning, TOTP, WebSocket, reconnecting session |
| `crates/weechat-model` | Buffer, line and nick list state, WeeChat colour parsing, UI deltas |
| `crates/weechat-local` | Managed `weechat-headless` (systemd user unit) and SSH tunnels |
| `crates/up1` | Up1 encryption (compatible with share.riseup.net) and upload client |
| `crates/blether-net` | HTTP client for media and uploads, with the private address checks |
| `crates/weechat-testkit` | Starts real WeeChat, `sshd`, nginx and Up1 instances for tests |
| `src-tauri` | Tauri application: connection core, settings, keyring, notifications, tray, media, uploads |
| `ui` | Svelte 5 and TypeScript interface |
| `packaging` | Arch `PKGBUILD` and desktop entry |
| `docs/specs` | Feature specifications |

## Testing

Tests run against real software instead of mocks: `weechat-headless`, an IRC server, nginx, an
Up1 server, D-Bus and PipeWire. Tests that need podman or `node` are skipped when they are not
installed.

Unit and integration tests:

```sh
cargo test --workspace
cargo clippy --workspace --all-targets
pnpm -C ui check
pnpm -C ui test
```

End-to-end tests drive the built application through `tauri-driver` and WebKitWebDriver:

```sh
cargo tauri build --no-bundle
cargo build -p weechat-testkit --example serve --example up1

scripts/dev-relay.sh start        # ergo IRC server (podman) and three WeeChat instances
node ui/e2e/app.e2e.mjs           # messages, sidebar, settings, previews, uploads
scripts/dev-relay.sh stop

node ui/e2e/connections.e2e.mjs   # authentication, TLS, TOTP, UNIX and SSH, proxy, notifications, tray
node ui/e2e/managed.e2e.mjs       # "This computer" with the systemd user session
```

The README screenshots come from `ui/e2e/screenshots.mjs`. It stages a conversation over real IRC
and captures every theme at twice the pixel density. Start it on a fresh relay, then convert the
images it writes with `cwebp -q 90` into `docs/screenshots/`:

```sh
scripts/dev-relay.sh start
BLETHER_E2E_SCALE=2 BLETHER_E2E_SCREEN=1280x900 node ui/e2e/screenshots.mjs /tmp/blether-shots
```

`theme-picker.webp` and `theme-settings.webp` are the dialog cut out of `settings-themes-abyss.png`
and, with `BLETHER_SHOTS_EXTRA=1`, `settings-theme-river.png` (`magick … -crop 1600x1380+480+170`).

Notes on the end-to-end tests:

- They use a temporary configuration directory and `BLETHER_SECRETS=file`, so the user's
  settings and keyring are not touched.
- The window runs on a private headless KWin (`kwin_wayland --virtual`). Set
  `BLETHER_E2E_DISPLAY=host` to show it on the current display instead.
- Proxy tests use `docker.io/library/nginx:alpine`. Upload tests build a podman image of Up1
  (`localhost/blether-up1`) from a pinned commit; the first build needs network access.
- Media tests serve files from loopback. The application allows loopback only for the exact
  addresses listed in `BLETHER_MEDIA_ALLOW`, which is intended for tests.
- `managed.e2e.mjs` does not run if a Blether setup already exists, and it removes everything it creates.

CI starts each package once after building it.

Tests that contact third-party services are opt-in:

```sh
BLETHER_NET_TESTS=1 cargo test -p up1             # uploads a small file to share.riseup.net, then deletes it
BLETHER_NET_TESTS=1 node ui/e2e/net.e2e.mjs       # loads one real link per preview provider and saves screenshots
```
