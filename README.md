# Blether

A modern, Linux-first desktop client for [WeeChat](https://weechat.org/).

WeeChat keeps running — on a server or on this computer — and owns your IRC connections and logs.
Blether is a native-feeling window onto it, speaking WeeChat's relay **`api`** protocol
(HTTP + WebSocket JSON, WeeChat 4.4 or newer).

*Blether* (Scots): to chat, to natter. A wee chat.

## Features

- **Connect your way**
  - *Remote relay* over HTTPS. A self-signed certificate is pinned after you confirm its fingerprint.
  - *Over SSH*: a tunnel through your system `ssh`, so agent, `~/.ssh/config` and ProxyJump work. Reconnects when the tunnel drops.
  - *Local socket*: an existing `unix.api` relay.
  - *This computer*: Blether sets up its own `weechat-headless` as a systemd user service on a private UNIX socket. WeeChat keeps running while the app is closed.
- **Auth**
  - Password hashing: PBKDF2, SHA-512/256, or plain.
  - Two-factor: TOTP codes, entered or generated from a stored secret.
  - Secrets live in the desktop keyring (Secret Service: KWallet, GNOME Keyring).
- **Chat**
  - Buffers grouped by server, with unread, private and highlight badges.
  - A timeline with WeeChat and mIRC colors, links and day separators.
  - Read marker, collapsed join/part runs, and smooth scrollback paging.
  - Nicklist with mode groups.
  - Composer with WeeChat's own Tab completion, history and per-buffer drafts.
- **Desktop**
  - Freedesktop notifications for highlights and private messages, with an optional sound (in the notification when the desktop plays it, otherwise `canberra-gtk-play` or `pw-play`).
  - Tray icon with an unread/mention badge.
  - Light/dark/system themes; cozy or compact layout.
- **Keyboard**

  | Keys | Action |
  |---|---|
  | `Ctrl+K` | Quick switcher |
  | `Alt+1…9` | Jump to buffer |
  | `Alt+↑/↓` | Previous/next buffer |
  | `Alt+A` | Next activity |
  | `Ctrl+,` | Settings |

## Relay setup (remote)

In WeeChat:

```
/set relay.network.password "a long random password"
/relay add tls.api 9001          # or: /relay add unix.api %h/relay-api.sock
```

TLS needs `relay.network.tls_cert_key` (see the WeeChat relay docs). Optionally enable two-factor with
`/set relay.network.totp_secret <base32>`.

## Build

Requirements:
- Rust (2024 edition)
- Node.js and pnpm
- `cargo install tauri-cli`
- webkit2gtk-4.1, gtk3, libayatana-appindicator

```
pnpm -C ui install
cargo tauri dev                  # development
cargo tauri build                # deb, rpm, AppImage (on CachyOS/Arch: NO_STRIP=true)
```

To build an Arch/CachyOS package from this tree:

```
cd packaging/arch && makepkg -si
```

## Layout

| Path | What |
|---|---|
| `crates/weechat-api` | Relay api client: handshake, auth, TLS pinning, TOTP, WebSocket, reconnecting session |
| `crates/weechat-model` | Buffer/line/nicklist state, WeeChat color parsing, deltas for the UI |
| `crates/weechat-local` | Managed `weechat-headless` (systemd user unit) and SSH tunnels |
| `crates/weechat-testkit` | Starts real `weechat-headless` instances (and a private `sshd`) for tests |
| `src-tauri` | Tauri shell: connection core, settings, keyring, notifications, tray |
| `ui` | Svelte 5 + TypeScript interface |

## Tests

Everything is tested against a real `weechat-headless` (4.10), not mocks.

```
cargo test --workspace           # unit + live protocol, SSH, systemd and core tests
pnpm -C ui check && pnpm -C ui test
```

End-to-end UI tests drive the built app through `tauri-driver` + WebKitWebDriver:

```
cargo tauri build --no-bundle
scripts/dev-relay.sh start       # ergo IRC server (podman) + three WeeChats
cargo build -p weechat-testkit --example up1
node ui/e2e/app.e2e.mjs          # real IRC traffic, rendering, completion, badges, sidebar,
                                 # fonts/CSS, text extras, uploads (Up1), media previews
scripts/dev-relay.sh stop

cargo build -p weechat-testkit --example serve
node ui/e2e/connections.e2e.mjs  # auth errors, TLS trust, TOTP, UNIX/SSH, scrollback,
                                 # notifications (D-Bus), tray badge, restart, /upgrade,
                                 # nginx proxy path, read-state sync, mark all read, launch options
node ui/e2e/managed.e2e.mjs      # "This computer" with the real systemd user session
```

The e2e tests use a temporary config directory and `BLETHER_SECRETS=file`, so your keyring is never touched.
The app window is shown on a private headless KWin (`kwin_wayland --virtual`, on its own D-Bus), so tests
don't depend on what is on your screen; notifications, the tray and the keyring still use your session bus.
Set `BLETHER_E2E_DISPLAY=host` to watch them on your own display instead. Proxy tests need podman
(`docker.io/library/nginx:alpine`). Upload tests run Up1's real server in podman (`localhost/blether-up1`,
built once from a pinned commit; the first build needs the network). Media-preview tests serve files from
loopback, which the app allows only for the exact address in `BLETHER_MEDIA_ALLOW` (tests only).

Tests that contact third-party sites are opt-in: `BLETHER_NET_TESTS=1 cargo test -p up1` uploads a tiny
file to share.riseup.net and deletes it at once, and `BLETHER_NET_TESTS=1 node ui/e2e/net.e2e.mjs`
shows one real link per media-preview provider (look at the screenshots).
`managed.e2e.mjs` refuses to run if a Blether setup already exists, and removes everything it creates.
