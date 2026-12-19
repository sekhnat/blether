# Spec: Blether for Android

| | |
|---|---|
| Status | Accepted 2026-12-11; Phases 0–5 implemented (0.11.0) and checked on the emulator (API 36, x86_64); CI builds and signs the arm64 and x86_64 APKs; not yet run on an arm64 phone. §6 (review follow-ups) implemented 2026-12-12 |
| Date | 2026-12-11 |
| Baseline | Blether `119331f` (0.10.0) |
| Predecessors | [`glowing-bear-parity.md`](glowing-bear-parity.md) and [`ergonomics-and-history.md`](ergonomics-and-history.md) listed a phone app as a non-goal. This spec lifts that for Android only (decision 2026-12-11); their other rules (§2 of each) apply here too |
| Scope | An Android build of Blether (phones and tablets) with the **Cyber theme only** at first (every theme since; see §1), remote relays and an SSH tunnel written in Rust |

## 1. Goals and non-goals

**Goal:** the same Blether on an Android phone or tablet. It uses the same Rust core, the same Svelte UI and the same settings format, has a layout made for touch, and looks like Cyber.

**Non-goals:**

- **iOS.** The cfg gates use Tauri's `mobile`/`desktop` wherever that costs nothing, but nothing is built or tested for iOS.
- ~~**Themes other than Cyber.**~~ *Changed since:* Android has every theme and the theme picker, as the desktop does. Cyber (and System, Light, Dark) are built in; each other theme's style sheet, and the themes' fonts, load the first time it is chosen (`ui/src/themes/looks.ts`), so a start in Cyber parses only Cyber's. Fonts are bundled as woff2 only.
- **Managed local WeeChat and unix-socket profiles.** Android has no systemd and no `weechat-headless`. Such profiles (from an imported settings file) are shown but refuse to connect, with a message.
- **Desktop-only extras:** tray, close to tray, autostart, window frame, custom CSS, font pickers, notification sound settings (Android's notification channels own the sound), the Keyboard section, drag and drop.
- **Google Play.** The APK is distributed through GitHub releases only.
- **Changing desktop behaviour.** Every difference is behind `cfg(target_os = "android")` / `cfg(mobile)`, or behind the UI's build-time `ANDROID` constant.

## 2. Decisions (2026-12-11)

| Question | Decision |
|---|---|
| Connections | Remote relay, with the existing proxy option (SOCKS works with Orbot for Tor), **and an SSH tunnel in Rust** (`russh`, ring backend) |
| Background | Opt-in **"Stay connected in the background"** (off by default) runs a foreground service with a persistent notification, so highlights and private messages notify. When it is off, Blether disconnects five minutes after going to the background and catches up on return ("While you were away", G19). With it on, opt-in **"Connect when the phone starts"**: `BootReceiver` starts `ConnectionService`, which starts the Rust core with no activity (`Native.bootConnect` → `mobile::boot_connect`, Tauri needing an activity) and connects to the last profile; the activity adopts that core when opened. Rust mirrors the choice and the app's directories into SharedPreferences `boot` |
| Distribution | Signed APKs (arm64 and x86_64) on GitHub releases and `latest-main`. The app reads the channel's `latest.json` and offers the APK for its own architecture; Android installs it after the user confirms. Version codes come from the version (`scripts/android-version-code.sh`) |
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

## 6. Review follow-ups (2026-12-12)

From a review of the Android app; the user chose which to do, and these answers:

| Question | Decision |
|---|---|
| Message notifications | **Keep the Cyber panels** (no MessagingStyle, so no Conversations section): one per buffer, the expanded panel lists its last lines (nick in yellow), with **Reply** (`RemoteInput`) and **Mark read** (`NotificationActions`) |
| Off screen without "Stay connected" | Disconnect after **5 minutes** (was 1); back sooner than that but after 30 s, an immediate ping (5 s timeout, `Session::ping_now`) replaces a connection that died meanwhile |
| Keepalives | Off screen the relay is pinged every 2 min (`Core::set_off_screen`, `PING_OFF_SCREEN`) and WeeChat's hotlist checked as often; Blether's SSH tunnel has no keepalive of its own: the relay's ping goes through it, and a ping timeout reopens it. Timers do not run while the phone sleeps, so this saves battery only while it is awake |

What else changed:

- **Reading clears notifications.** A buffer whose hotlist empties (read in Blether, in another client or in WeeChat; Blether learns of the last two from its hotlist check, every minute or soon after new lines, as WeeChat sends no event) or that closes loses its notification; a sync keeps only those of buffers still unread (`read_notices.rs`).
- **Reply.** Sent with `Core::send_input`, then the buffer is marked read. Android keeps a notification replied to from the shade and ignores the app's cancel until the app updates it, so Blether posts it once more (quietly) and cancels it again a moment later. Not connected: the notification says "Not sent", and tapping it opens the buffer with the reply in the message box (the page waits for the buffer if Blether is still connecting).
- **Disconnected · Reconnect.** With "Stay connected" on and Blether off screen, a connection that fails (or a service Android refuses to start) is told on the "Connection problems" channel; Reconnect starts `ConnectionService` (a notification's action may) and connects with the app's core, the one started with no window, or a new one.
- **Quit** closes the connection and commits the local history (`Core::flush_history`) before the process ends; the composer writes a waiting draft as soon as the page is hidden.
- **Font size.** The WebView's text zoom stays at 100 %; the page multiplies its own text size by Android's (`system_font_scale`, followed live through `configChanges="fontScale"`), so the columns grow with the text.
- **Long press** vibrates (`performHapticFeedback`, no permission).
- **Back.** One callback in MainActivity for every activity (Wry's is off): the page closes what is open (`set_back_wanted` says whether anything is), otherwise Blether moves to the background. Android's own Back (and its predictive back-to-home animation) was tried and finishes the activity, ending Blether, even for a task started from the launcher (Android 16 emulator), so the callback stays on.
- **JNI** is checked when Blether starts: Kotlin's `external fun`s are bound with `RegisterNatives`, and each method Rust calls is looked up; a mismatch logs `bridge: …` at error level, which the e2e test fails on.
