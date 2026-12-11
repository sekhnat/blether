# Spec: Blether for Android

| | |
|---|---|
| Status | Accepted 2026-12-11; Phases 0–5 implemented (0.11.0) and checked on the emulator (API 36, x86_64); CI builds and signs the arm64 APK; not yet run on an arm64 phone |
| Date | 2026-12-11 |
| Baseline | Blether `119331f` (0.10.0) |
| Predecessors | [`glowing-bear-parity.md`](glowing-bear-parity.md) and [`ergonomics-and-history.md`](ergonomics-and-history.md) listed a phone app as a non-goal. This spec lifts that for Android only (decision 2026-12-11); their other rules (§2 of each) apply here too |
| Scope | An Android build of Blether (phones and tablets) with the **Cyber theme only**, remote relays and an SSH tunnel written in Rust |

## 1. Goals and non-goals

**Goal:** the same Blether on an Android phone or tablet. It uses the same Rust core, the same Svelte UI and the same settings format, has a layout made for touch, and looks like Cyber.

**Non-goals:**

- **iOS.** The cfg gates use Tauri's `mobile`/`desktop` wherever that costs nothing, but nothing is built or tested for iOS.
- **Themes other than Cyber.** The Android build ships only `cyber.css` and its fonts, and has no theme picker. A settings file imported from the desktop keeps its `theme`, which has no effect on Android.
- **Managed local WeeChat and unix-socket profiles.** Android has no systemd and no `weechat-headless`. Such profiles (from an imported settings file) are shown but refuse to connect, with a message.
- **Desktop-only extras:** tray, close to tray, autostart, window frame, custom CSS, font pickers, notification sound settings (Android's notification channels own the sound), the Keyboard section, drag and drop.
- **Google Play.** The APK is distributed through GitHub releases only.
- **Changing desktop behaviour.** Every difference is behind `cfg(target_os = "android")` / `cfg(mobile)`, or behind the UI's build-time `ANDROID` constant.

## 2. Decisions (2026-12-11)

| Question | Decision |
|---|---|
| Connections | Remote relay, with the existing proxy option (SOCKS works with Orbot for Tor), **and an SSH tunnel in Rust** (`russh`, ring backend) |
| Background | Opt-in **"Stay connected in the background"** (off by default) runs a foreground service with a persistent notification, so highlights and private messages notify. When it is off, Blether disconnects about a minute after going to the background and catches up on return ("While you were away", G19). With it on, opt-in **"Connect when the phone starts"**: `BootReceiver` starts `ConnectionService`, which starts the Rust core with no activity (`Native.bootConnect` → `mobile::boot_connect`, Tauri needing an activity) and connects to the last profile; the activity adopts that core when opened. Rust mirrors the choice and the app's directories into SharedPreferences `boot` |
| Distribution | A signed APK on GitHub releases and `latest-main`. The app reads the channel's `latest.json` and offers the APK download; Android installs it after the user confirms |
| Form factor | Phones and tablets. Narrow screens get the single-column layout (buffer drawer, opened by its button or a swipe right across the messages, and members overlay); wide screens get the desktop Cyber layout |
| SSH host key | The first connection shows the server's SHA256 fingerprint, which the user must confirm; alternatively the expected one can be pasted when setting up. It is pinned to the profile, and a later mismatch is refused |
| SSH sign-in | Ed25519 key generated on the phone (Blether shows the public key to copy into `authorized_keys`), an imported OpenSSH private key (optional passphrase), or password / keyboard-interactive |
| Secrets | Encrypted with an AES-GCM key in the Android Keystore (never in `settings.json`) |
| Foreground service type | `specialUse`: `dataSync` has a 6 h/day limit from Android 15, and GitHub distribution needs no Play justification |
| Minimum Android | 8.0 (API 26) |

## 3. Platform facts this spec relies on

Found while planning (2026-12-11) and to be rechecked on the emulator:

- On Android, keyring 3 falls back to an in-memory mock store. `set` succeeds and the secret is gone, which is why secrets need their own Android backend.
- `rustls-native-certs` (through `openssl-probe` 0.2) finds no roots on Android; it only knows Termux's path. The system CAs live in `/apex/com.android.conscrypt/cacerts` (Android 14+) and `/system/etc/security/cacerts`.
- Android apps have no `$HOME`/`$XDG_*`; `std::env::temp_dir()` is `/data/local/tmp`, which apps can't write. Paths come from Tauri's `app.path()`.
- Tauri serves a custom scheme `x` at `http://x.localhost/` on Android (not `x://localhost/`).
- `tauri-plugin-single-instance` and `tauri-plugin-updater` don't build or don't apply on Android; `tauri::tray` and `tauri::menu` are desktop-only; `WebviewWindowBuilder::on_new_window` is unsupported on Android.
- tauri-driver doesn't drive mobile apps; Android end-to-end tests use the WebView's DevTools protocol through `adb`.

## 4. Files on disk (Android)

All files are in app-private storage, which other apps can't read:

| What | Where |
|---|---|
| `settings.json`, `uploads.json` | `app_config_dir()` |
| `history.db`, `drafts.json`, `mentions.jsonl` | `app_data_dir()` |
| SSH tunnel socket | `app_cache_dir()` |
| Secrets | Keystore-encrypted, in the app's SharedPreferences |

Uninstalling the app removes all of them.

## 5. Order of work

0. Toolchain: user-local rustup with the Android targets (pacman's `rust` is unchanged), NDK, release keystore (`~/.android/blether-release.jks`).
1. Builds and connects on the emulator: crate types and mobile entry point, desktop code split out, directories, CA roots, media scheme URL, capabilities, `gen/android`.
2. Cyber only and the phone layout: touch targets, long press, back button, file picking through content URIs. (Edge swipes were dropped: with gesture navigation, a swipe from either edge is Android's Back gesture. Instead, a sideways swipe that starts anywhere on the messages opens the drawer, and one to the left closes it, decided when the finger lifts so scrolling is untouched: `ui/src/lib/swipe.ts`, setting `swipe_drawer`.)
3. Android services: Keystore secrets, insets, foreground service, notifications, deep links, update check.
4. SSH tunnel in Rust (`crates/blether-ssh`).
5. CI: signed APK in releases and `latest-main`, `latest.json` entry, README.
