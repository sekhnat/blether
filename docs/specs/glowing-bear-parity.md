# Spec: Glowing Bear parity

| | |
|---|---|
| Status | Draft; decisions of 2026-12-08 applied (§5) |
| Date | 2026-12-08 |
| Baseline | Blether `e421803`; Glowing Bear `master` (checked 2026-12-08: `src/js/glowingbear.js` settings, `src/js/plugins.js`, `src/index.html` help) |
| Scope | Everything Glowing Bear has that Blether lacks, **except keyboard shortcuts, older-WeeChat support and a phone app** |

## 1. Goals and non-goals

**Goal:** close the feature gaps between Blether and Glowing Bear, so nobody has to keep Glowing Bear around for something Blether can't do.

**Non-goals:**
- **Keyboard shortcuts** (Alt+J *NN*, Alt+<, Alt+N, Alt+L, Alt+G, Alt+H, Esc Esc, ↓-to-history, readline bindings, quick keys). Excluded by decision. Features below that Glowing Bear reaches through a shortcut get a button or menu item instead.
- **Message search.** Glowing Bear doesn't have it either; it stays on Blether's own roadmap.
- **Emoji images** (Glowing Bear used Emoji One). Linux desktops ship a colour emoji font, which WebKitGTK already uses.
- **Older WeeChat (the legacy `weechat` relay protocol).** Glowing Bear supports WeeChat 2.9+; Blether keeps requiring the `api` relay (WeeChat 4.4+). Not needed (decision 2026-12-08).
- **Phones (Android, iOS) and a phone layout.** No mobile app for now (decision 2026-12-08). Glowing Bear covers phones through the browser. *Superseded for Android on 2026-12-11 by [`android.md`](android.md).*

## 2. Rules that apply to every feature

### 2.1 Everything can be turned off

- Every feature has a setting, listed in [Appendix A](#appendix-a-settings).
- When a feature is off:
  - none of its code paths run;
  - it makes no network requests;
  - none of its UI elements appear;
  - none of its lazy-loaded code is fetched. KaTeX, embed players and the upload sheet are dynamic `import()`s, loaded only when enabled.
- One item is opt-in by nature rather than by a switch: a URL path for reverse proxies (§F1). Without a path, behaviour is unchanged.
- **Defaults:**
  - Features that contact third parties default to off or click-to-show: media previews are click-to-show, uploads are off.
  - Glowing Bear behaviours that are harmless locally default to on.
  - Each default is stated per feature.

### 2.2 Where settings live

- **Global preferences:** the `Prefs` struct in `src-tauri/src/settings.rs`. It is serialized with `#[serde(default)]`, so existing `settings.json` files keep loading. Each new field needs a round-trip test with an old file.
- **Per-profile settings:** remember password, pinned buffers, last buffer and per-buffer media overrides live on `Profile`, or in maps keyed by profile id in `Settings`.
- **Settings dialog:** `SettingsDialog.svelte`, currently a single scrolling list, becomes a two-column dialog. A section list on the left: Appearance, Sidebar, Messages, Media, Uploads, Notifications, Connection. The section content on the right.
- **Core settings:** settings the core acts on (read-state sync, sound, tray badge, mark-all-read) reach it through the existing `Core::set_prefs`.

### 2.3 Privacy and security

- Blether talks only to the relay unless the user turns on media previews (§F11) or uploads to share.riseup.net (§F12).
- **Third-party HTTP happens in Rust, never in the webview:**
  - no cookies;
  - no `Referer`;
  - a fixed `User-Agent: Blether/<version>`;
  - timeouts, redirect limits and size caps;
  - connections to private, loopback and link-local addresses are refused (SSRF), unless a test build enables them.
- **The CSP stays strict.** New sources are added only for what a feature needs:
  - `blether-media:` for proxied media;
  - a fixed `frame-src` host list for embed players.
  - Remote `url()` in custom CSS stays blocked.

### 2.4 Testing

As for the rest of Blether: tests run against **real components, not mocks**.
- **WeeChat:** `weechat-headless`.
- **IRC:** ergo, in podman.
- **Reverse proxy:** nginx, in podman.
- **Notification sound:** D-Bus and PipeWire.
- **Fonts:** fontconfig.
- **Media previews:** local HTTP servers.
- **Uploads:** a local Up1 server (the software share.riseup.net runs) in podman.

Every feature gets:
- unit tests for its pure logic (Rust `#[test]` or vitest);
- live tests where the core or protocol changes;
- steps in the WebDriver e2e suites (`ui/e2e/*.e2e.mjs`), covering both the **on** and the **off** state.

Tests against third-party services (YouTube, share.riseup.net, …) are opt-in through `BLETHER_NET_TESTS=1`, so the default suite runs offline.

---

## 3. Features

Sizes: **S** is a small change in one or two layers. **M** spans core and UI with new components. **L** is a new subsystem.

### F1. Relay behind a reverse proxy under a URL path (S)

**Glowing Bear:** has a `path` setting (default `weechat`), so `wss://example.org/weechat` works through nginx or Caddy.

**Blether today:** `Endpoint::parse` (`crates/weechat-api/src/transport.rs:33`) keeps only `host:port` and drops any path. All requests go to `/api/...`.

**Behaviour:**
- **Path prefix:** `https://example.org/weechat` means base path `/weechat`. Requests become `POST /weechat/api/handshake`, `GET /weechat/api` (the WebSocket upgrade), and so on.
- **Default ports:**
  - A URL without a port gets the standard port for its scheme: 443 for https/wss, 80 for http/ws.
  - Today the default is 9000. To keep existing profiles working, URLs saved without a port get `:9000` added, once, when settings load.
- **Switch:** none needed. Without a path, behaviour is exactly as today.

**Changes:**
- `Endpoint::Tcp` gains `base_path: String`, normalized (leading `/`, no trailing `/`, empty for none).
- `Endpoint::api_path(&str) -> String` prefixes it. Only the HTTP-level paths go through it: the handshake `POST` in `http.rs` and the WebSocket upgrade URL in `connection.rs`.
- Request paths inside WebSocket frames (`{"request": "GET /api/buffers"}`) are read by WeeChat itself, not by the proxy, so they stay `/api/...`.
- The connect form's URL hint mentions the path form.
- Settings migration adds `:9000`, as above.

**Tests:**
- **Unit:** parse table: path, trailing slash, IPv6 with path, no port with each scheme, migration.
- **Live:** nginx (`docker.io/library/nginx:alpine`, `--network host`, listening on 127.0.0.1 only) proxies `/weechat/` to a testkit relay, with WebSocket upgrade headers.
  - Test with plain HTTP, and with TLS terminated at nginx using a self-signed cert, so pinning is tested through the proxy.
  - The session must connect and sync, then resync after the WeeChat restart that `TestWeechat` supports.
- **e2e:** a connections-suite step adds a profile `http://127.0.0.1:<nginx>/weechat`.

### F2. Sync read state with WeeChat: optional (S)

**Glowing Bear:** `hotlistsync` (default on).

**Blether today:** viewing a buffer always sends `/hotlist remove` and `/buffer set unread` (`core.rs` `mark_read`).

**Behaviour:** setting **"Sync read state with WeeChat"** (default **on**).
- **Off:**
  - Reading in Blether clears Blether's own counts only. WeeChat's unread list and read marker, as seen in the TUI and other clients, are untouched.
  - The unread marker in Blether's timeline uses a local "read up to line id" per buffer instead of `last_read_line_id`.

**Design:**
- The hotlist reconciler runs every 60 s and after bursts. With sync off it must not bring back counts the user has read locally:
  - For a buffer with a local read line *L*, the count is the number of loaded, displayed, non-self lines with `id > L`, by `notify_level`. Every line after a local read arrived during this session, so it is loaded.
  - Buffers without a local read take WeeChat's entry.
- This lives in `weechat-model` (`Model` keeps the local read lines), so it is unit-testable. The model also overrides `last_read_line_id` with the local read line, so the timeline marker needs no UI change.
- **Switching sync back on** pushes nothing retroactively. The next view of each buffer syncs as normal.

**Tests:**
- **Live core test:** with sync off, view a buffer with new lines. `GET /api/hotlist` must still list it, and the local count is 0. After 2 reconciler cycles the local count is still 0. A new line raises it to 1.
- **e2e:** the toggle exists, and a buffer read with sync off keeps its count in a second `serve`-controlled check.

### F3. Connect on launch, remember password (S)

**Glowing Bear:** `autoconnect` and `savepassword`.

**Blether today:**
- It always reconnects to the last profile on start (`src-tauri/src/lib.rs:331`).
- It always stores the password in the keyring.

**Behaviour:**
- **"Connect on launch"** (global, default **on**). When off, Blether starts on the connection screen with the last profile preselected.
- **"Remember password"** (per profile, default **on**; hidden for "This computer", whose password is generated).
  - **Off:** the password is never written to the keyring or file store. Turning it off deletes any stored password.
  - Connecting asks for the password. It is held in memory for the session only, so automatic reconnects still work, and is cleared on disconnect or quit.

**Design:**
- `Profile.remember_password: bool`, with serde default `true`.
- A new problem type, `Problem::PasswordRequired`, which `ConnectScreen` shows as a password panel, like the existing TOTP panel.
- The `connect` command takes `password: Option<String>`, as `save_profile` does today.
- Startup checks `connect_on_launch`, and never auto-connects a profile without a remembered password: it shows that profile's password prompt instead, and nothing is sent to the relay until the password is entered.

**Tests:**
- **Unit:** settings round-trip.
- **e2e:**
  - Profile with remember off: `secrets.json` contains no password.
  - App restart: the password panel appears; entering the password connects.
  - Restart with "connect on launch" off: the connection screen shows and nothing connects (the testkit relay sees no client).

### F4. Reopen the last buffer (S)

**Glowing Bear:** `bufferResume`.

**Blether today:** after a restart it opens whatever buffer it picks first.

**Behaviour:** **"Reopen last buffer"** (default **on**). After connecting, Blether selects the buffer viewed last time with this profile, if it still exists.

**Design:**
- Buffer ids aren't stable across WeeChat restarts, so store the buffer's full name: `Settings.last_buffer: HashMap<profile_id, String>`.
- `Core::set_view` records it, with the settings write debounced by 2 s.
- `attach` returns it, and `app.svelte.ts` uses it when there is no current buffer after `Synced`.

**Tests:**
- **e2e:** select `irc.ergo.#weechat`, restart the app, and that buffer is selected. With the setting off, the default buffer is selected.

### F5. Sidebar: unread-only, pinned buffers, sort order, filter field (M)

**Glowing Bear:** `onlyUnread`, pinned buffers (`localvar_set_pinned true`), `orderbyserver`, and the buffer filter box.

#### F5a. Only show buffers with unread messages
- **"Only show buffers with unread messages"** (default **off**). Also toggled by a filter button in the sidebar header, which the setting can hide.
- **What's shown:**
  - buffers with message, private or highlight counts above zero;
  - low-level activity (joins and parts) too, if **"Count joins/parts as unread"** is on (default **off**);
  - the current buffer, so it doesn't vanish while being read;
  - pinned buffers.
- Server groups with nothing visible are hidden.
- An empty list shows "All caught up".

#### F5b. Pinned buffers
- Pin or unpin from a **context menu** on a sidebar item (right-click, or long-press on touch) and from a pin button in the buffer header.
- **Storage:** Blether-side, per profile, by full buffer name (`Settings.pins: HashMap<profile_id, Vec<String>>`).
  - Pins survive WeeChat restarts without `buffer_autoset.py`, which Glowing Bear users need.
  - They aren't written into the user's WeeChat config.
- **"Respect WeeChat's `pinned` buffer variable"** (default **on**):
  - A buffer whose `local_variables.pinned == "true"` also counts as pinned. This is Glowing Bear's convention, so pins set there carry over.
  - Unpinning such a buffer offers to remove the variable, via `/buffer set localvar_del_pinned` on that buffer.
- **"Show pinned buffers in their own section"** (default **on**). This adds a "Pinned" group at the top. When off, pinned buffers stay in their group with a pin mark, and still bypass the unread filter.

#### F5c. Sort order
- **"Group buffers by server"** (default **on**, today's behaviour).
- **Off:** a flat list in WeeChat buffer-number order. Merged buffers (same number) sit next to each other. The server name is shown as secondary text where buffer names would be ambiguous.

#### F5d. Filter field
- **"Filter field in sidebar"** (default **off**, keeping today's "Jump to…" button, which opens the quick switcher).
- **On:** the button becomes a text field that filters the list in place, using the existing `fuzzyScore`. Enter opens the top match and Esc clears the field. These keys work inside the field only; they aren't global shortcuts.

**Design:**
- `sidebarGroups(metas, opts)` in `ui/src/lib/format.ts` becomes a pure function of the buffers plus `{unreadOnly, includeLow, pins, pinnedSection, sortByServer, filter, current, hotlists}`.
- `ContextMenu.svelte` comes from F6 (Phase 1); F5 and F11 reuse it.

**Tests:**
- **vitest:** `sidebarGroups` against the recorded fixture, for each option combination, including merged buffers and the WeeChat `pinned` variable.
- **e2e (real IRC):**
  - Pin `#weechat` from the context menu; it appears under "Pinned" and survives an app restart.
  - Unread-only hides read buffers and keeps the current one.
  - A bot message makes a hidden buffer reappear.
  - Number order matches WeeChat's `/buffer list`.

### F6. Mark everything as read (S)

**Glowing Bear:** Alt+H, which clears counts locally. Blether uses a menu item instead.

**Behaviour:**
- A **"Mark all as read"** item in a new sidebar header menu (⋯). This introduces `ContextMenu.svelte`, the app's first menu, and an in-app confirmation dialog (never `window.confirm`).
  - **"Show 'Mark all as read'"** (default **on**).
  - **"Ask before marking all as read"** (default **on**).
- If read-state sync (F2) is on, WeeChat is updated too, so the TUI and other clients see it. The confirmation says so.

**Design:**
- `Core::mark_all_read()` clears every hotlist in the model, emits the deltas, and updates the tray and title.
- With sync on, it sends two commands to `core.weechat` through `POST /api/input`, both verified in WeeChat 4.10.5:
  - `/allbuf /buffer set unread` (read markers);
  - `/hotlist clear` (WeeChat's unread list).

**Tests:**
- **Live core test:** lines in 3 buffers, then mark all read.
  - `GET /api/hotlist` is empty.
  - Each buffer's `last_read_line_id` equals its last line id.
  - With sync off, WeeChat's hotlist is unchanged.
- **e2e:** the menu item clears all badges, and the tray badge pixel returns to the no-badge state.

### F7. Unread indicators: optional (S)

**Glowing Bear:** `useFavico`, the unread count in the favicon. Blether's equivalents are the tray badge and the window title.

**Behaviour:**
- **"Unread badge on tray icon"** (default **on**).
- **"Unread count in window title"** (default **on**).

**Design:** checks in `TauriShell::unread_changed` (`src-tauri/src/lib.rs:47`). Turning the tray badge off restores the plain icon. Changing either setting redraws at once: after `set_prefs`, Core re-emits the current total through `unread_changed`.

**Tests:**
- **e2e:** with the badge off, a highlight leaves the tray icon unbadged, checked with the existing pixel test. With the title count off, the title stays "Blether".

### F8. Notification sound (S)

**Glowing Bear:** `soundnotification` (default on).

**Behaviour:**
- **"Play a sound"**: **Off** / **Desktop sound theme** / **Custom file…**. Default **off**, because desktops often already make a sound for notifications, and two sounds are worse than none.
- **Events:** the same as notifications (highlights, private messages), plus **"Even when Blether is focused"** (default **off**).
- **Independent of notifications:** sound can be on with notifications off.

**Design:**
- **With notifications on**, the sound goes into the notification itself, so the desktop's do-not-disturb mode applies:
  - It uses the hint `sound-name=message-new-instant` or `sound-file=<path>`.
  - Only when the notification server lists the `sound` capability (`GetCapabilities`). KDE Plasma here lists `sound` and `inhibitions`.
  - This needs notification hints, which `tauri-plugin-notification` doesn't expose on Linux. Use `notify-rust` directly for Linux notifications (it's already its backend).
- **Otherwise**, play it locally:
  - libcanberra (`canberra-gtk-play -i message-new-instant`, or `-f <file>` for a custom file); if that's missing, `pw-play <file>`.
  - Locally played sounds don't respect do-not-disturb, so check the `Inhibited` property of `org.freedesktop.Notifications` first and stay silent while it's set.
- At most one sound every 2 s.
- **Packaging:** libcanberra becomes a recommended dependency (deb/rpm) or an optional dependency (PKGBUILD).

- **"Custom file…"** opens a file chooser through `tauri-plugin-dialog`; a "Play" button tries the sound.

**Tests:**
- **Live core test:** with the window unfocused, an alert carries a sound; with it focused, only when "Even when Blether is focused" is on; two alerts within 2 s make one sound; sound works with notifications off.
- **e2e:** the e2e window is focused, so these steps turn on "Even when Blether is focused". Local playback uses a silent custom WAV, so the run makes no noise on the desktop.
  - Through the notification server: the `Notify` call seen by `dbus-monitor` carries the `sound-name` hint. This is the existing D-Bus test, extended.
  - With notifications off: `pactl list sink-inputs` shows a stream from `canberra-gtk-play` or `pw-play` while the sound plays.
  - With the setting off: neither appears.

### F9. Fonts and custom CSS (M)

**Glowing Bear:** `fontfamily`, `fontsize` (Blether already has text size) and `customCSS`.

#### Fonts
- **"Interface font"** and **"Message font"**. The message font is used when "Monospace messages" is on. Default empty, meaning the theme's stacks: `--font-ui` and `--font-mono` in `ui/src/app.css:5`.
- **The picker:**
  - A text field with suggestions from the installed fonts, from a Rust command `list_fonts` that runs `fc-list : family`, deduplicated and sorted.
  - It shows a live preview line.
  - Missing fonts fall back through the existing stacks.
- **How it's applied:** the setting sets `--font-ui` / `--font-mono` on `:root`, with the chosen family first.

#### Custom CSS
- **"Use custom CSS"** (default **off**).
- **The file:** `$XDG_CONFIG_HOME/blether/custom.css`.
  - "Edit…" creates it from a commented template if missing: the documented CSS variables (`--accent`, `--c-*`, `--r-*`, …) and stable class hooks.
  - It then opens the file in the user's editor (opener `openPath`).
- **Live reload:** Rust watches the file (the `notify` crate) and sends its contents (max 256 KB) to the UI. The UI puts it in the last `<style id="custom-css">`, so it wins.
- **Recovery:** if the CSS hides the settings, `BLETHER_NO_CUSTOM_CSS=1` or `blether --no-custom-css` ignores it. The settings text mentions this.
- **The CSP:**
  - `style-src` already allows inline styles.
  - `img-src`/`font-src` stay limited to the app, `data:` and `blether-media:`, so custom CSS can't load remote images or fonts (no tracking pixels). This is intended and documented in the template.

**Tests:**
- **e2e:**
  - Set the interface font to a font in `fc-list` (e.g. DejaVu Sans): the computed `font-family` starts with it.
  - Write `custom.css` with `.sidebar { outline: 3px solid rgb(1, 2, 3) }`: the computed style changes without a restart.
  - Turn it off: the style is gone.
  - Launch with `BLETHER_NO_CUSTOM_CSS=1`: ignored.

### F10. Text extras: channel links, colour swatches, maths (M)

**Glowing Bear:** `irclinky` (channels are links), `inlinecolour` (swatches) and `enableMathjax`.

#### Channel links
- **"Link channel names"** (default **on**).
- **Detection:** in IRC buffers, `#name` / `&name` tokens become links. The token must:
  - start at the beginning of the text, or after whitespace or `(`;
  - not be inside a URL;
  - have trailing `.,:;!?)]'"` stripped.
- **Click:** if `irc.<server>.<channel>` is open, select it. Otherwise send `/join <channel>` to `irc.server.<server>`, and select the buffer once it opens.
- **Design:** in Rust, next to URL detection (`linkify`, `crates/weechat-model/src/color.rs:430`), a span gets `channel: Option<String>`. Detection always runs, which is cheap; the setting only controls whether the UI renders a link.
  - The colour parser has no buffer context, so detection runs for every line. The UI renders channel links only in IRC buffers (`plugin == "irc"`); the non-IRC case is tested in vitest and e2e rather than in Rust.
- **Channel prefixes:** `#&`. The server's `CHANTYPES` isn't available through the api relay, so this is fixed.

#### Colour swatches
- **"Show colour swatches"** (default **on**, as in Glowing Bear).
- **Matches:** `#rrggbb`, `#rrggbbaa`, `rgb()/rgba()`, `hsl()/hsla()`. Not 3-digit `#abc`, which is too often a channel name. A small square is drawn after the text.
- **Design:** UI only, a regex in `Spans.svelte`. The text itself isn't changed.

#### Maths
- **"Render maths"** (default **off**, as in Glowing Bear).
- **Delimiters:** `$$…$$` (display) and `\(…\)` (inline). Not single `$`, to avoid currency false positives.
- **Design:**
  - Rendered with **KaTeX** rather than MathJax: smaller, synchronous, no network.
  - Bundled with its fonts, as a dynamically imported chunk, loaded only when enabled.
  - Settings: `throwOnError: false`, `trust: false`, plus `maxSize`/`maxExpand` limits, so a hostile message can't stall rendering.
  - A pure function `mathSegments(spans)` splits spans at the delimiters, as `linkify` does for URLs.

**Tests:**
- **Rust unit:** channel detection: punctuation, URLs containing `#`, `&` channels.
- **vitest:** channel links render only in IRC buffers.
- **vitest:** swatch regex and `mathSegments`.
- **e2e (real IRC):**
  - A bot says "join #weechat": the link selects the buffer. Saying "#newchan" joins it on ergo, verified by the second WeeChat.
  - `#ff0000` gets a swatch.
  - `\(x^2\)` renders `.katex` only when maths is on.
  - With maths off, no KaTeX chunk is requested: the page's Resource Timing entries (`performance.getEntriesByType('resource')`) and style sheets show no `katex` asset. WebKitWebDriver has no performance log.

### F11. Media previews (L)

**Glowing Bear:** embed plugins with `noembed` (default on, meaning click to show) and an NSFW guard. Plugins: image, audio, video, YouTube, Twitch, Dailymotion, AlloCine, Spotify, SoundCloud/Mixcloud, Google Maps, asciinema, yr.no meteogram, Gist, Pastebin, Giphy, Streamable, TikTok.

#### Behaviour
- **"Media previews"**: **Off** / **Click to show** / **Show automatically**. Default **click to show**, as in Glowing Bear.
  - **Click to show** makes **no** network request until clicked.
  - **Off** hides the controls completely.
- **A switch per provider type** (images, audio, video, and one per site below), all default on.
- **"Never auto-show in messages mentioning NSFW"** (default **on**; Glowing Bear's `nsfw` guard). Such messages stay click-to-show even in automatic mode.
- **"Load embedded players automatically"** (default **off**). Even in automatic mode, third-party players (iframes) wait for a click. They run third-party scripts; direct images and audio don't.
- **"Largest preview to download"** (default **10 MB**).
- **Per-buffer override:** buffer header menu, "Previews here: default / on / off", stored per profile by buffer name.
- **Each preview** has a header (type, host, "Hide"). Hidden or shown state is kept per line for the session.

#### Providers

| Provider | Matched (from Glowing Bear's patterns) | How it's shown |
|---|---|---|
| Image | `.bmp .gif .ico .jpeg .jpg .png .svg .tif .webp`, imgur and dropbox links | `<img>` via media proxy |
| Audio | `.flac .m4a .mp3 .oga .ogg .opus .wav …` | `<audio controls>` via media proxy |
| Video | `.mp4 .webm .ogv .mkv …`, imgur `.gifv` → `.mp4` | `<video controls>` via media proxy |
| Giphy | `giphy.com/gifs/…` | image via media proxy |
| yr.no meteogram | `yr.no/<lang>/<page>/<page>/<location-id>/…` | image `www.yr.no/en/content/<location-id>/meteogram.svg` via media proxy. *Checked: works* |
| Gist | `gist.github.com/<user>/<id>` | Rust fetches `api.github.com/gists/<id>`; first 3 files, 200 lines each, as plain preformatted text |
| share.riseup.net | `https://share.riseup.net/#<seed>` (any Up1 server set in §F12) | Rust downloads `/i/<ident>`, decrypts with the key from the link's fragment (§F12 crypto), then shows it by its type: image, audio, video or plain text. Not in Glowing Bear; added because Blether uploads go there |
| Pastebin | `pastebin.com/<id>` | Rust fetches `pastebin.com/raw/<id>`; plain text, 200 lines. Glowing Bear used an iframe; raw text loads no third-party scripts |
| YouTube | `youtube.com/watch?v=`, `youtu.be/`, `shorts/` | **Thumbnail** (`i.ytimg.com/vi/<id>/hqdefault.jpg` via media proxy) that opens the video in the browser. *Checked 2026-12-08:* the player answers "Error 153" without an HTTP Referer, which a `tauri://` page cannot send |
| ~~Twitch~~ | — | **Dropped** (checked 2026-12-08): Twitch's `frame-ancestors` allows only `http(s)://localhost` parents, not `tauri://localhost` |
| ~~Dailymotion~~ | — | **Dropped** (checked 2026-12-08): embeds now redirect to `geo.dailymotion.com`, which answers 403 without a player id registered with Dailymotion |
| Spotify | `open.spotify.com/{track,album,playlist,artist,episode,show}/…` | iframe `open.spotify.com/embed/…`. *Checked:* the preview player works (full playback needs DRM). `spotify:` URIs are not links in Blether, so they are not matched |
| SoundCloud / Mixcloud | `soundcloud.com/<user>/<track>`, `mixcloud.com/<user>/<mix>/` | iframe `w.soundcloud.com/player/?url=` / `player-widget.mixcloud.com/?feed=` (Mixcloud's old widget URL redirects there). *Checked: both work* |
| Streamable | `streamable.com/<id>` | iframe `streamable.com/e/<id>`. *Checked: works* |
| TikTok | `tiktok.com/@…/video/<id>` | iframe `www.tiktok.com/embed/v2/<id>`. Not Glowing Bear's `embed.js`, which the CSP forbids. *Checked: works* |
| asciinema | `asciinema.org/a/<id>` | iframe `asciinema.org/a/<id>/iframe`. *Checked: works* |
| Google Maps | `maps.google.*`, `google.*/maps` | iframe with `output=embed` (redirects to `/maps/embed`). *Checked: works* |
| ~~AlloCine~~ | — | **Dropped** (checked 2026-12-08): `iblogvision.aspx` still answers over HTTPS and embeds, but its player never got past a spinner |

#### Design

- **Detection** (UI, pure): `detectEmbeds(urls, prefs) -> Embed[]` in `ui/src/lib/embeds.ts`.
  - A table of `{id, kind, pattern, toEmbed}` built from the table above.
  - URLs come from span `href`s, which Rust already detects.
- **Media proxy** (Rust, `src-tauri/src/media.rs`):
  - **`media_probe(url)`** runs only after a click, or in automatic mode. It returns `{key, mime, bytes, width?, height?, duration?}`.
    - Fetching: `reqwest` + rustls, with the §2.3 rules: no cookies or Referer, 10 s timeout, ≤5 redirects, http(s) only, private/loopback/link-local addresses refused.
    - The IP check happens after DNS resolution (a custom resolver), so DNS rebinding can't get around it.
    - The size limit applies to `Content-Length` and to the streamed body.
    - The type is sniffed from the bytes (`infer`), not trusted from the header, and must match the expected kind.
    - Image dimensions come from the header bytes (`imagesize`), without decoding the whole image.
  - **Serving:**
    - Bytes go into an in-memory LRU cache (64 MB), served to the webview through a custom scheme: `blether-media://localhost/<sha256(url)>` (`register_asynchronous_uri_scheme_protocol`).
    - **Audio and video** are downloaded whole (within "Largest preview to download") and handed to the page as bytes, which plays them from a `blob:` URL. *Found in implementation:* WebKitGTK's media player only loads `http(s)` and `blob:` URLs, so it cannot play from a custom scheme, and a `Range` pass-through through `blether-media:` cannot work. A loopback HTTP server was rejected: other local programs could reach it.
- **No scroll jumps:**
  - The preview box is sized from the probe's width and height *before* the content loads.
  - Showing or hiding a preview above the viewport uses the Timeline's existing anchoring (`captureAnchor` / `restoreAnchor`). Previews must not reintroduce the scroll-jump bug that was fixed.
- **Iframes:**
  - Attributes: `sandbox="allow-scripts allow-same-origin allow-popups allow-presentation"`, `referrerpolicy="no-referrer"`, `loading="lazy"`, `allow="fullscreen; encrypted-media; picture-in-picture"`, no autoplay.
  - Popups and links from players open in the system browser, via a new-window handler. The main window is created in `setup` (not from the config) to install it.
  - *No navigation filter:* WebKitGTK reports the players' own frame navigations to the same handler as the main frame's, without saying which, so a filter would break players. The app's own links never navigate the main frame.
- **CSP** (`src-tauri/tauri.conf.json`):
  - `img-src` gains `blether-media:`; `media-src` is `blob:` (see Serving).
  - `frame-src` lists exactly the player hosts above.
  - Nothing loads unless the UI renders it.
- **UI:** `Embeds.svelte` under each message row in `Timeline.svelte`, plus the header menu override from F5's `ContextMenu`.

#### Tests
- **vitest:** detection table, one case per provider pattern from Glowing Bear's regexes, plus negatives.
- **Rust live tests** against a local HTTP test server serving:
  - real PNG, JPEG, GIF, MP4 and Opus files;
  - an oversized file;
  - a mislabelled MIME type;
  - a redirect loop;
  - a redirect to `127.0.0.1` (must be refused with the guard on);
  - a Range request.
  - Tests allow exact loopback addresses with `BLETHER_MEDIA_ALLOW=127.0.0.1:<port>` (loopback only, exact port); nothing else is exempt from the guard.
- **e2e (real IRC):**
  - A bot posts the test server's image URL.
  - Click to show: `img.naturalWidth > 0`, with the source on `blether-media:`.
  - Automatic mode expands without a click. An NSFW-tagged message doesn't.
  - Off mode shows no controls.
  - Expanding a preview above the viewport keeps the reading position (anchoring check).
- **`BLETHER_NET_TESTS=1`:** one real URL per site provider renders in its iframe. Run manually before releases.

### F12. Image upload to share.riseup.net (M)

**Glowing Bear:** paste or drop an image, upload it to Imgur (`iToken`, `iAlb`), and post the link.

**Blether:** the same flow, uploading to **[share.riseup.net](https://share.riseup.net/)** instead of Imgur (decision 2026-12-08). It needs no account or API key from the user, and the links are temporary.

#### The service (verified from its web client, 2026-12-08)

share.riseup.net runs [Up1](https://github.com/Upload/Up1), an encrypted file-sharing service.
- **Limits:** 50 MB per file; files are deleted after at most 12 hours.
- **Encryption:** the file is encrypted *before* upload. The server only stores ciphertext, and the decryption key exists only in the link's `#fragment`, which browsers never send to the server.
- **Who can view:** anyone with the link, until it expires. Viewing needs a browser with JavaScript (the page decrypts the file), or Blether itself (§F11).
- **Riseup's own CLI** ([up1-cli-client-nodejs](https://0xacab.org/riseup/share/up1-cli-client-nodejs)) uses the same API with the public key from the web client's `config.js`, so third-party clients are an intended use.

**Protocol**, from `js/loadencryption.js`, `js/encryption.js`, `js/updown.js` and the Up1 server:
1. **Seed:** 16 random bytes. `h = SHA-512(seed)`: `key = h[0..32]`, `iv = h[32..48]`, `ident = h[48..64]`. The link and the ident are the seed and ident encoded as base64url without padding (22 characters each).
2. **Plaintext:** a UTF-16BE JSON header `{"mime": "...", "name": "..."}`, then two zero bytes, then the file.
3. **Encryption:** AES-256-CCM as implemented by SJCL's `sjcl.mode.ccm.encrypt(aes(key), plaintext, iv)`:
   - default tag length (64 bits);
   - SJCL picks the length field L from the message length and truncates the 16-byte IV to a nonce of 15 − L bytes.
   - The Rust implementation must match SJCL exactly, so this is pinned by interop tests (below), not by reading SJCL.
4. **Upload:** `POST https://share.riseup.net/up` as `multipart/form-data` with `api_key` (the public key from `config.js`, `59Mnk5nY6eCn4bi9GvfOXhMH54E7Bh6EMJXtyJfs`), `ident`, and `file` (the ciphertext). The response is `{"delkey": "..."}`.
   - Up1's server answers errors with **HTTP 200** and a body `{"error": "...", "code": n}` (2 wrong API key, 3 bad ident, 4 ident taken), so the body decides.
   - It does **not** refuse oversized files: it truncates them silently. The client-side 50 MB check is the only one that applies.
5. **Link:** `https://share.riseup.net/#<seed>`.
6. **Download** (for §F11): `GET /i/<ident>`. Strip the `UP1\0` header the server adds, then decrypt.
7. **Delete:** `GET /del?delkey=<delkey>&ident=<ident>`. Success is a redirect (302 to `/`); failures are the HTTP 200 JSON errors above (10 wrong delete key, 9 no such file).
8. **CCM detail (verified by interop):** the length field L is 2, 3 or 4 bytes for plaintexts under 64 KiB, under 16 MiB, or larger, and the nonce is the IV's first 15 − L bytes.

#### Behaviour
- **"Upload images"**: **Off** / **share.riseup.net**. Default **off**. When off, pasting and dropping images do nothing special and no attach button is shown.
- **Triggers:** pasting an image into the composer, dropping a file onto the composer or timeline, or the attach button (only shown when uploads are on). Any file type works (Up1 isn't image-only); images get a thumbnail.
- **Confirmation sheet:**
  - shows a thumbnail, the file name and size, and "share.riseup.net · deleted after 12 hours · anyone with the link can open it";
  - files over 50 MB are refused before anything is sent;
  - **"Ask before uploading"** (default **on**).
- **"Remove location and camera data"** (default **on**): strips EXIF/XMP/IPTC from JPEG, PNG and WebP before encryption, without re-encoding (`img-parts`).
- **"Hide the file name"** (default **on**): the encrypted header carries `upload.<ext>` instead of the real name. Only people with the link can see it either way.
- **After upload:** the link is inserted at the cursor. **"Send immediately after upload"** is default **off**.
- **"Remember my uploads so I can delete them"** (default **on**):
  - Keeps `{ident, delkey, name, link, time}` for each upload in `$XDG_CONFIG_HOME/blether/uploads.json` (mode 0600). Entries are purged once 12 hours have passed.
  - A "Recent uploads" list (Uploads settings section) offers **Delete now** for each one.
  - When off, nothing is stored and early deletion isn't possible.
- **"Up1 server"** (advanced, default `https://share.riseup.net/` with its public API key): the same code works with a self-hosted Up1 server and its key. Links from that server are previewed by §F11 too.
- **Riseup's limits:** uploads are rate-limited client-side (at most 1 every 5 s) to be a polite client of a donation-funded service. The sheet links to riseup.net.

#### Design
- **Getting the file:**
  - Pasted images: browser bytes (`ClipboardEvent` → `ArrayBuffer`) go to Rust as a raw invoke body.
  - Dropped files: Tauri's drag-drop event provides file paths, which Rust reads.
- **`crates/blether-net`** (new): the §2.3 HTTP client shared with §F11 (guarded resolver, redirect checks, ring-based rustls with the system's roots).
- **`crates/up1`** (new, no Tauri): `encrypt(file, mime, name) -> (seed, ident, ciphertext)`, `decrypt(seed, bytes) -> (header, file)`, plus `upload`, `download` and `delete`.
  - Uses `aes`, `ccm` (nonce length chosen at runtime from L, as SJCL does) and `sha2`, with seeds from the OS random generator.
  - It's a separate crate so §F11 previews can use it too.
- **App side:** `src-tauri/src/upload.rs` (sheet commands, upload history, rate limit), and a lazy-loaded `UploadSheet.svelte`.
- **Network rules:** uploading uses the §2.3 HTTP rules. The private-address block doesn't apply to a user-configured Up1 server.

#### Tests
- **Interop with Riseup's real client code**, run in node against pinned copies of the site's `sjcl.min.js` and `encryption.js`, kept as test fixtures with their SJCL licence (BSD):
  - Blether's ciphertext decrypts with Riseup's `decrypt()`.
  - Ciphertext from Riseup's `encrypt()` decrypts with Blether's.
  - Sizes cross every SJCL L boundary: 0 B, 65 535/65 536 B, 16 MiB ± 1, 50 MB.
- **Live, offline:** a real Up1 server (`server/` from Upload/Up1, in a podman node container, loopback only):
  - upload, then download and decrypt matches the original;
  - delete, then a 404 follows;
  - a wrong API key is rejected;
  - an over-size file is refused before any request is made.
- **Location stripping:** a JPEG with GPS EXIF decrypts without its `Exif` segment, with identical pixel data.
- **e2e** against the local Up1 server:
  - Paste a PNG (synthesized `ClipboardEvent` with a real PNG): the sheet appears; confirm; the link is inserted.
  - Send it on IRC (ergo); click to show in Blether's own preview (§F11): `img.naturalWidth > 0`.
  - "Delete now" removes it from the server.
  - With uploads off, paste does nothing.
- **`BLETHER_NET_TESTS=1`:** one real upload to share.riseup.net, checked by download and decrypt, then deleted with its delkey straight away.

---

## 4. Order of work

| Phase | Features | Why first |
|---|---|---|
| 1 | F1 proxy path, F2 read-state sync, F3 launch/password, F4 last buffer, F6 mark all read, F7 indicators | Small and independent; mostly core and settings plumbing that later phases reuse (settings sections, `Core::set_prefs` paths) |
| 2 | F5 sidebar, F8 sound, F9 fonts/CSS, F10 text extras | UI-heavy; introduces `ContextMenu` (needed by F11) and the lazy-chunk pattern (KaTeX) |
| 3 | F12 uploads, then F11 media previews | Third-party networking: they share the Rust HTTP client, guard rules and CSP work. F12's `up1` crate comes first because F11 uses it to preview share.riseup.net links |

The settings dialog restructure (§2.2) lands with Phase 1. Each phase ends with:
- the full regression run: `cargo test --workspace`, clippy, `pnpm check`/`test`, and all e2e suites;
- a packaging check (deb/rpm/AppImage/PKGBUILD) where dependencies changed (F8 libcanberra; F11 and F12 new crates).

Sizes: F12 is M, F11 is L. Everything else is S or M; there is no XL work left.

## 5. Decisions (2026-12-08)

| Question | Decision | Effect on this spec |
|---|---|---|
| Upload destination (was: register an Imgur client ID?) | Use **share.riseup.net** for temporary images | §F12 rewritten for Up1; §F11 previews share.riseup.net links |
| Android app | **Not for now** | F14 removed; phones are a non-goal |
| Older WeeChat (legacy protocol) | **Not needed** | F13 removed; WeeChat 4.4+ (`api` relay) stays the requirement |
| Media preview default | **Click to show** | §F11 default |
| Sound default | **Off** | §F8 default |

## Appendix A: Settings

Global settings go in `Prefs`; per-profile settings in `Profile` or keyed by profile id.

| Setting (UI label) | Key | Scope | Type | Default | Feature |
|---|---|---|---|---|---|
| Sync read state with WeeChat | `sync_read_state` | global | bool | on | F2 |
| Connect on launch | `connect_on_launch` | global | bool | on | F3 |
| Remember password | `remember_password` | profile | bool | on | F3 |
| Reopen last buffer | `restore_last_buffer` | global | bool | on | F4 |
| Only show buffers with unread messages | `sidebar_unread_only` | global | bool | off | F5a |
| Show the unread filter button | `sidebar_unread_button` | global | bool | on | F5a |
| Count joins/parts as unread | `sidebar_unread_includes_low` | global | bool | off | F5a |
| Respect WeeChat's `pinned` buffer variable | `respect_weechat_pinned` | global | bool | on | F5b |
| Show pinned buffers in their own section | `pinned_section` | global | bool | on | F5b |
| Move buffers that mention you to the top | `sidebar_highlights_on_top` | global | bool | off | — |
| Group buffers by server | `sidebar_group_by_server` | global | bool | on | F5c |
| Filter field in sidebar | `sidebar_filter_field` | global | bool | off | F5d |
| Show "Mark all as read" | `mark_all_read_menu` | global | bool | on | F6 |
| Ask before marking all as read | `mark_all_read_confirm` | global | bool | on | F6 |
| Unread badge on tray icon | `tray_badge` | global | bool | on | F7 |
| Unread count in window title | `title_unread_count` | global | bool | on | F7 |
| Play a sound | `sound` | global | `off` \| `theme` \| `file` | off | F8 |
| Sound file | `sound_file` | global | path | — | F8 |
| Even when Blether is focused | `sound_when_focused` | global | bool | off | F8 |
| Interface font | `font_family` | global | string | "" (theme) | F9 |
| Message font | `mono_font_family` | global | string | "" (theme) | F9 |
| Use custom CSS | `custom_css` | global | bool | off | F9 |
| Link channel names | `link_channels` | global | bool | on | F10 |
| Show colour swatches | `colour_swatches` | global | bool | on | F10 |
| Render maths | `math` | global | bool | off | F10 |
| Media previews | `media_previews` | global | `off` \| `click` \| `auto` | click | F11 |
| Per-provider switches | `media_providers` | global | map id→bool | all on | F11 |
| Never auto-show in messages mentioning NSFW | `media_nsfw_guard` | global | bool | on | F11 |
| Load embedded players automatically | `media_iframes_auto` | global | bool | off | F11 |
| Largest preview to download | `media_max_mb` | global | int | 10 | F11 |
| Previews in this buffer | `media_buffer_overrides` | profile | map name→`on`\|`off` | — | F11 |
| Upload images | `upload_target` | global | `off` \| `up1` | off | F12 |
| Ask before uploading | `upload_confirm` | global | bool | on | F12 |
| Remove location and camera data | `upload_strip_metadata` | global | bool | on | F12 |
| Hide the file name | `upload_hide_name` | global | bool | on | F12 |
| Send immediately after upload | `upload_auto_send` | global | bool | off | F12 |
| Remember my uploads so I can delete them | `upload_history` | global | bool | on | F12 |
| Up1 server (advanced) | `upload_up1_server`, `upload_up1_api_key` | global | URL, string | share.riseup.net, its public key | F12 |

## Appendix B: Glowing Bear settings and what happens to them

| Glowing Bear setting | Blether |
|---|---|
| `theme`, `fontsize`, `nonicklist`/`alwaysnicklist` | Already present (theme, text size, show member list) |
| `hostField`/`port`/`tls` | Already present (profile URL) |
| `path` | F1 |
| `savepassword`, `autoconnect` | F3 |
| `noembed` | F11 (`media_previews`) |
| `onlyUnread` | F5a |
| `hotlistsync` | F2 |
| `orderbyserver` | F5c |
| `useFavico` | F7 (tray badge, title count) |
| `soundnotification` | F8 |
| `fontfamily` | F9 |
| `customCSS` | F9 |
| `enableMathjax` | F10 (KaTeX) |
| `iToken`, `iAlb` (Imgur) | Replaced by share.riseup.net (F12); no account needed |
| `readlineBindings`, `enableQuickKeys` | Not planned (keyboard shortcuts excluded) |
