# Developing Blether

How to build Blether, how its packages are made, how the code is laid out, and how it is
tested. For what Blether does and how to install it, see the [README](../README.md).

- [Running from source](#running-from-source)
- [Project layout](#project-layout)
- [Building and installing](#building-and-installing)
- [Packages](#packages)
- [Testing](#testing)

## Running from source

```sh
pnpm -C ui install
cargo tauri dev
```

`scripts/dev-relay.sh start` gives it something to connect to: an IRC server (ergo, in podman)
and WeeChat instances talking on it, with the main WeeChat's `api` relay on
`http://127.0.0.1:9900` (password `dev-password`). `scripts/dev-relay.sh stop` removes them.

## Project layout

| Path | Contents |
|---|---|
| `crates/weechat-api` | Relay `api` client: handshake, authentication, TLS pinning, TOTP, WebSocket, reconnecting session |
| `crates/weechat-model` | Buffer, line and nick list state, WeeChat colour parsing, UI deltas |
| `crates/weechat-local` | Managed `weechat-headless` (systemd user unit) and SSH tunnels |
| `crates/blether-ssh` | SSH tunnel to a relay in Rust (russh), for Android, which has no `ssh` program |
| `crates/blether-store` | The history on this computer: every line seen, per connection and buffer, in SQLite |
| `crates/up1` | Up1 encryption (compatible with share.riseup.net) and upload client |
| `crates/blether-net` | HTTP client for media and uploads, with the private address checks |
| `crates/weechat-testkit` | Starts real WeeChat, `sshd`, nginx and Up1 instances for tests |
| `src-tauri` | Tauri application: connection core, settings, keyring, notifications, tray, media, uploads |
| `ui` | Svelte 5 and TypeScript interface |
| `packaging` | Arch `PKGBUILD` and desktop entry |
| `assets` | The icon's SVG sources; [`scripts/icons.sh`](../scripts/icons.sh) renders every desktop, tray and Android icon from them |
| `docs/specs` | Feature specifications |

## Building and installing

Build requirements:

- Rust (2024 edition)
- Node.js and pnpm
- Tauri CLI: `cargo install tauri-cli --version 2.13.1 --locked` (the version CI uses; `tauri-driver` 2.2.0 and `cargo-fuzz` 0.13.2 are pinned the same way)
- The runtime libraries listed in the README's [Requirements](../README.md#requirements), with
  their development headers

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

The Android app needs, in addition, the Android SDK (`ANDROID_HOME`, by default `~/Android/Sdk`)
with an NDK, Java 17 or later, and Rust from rustup with the Android targets
(`rustup target add aarch64-linux-android x86_64-linux-android`).
[`scripts/android.sh`](../scripts/android.sh) runs `cargo tauri android` with them:

```sh
scripts/android.sh dev                              # on a running emulator or a connected phone
scripts/android.sh build --apk --target aarch64     # the APK, in src-tauri/gen/android/app/build/outputs/apk
```

A release build is signed when `BLETHER_KEYSTORE` and `BLETHER_KEYSTORE_PASSWORD` (and
optionally `BLETHER_KEY_ALIAS`, default `blether`) name a keystore, or when
`~/.android/blether-release.jks` and `~/.android/blether-release.pass` exist.

## Packages

GitHub Actions ([`.github/workflows/packages.yml`](../.github/workflows/packages.yml)) builds the
AppImage, the `.deb` and `blether-<arch>.tar.gz` ([`scripts/make-tarball.sh`](../scripts/make-tarball.sh)),
for x86_64 and for aarch64 (on GitHub's ARM runners), for every push and pull request, starts each of them once, and installs and uninstalls the
archive with the scripts. Pull requests keep them as workflow artifacts. Every push to `main`
also publishes them to the [`latest-main`](https://github.com/sekhnat/blether/releases/tag/latest-main)
prerelease, which installs following Main update from. Pushing a tag `vX.Y.Z` that matches the
version in `src-tauri/tauri.conf.json` publishes them as a GitHub release, once CI and
End-to-end have passed on the tagged commit (pushed to `main` first, as `scripts/release.sh
--push` does). The workflows' actions are pinned to commits, with their versions beside them. Both carry the
`latest.json` the updater reads (`linux-<arch>` is the AppImage, `linux-<arch>-tarball` the
archive), signed in CI with the `TAURI_SIGNING_PRIVATE_KEY` secret.

The same workflow builds the Android APKs (arm64 and x86_64). They are signed with the
`ANDROID_KEYSTORE` (the keystore, base64) and `ANDROID_KEYSTORE_PASSWORD` secrets; without them
they are built unsigned and kept only as workflow artifacts. `latest.json` lists them as
`android-aarch64` and `android-x86_64`. Their version code comes from the version
([`scripts/android-version-code.sh`](../scripts/android-version-code.sh)): a release's ends in 999,
a build of main's in its run number, so each installs over the ones before it.

Changes are listed under *Unreleased* in [`CHANGELOG.md`](../CHANGELOG.md) as they land. A
release is cut with [`scripts/release.sh`](../scripts/release.sh):

```sh
scripts/release.sh 0.16.0 "a short list of the changes"           # commit and tag, to check first
git push origin main && git push origin v0.16.0
scripts/release.sh --push 0.16.0 "a short list of the changes"    # or both at once
```

It refuses unless `main` is checked out with no uncommitted changes, the version comes after the
current one and the *Unreleased* section lists something. It moves that section under the new
version, sets the version in `Cargo.toml`, `src-tauri/tauri.conf.json`, `ui/package.json` and
`Cargo.lock`, adds the release to the AppStream metadata
(`packaging/linux/io.github.sekhnat.Blether.metainfo.xml`), commits "Version X: …" and tags `vX`
("Blether X"). The release's notes on GitHub are its changelog section
([`scripts/changelog-notes.sh`](../scripts/changelog-notes.sh)).

### The AUR and Flathub

Both install a release's archives, so they are updated once the release is published (its
Packages run has finished):

- **AUR (`blether-bin`):** `packaging/aur/update.sh X.Y.Z` sets the version and checksums and
  writes `.SRCINFO`. Copy `PKGBUILD` and `.SRCINFO` into a clone of
  `ssh://aur@aur.archlinux.org/blether-bin.git`, commit and push, from the maintainer's AUR account.
  `makepkg -f` in `packaging/aur/blether-bin` checks the package first.
- **Flathub (`io.github.sekhnat.Blether`):** `packaging/flatpak/update.sh X.Y.Z` sets the archives'
  URLs and checksums. The first submission is a pull request to
  [flathub/flathub](https://github.com/flathub/flathub) with the manifest, following Flathub's
  submission guide; later versions are commits to the app's own repository there, which also has
  Flathub's [shared-modules](https://github.com/flathub/shared-modules) as a submodule (for the
  tray's `libayatana-appindicator`). Build it locally with
  `flatpak-builder --user --install build packaging/flatpak/io.github.sekhnat.Blether.yml` from a
  directory that has `shared-modules` beside the manifest. The manifest uses GNOME 51, which
  has WebKitGTK 4.1 (GTK 3), the WebView Tauri needs: check that a newer runtime still has it
  (`libwebkit2gtk-4.1.so.0`) before moving to it.

## Testing

Tests run against real software instead of mocks: `weechat-headless`, an IRC server, nginx, an
Up1 server, D-Bus and PipeWire. A test that needs a tool which is not installed (podman, `node`,
OpenSSH, a systemd user session…) skips itself; with `BLETHER_TEST_REQUIRE_TOOLS=1` it fails
instead, naming the tool. CI sets it: `.github/workflows/ci.yml` runs clippy and every test below
on each push and pull request (with WeeChat built from a pinned release,
`.github/actions/weechat`), and `.github/workflows/e2e.yml` runs the end-to-end suites `app`,
`managed`, `weechat`, `scale` and `connections` nightly and when the code changes. CI runs
`connections` with `BLETHER_E2E_NO_PLASMA=1`, which skips the steps that need a Plasma session
(desktop notifications and their actions and sounds, the tray icon), and lists them as skipped:
run it on a Plasma desktop for those.

Unit and integration tests:

```sh
cargo test --workspace
cargo clippy --workspace --all-targets
pnpm -C ui check
pnpm -C ui test
pnpm -C ui build && node ui/scripts/bundle-budget.mjs              # the page within its size budget
```

End-to-end tests drive the built application through `tauri-driver` and WebKitWebDriver:

```sh
cargo tauri build --no-bundle
cargo build -p weechat-testkit --example serve --example up1 --example ergo

scripts/dev-relay.sh start        # ergo IRC server (podman) and three WeeChat instances
node ui/e2e/app.e2e.mjs           # messages, sidebar, settings, previews, uploads
scripts/dev-relay.sh stop

node ui/e2e/connections.e2e.mjs   # authentication, TLS, TOTP, UNIX and SSH, proxy, notifications, tray
node ui/e2e/weechat.e2e.mjs       # Settings → Networks, WeeChat options, Scripts; joining channels
node ui/e2e/manage.e2e.mjs        # Settings → Filters, Ignores, Aliases, Triggers, Plugins, Secured data,
                                  # Relay, Proxies, Logs; channel settings, network accounts
node ui/e2e/managed.e2e.mjs       # the built-in WeeChat and its service, with the systemd user session
node ui/e2e/update.e2e.mjs        # install script, self-update (and a refused tampered one), uninstall
node ui/e2e/scale.e2e.mjs         # 4,000 lines and 2,000 members: rows drawn stay bounded
```

The Android app is tested on an emulator (or a phone with USB debugging) through the WebView's
DevTools, against the same relay, which the emulator reaches as `10.0.2.2`. It clears the app's
data on the device first, and starts the relay afresh itself (`scripts/dev-relay.sh start`, which
stops one already running), as its steps expect the relay's first state. The emulator can run
without a window under Xvfb (`xvfb-run -a emulator -avd <name>`):

```sh
scripts/android.sh build --debug --apk --target x86_64
node ui/e2e/android.e2e.mjs       # connect, composer, settings, Back, notifications, background, SSH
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
`docs/screenshots/png/` holds Constellation, Cyber and Light at 1600×1100 for the AppStream
metainfo.

The Android screenshots come from `ui/e2e/android-screenshots.mjs`, which stages the same
conversation (`ui/e2e/stage.mjs`) and takes the shots on the emulator, with a clean status bar
(SystemUI's demo mode). They are scaled to 540×1200 for `docs/screenshots/android/` (`cwebp -q 90
-resize 540 1200`) and for F-Droid's `fastlane/metadata/android/en-US/images/phoneScreenshots/`:

```sh
scripts/dev-relay.sh start
env -u WAYLAND_DISPLAY QT_QPA_PLATFORM=xcb xvfb-run -a -s "-screen 0 1280x1024x24" \
  ~/Android/Sdk/emulator/emulator -avd <name> -no-snapshot-save -no-audio -no-boot-anim &
node ui/e2e/android-screenshots.mjs /tmp/blether-android-shots
```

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
  With `BLETHER_E2E_MOVE_CONFIG=1` (and Blether not running), an existing `~/.config/blether` is
  moved aside for the run and put back afterwards, also when a step fails. Its IRC setup step
  needs podman for the ergo IRC server.
- `update.e2e.mjs` builds two versions signed with a throwaway key into `target/update-e2e`
  (the first run takes a while), installs the older one into a temporary prefix and updates it
  from a server on loopback (`BLETHER_UPDATE_URL`, which only tests use).
  `BLETHER_UPDATE_APPIMAGE=1` also bundles both as AppImages and updates the older one.

CI starts each package once after building it.

Tests that contact third-party services are opt-in:

```sh
BLETHER_NET_TESTS=1 cargo test -p up1             # uploads a small file to share.riseup.net, then deletes it
BLETHER_NET_TESTS=1 node ui/e2e/net.e2e.mjs       # loads one real link per preview provider and saves screenshots
```
