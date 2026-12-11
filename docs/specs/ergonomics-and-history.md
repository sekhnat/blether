# Spec: Day-to-day ergonomics, catch-up, history and connections

| | |
|---|---|
| Status | Phase 1 (G1–G9) shipped in 0.6.0; Phase 2 (G10, G12–G14) in 0.7.0; G11 skipped by the user on 2026-12-10; Phase 3 (G15–G18) in 0.8.0; Phase 4 (G19, G22–G24) in 0.9.0, G21 skipped by the user on 2026-12-10; Phase 5 (G20) not started. The decisions in §5 were accepted on 2026-12-10 |
| Date | 2026-12-09 |
| Baseline | Blether `ccb6c21` (0.4.0); Phase 1 starts from `be7d54c` (0.5.0), so line numbers below may have moved. Protocol facts were checked on 2026-12-09 against the WeeChat relay `api` specification (document version 4.10.5, `relay_api_version` 0.6); see Appendix B |
| Predecessor | [`glowing-bear-parity.md`](glowing-bear-parity.md): F1–F12, all shipped. Its rules (§2) apply here too |
| Scope | Everything Blether can do with what WeeChat already sends (**Tier 0**), daily IRC ergonomics (**Tier 1**), catching up and searching (**Tier 2**), and the subsystems that need new foundations (**Tier 3**) |

## 1. Goals and non-goals

**Goal:** make Blether the client people stay in all day. The parity work made it look good and connect anywhere; this spec is about what a regular IRC user does between reading and typing: acting on buffers, nicks and messages; finding a conversation; catching up on mentions; keeping history; and using more than one relay.

**Non-goals** (those of the predecessor stay: keyboard shortcuts, a phone app, older WeeChat, emoji images; the phone app is since covered by [`android.md`](android.md)):

- **Two-way sync of the input line.** The relay reports WeeChat's input but offers no way to set it; G5 is read-only.
- **Server-side search.** The relay has no filter or search parameters; G15 fetches and matches in Rust.
- **Editing sent messages, replies, typing indicators, away flags in the nicklist.** Neither WeeChat nor the `api` protocol exposes them.
- **Talking IRC directly.** Everything the user can click is a WeeChat command; Blether never imitates the IRC plugin.

## 2. Rules that apply to every feature

The predecessor's §2 applies in full (everything can be turned off; settings in `Prefs` with `#[serde(default)]`; third-party HTTP only in Rust; strict CSP; tests against real components). Additions:

### 2.1 Files on disk

- New data files (drafts, mention history, the history store) live in `$XDG_DATA_HOME/blether/` (usually `~/.local/share/blether/`), through a new `weechat_local::data_home()` next to `config_home()`. Settings stay in `config_home()`.
- Every file is created with mode 0600 (directory 0700), contains plain text of what was said, and is listed in the README's Configuration and Privacy sections, with the setting that deletes it.
- Turning a logging feature off keeps its file and stops writing; deleting is a separate, explicit action in Settings.

### 2.2 Per-profile data

- Maps keyed by profile id in `Settings` (as `pins` and `media_overrides` are), keyed inside by the buffer's **full name**, which survives WeeChat restarts; buffer ids do not (G20).
- `Profile` gets the flags that belong to a connection (G18, G19, G23).

### 2.3 Commands, not imitation

- A click that acts on WeeChat sends a WeeChat command through the existing `send_input` / `input_by_name`. Where the effect is only visible through events, the UI waits for the event (`buffer_closed`, `nick_removed`, a mode line) or shows the message WeeChat prints, in the buffer where WeeChat prints it.
- Destructive or irreversible actions (leave a channel, kick, ban, ignore, clear) ask first with the existing `ConfirmDialog.svelte`; never `window.confirm`.

### 2.4 Settings version

- `Settings::VERSION` moves to 2 only for G20 (one-time migration of `last_profile` into `launch_profiles`). Booleans added with serde defaults need no version bump. Every new field gets a round-trip test with an old file, as before.

### 2.5 README

- Each feature updates the README: Features, Keyboard-free access (buttons and menus; no new shortcuts), Configuration (new files) and Privacy (local files).

Sizes: **S** is a small change in one or two layers. **M** spans core and UI with new components. **L** is a new subsystem or an architectural change.

---

## 3. Features

### Tier 0 — Already received, not yet used

WeeChat already sends the following, and Blether already parses it; nothing surfaces it. These features are mostly plumbing that already exists plus a small amount of UI.

| What WeeChat sends | Where it arrives today | Feature |
|---|---|---|
| Round-trip of the keepalive ping, every 30 s | `SessionUpdate::Latency` → `UiEvent::Latency` → `app.latency`; never drawn | G1 |
| WeeChat and relay API versions | `Status.weechat_version`, `model.version`; shown only on the connection screen for an installed local WeeChat | G1 |
| Loaded scripts (`GET /api/scripts`) | `Connection::scripts()`; no command, no UI | G1 |
| `upgrade` and `quit` events | `Event::Upgrade` ignored; "WeeChat quit" kept as `status.message`, shown only on the connection screen (`ConnectScreen.svelte:265`) | G2 |
| `buffer.hidden` | filtered out in `AppState.metas` (`app.svelte.ts:97`) and `sidebarGroups` (`format.ts:147`); nothing in Blether hides or unhides | G3 |
| `buffer.keys` | decoded into `Buffer.keys`; `BufferMeta` omits it | G4 |
| `buffer.input`, `input_position`, `input_text_changed`, `input_text_cursor_moved` (sync is on with `input: true`) | `BufferChanged` refreshes `BufferMeta`, which has no input field | G5 |
| Any command through `POST /api/input` | the UI sends `/query` (`Nicklist.svelte:25`), `/join`, `/buffer set …` and the menu command of F6 only | G6, G7, G11 |
| Tray menu | Show and Quit (`build_tray`) | G7, G11 |
| Second launch arguments | ignored (`lib.rs:698`, the single-instance callback); the desktop entry has no `MimeType` | G9 |

#### G1. Connection health and About (S)

**Behaviour:** Settings → Connection shows **"This connection"** while connected: profile name, state, WeeChat version, relay API version, round-trip time ("—" until the first ping answer) and the loaded scripts (name, version, description). A **"Reconnect now"** button replaces the wait when the state is `reconnecting`. An **About** block at the end of Settings shows Blether's version, its update state (AppImage; existing `update_status`) and links to the README.

**Design:**
- `Status` gains `latency_ms: Option<u64>`, set in `Core::pump` on `SessionUpdate::Latency`, cleared when the state is not `connected`. It then travels with every `Status` event and with `attach`.
- `Core::connection_info()` returns `{ weechat_version, relay_api_version (from `model.version`), scripts }`; scripts are fetched on demand (`Connection::scripts()`), cached until the next reconnect.
- "Reconnect now" ends the session's wait between attempts (`Session::retry_now`), so the buffers stay on screen; in the `failed` state the connection screen's Connect does it, as today.
- The About block exists since 0.5.0 (version, how Blether was installed, updates); G1 adds the link to the README.

**Tests:** unit: `Status` round trip with `latency_ms`. Live: info matches `/api/version` of the testkit relay. e2e: the section shows the relay's WeeChat version; a latency appears within 35 s of connecting.

#### G2. Say why the connection dropped (S)

**Behaviour:** when WeeChat restarts (`upgrade`, plain connections only; with TLS the relay closes the socket first), the status reads "WeeChat is restarting; Blether reconnects by itself". When WeeChat quits (`quit`), it reads "WeeChat was stopped; Blether keeps trying every N s" and G1's "Reconnect now" is offered. Both messages appear where the countdown is shown today (sidebar row, top bar, status line); other disconnects keep the present wording.

**Design:** `Core::pump` sets `status.message` on `Event::Upgrade` and `Event::Quit` before applying the event to the model. The reconnect itself is unchanged: the session already resyncs after `upgrade_ended` (200 ms) and retries with backoff after `quit`. The sidebar, top bar and status line show `status.message` (shortened to one line) when present, else the countdown as today.

**Tests:** live: the testkit's WeeChat restart and quit produce the two messages. e2e (connections suite, which already restarts the relay): the message is visible during the retry.

#### G3. Hidden buffers (S)

**Behaviour:** **"Show hidden buffers"** (default **off**). When on, buffers hidden in WeeChat (`/buffer hide`, `buffer.hidden`) are listed in a **Hidden** section at the bottom of the sidebar, in muted style. The buffer menu (G6) gets **Hide** and **Unhide** (`/buffer hide <name>`, `/buffer unhide <name>`), so a buffer hidden from Blether can be found again. With the setting off, hidden buffers are not listed (today's behaviour) but the menu action **Unhide all** (`/buffer unhide -all`) is offered in the sidebar's ⋯ menu so nothing stays lost.

**Design:** `sidebarGroups` gets `includeHidden`; `AppState.metas` keeps filtering by default and exposes `allMetas` for the groups. The quick switcher lists hidden buffers only when the setting is on.

**Tests:** vitest: groups with hidden buffers, both settings. e2e: hide a buffer from the menu; it moves to Hidden (setting on) or disappears (off); **Unhide all** brings it back.

#### G4. Keys of free-content buffers (S)

**Behaviour:** **"Show buffer keys"** (default **on**). Buffers with free content (`fset`, `script`, `buflist`…) carry their key bindings; Blether shows them as a strip of buttons under the header (label such as `Ctrl+L`, `Alt++`, `↓`; tooltip: the command). Clicking sends the command on that buffer, which is what the key would do in WeeChat. The strip appears only when the buffer has keys and scrolls sideways when narrow.

**Design:** `BufferMeta` gains `keys: Vec<BufferKey>` (already serialized by `weechat-api`). Key labels come from a pure `keyLabel("meta-+")` in `ui/src/lib/format.ts`. Commands go through `send_input`.

**Tests:** vitest: key labels. Live: the `fset` buffer's snapshot has keys. e2e: open `/fset`, press the `↓` button, the buffer's lines change.

#### G5. WeeChat's input line (S)

**Behaviour:** **"Show WeeChat's input line"** (default **off**; it only matters to people who also use WeeChat's own interface). When on and the buffer's input line in WeeChat is not empty, a one-line note under the composer reads "WeeChat input: …" (truncated). Clicking it copies that text into Blether's composer (after any local draft, separated by a space; the note disappears when the two are identical). Blether never writes to WeeChat's input.

**Design:** `BufferMeta` gains `input` and `input_position`; the model stores them from every `BufferChanged` (the events carry the whole buffer). No new delta type: `BufferUpdated` already replaces the meta.

**Tests:** live: `/input insert hello` on a buffer produces `input == "hello"` in the model. e2e: with the setting on, the note shows and a click fills the composer; off, nothing shows.

#### G6. Buffer, nick and message menus (M)

**Behaviour:** the sidebar buffer menu, the nicklist and message rows get context menus (right-click; `ContextMenu.svelte`). Items depend on the buffer's plugin; IRC-only items appear in IRC buffers (`plugin == "irc"`).

- **Buffer:** Pin/Unpin (today), **Leave and close** (`/buffer close <name>`; WeeChat sends PART for a joined channel; asks first), **Hide / Unhide** (G3), **Clear messages** (`/buffer clear <name>`; asks first), **Copy name**.
- **Nick** (nicklist row, nick or avatar in a message): **Mention** (today's click), **Message** (`/query`, today's double-click), **Whois** (`/whois <nick>`; WeeChat shows the answer in the server buffer, which Blether then selects), **Op / Deop** (`/op`, `/deop`), **Voice / Devoice** (`/voice`, `/devoice`), **Kick…** (`/kick <nick> <reason>`, reason asked in a small dialog), **Kick and ban…** (`/kickban <nick> <reason>`), **Ignore…** (asks first; `/ignore addreplace <mask> <server>`, mask `user@host` from the line's `host_…` tag when known, else the nick: WeeChat matches an ignore against the nick or the host) and **Show ignores** (`/ignore list`, printed by WeeChat in the buffer). There is no "Stop ignoring": `/ignore del` takes only the ignore's number in that list, and the relay does not report the list; the confirmation says how to undo (`/ignore list`, then `/ignore del <number>`).
- **Message row:** **Copy message** (plain text), **Copy link** (when the message has exactly one), **Quote** (puts `<nick>: <text>` in the composer, truncated to 400 characters).

No settings: menus appear on right-click only.

**Design:** `ContextMenu.svelte` gains `danger` (red label) and separators. A pure `ircCommand(action, nick, host?)` in `ui/src/lib/format.ts` builds the IRC commands (vitest). `AppState.command(bufferId, text)` wraps `send_input`. Kick reasons and confirmations reuse `ConfirmDialog.svelte` (extended with an optional text field).

**Tests:** live: every command is accepted by the testkit relay and followed by its line (op → mode `+o`, kick → `irc_kick` line, ignore → no further alerts from the nick). e2e (ergo, a second client as the target): op and deop a bot, kick it, leave a channel; non-IRC buffers show no IRC items.

#### G7. Notification and tray actions (S)

**Behaviour:** a desktop notification has two actions: **Open** (default; also what most desktops send when the notification body is clicked) selects the buffer, shows the window if it is hidden in the tray and focuses it; **Mark read** clears that buffer (with WeeChat's own state, as reading does, when read state is synced). The tray menu gains **Mark all as read** and **Away / Back** (G11). Desktops that ignore actions (GNOME Shell shows none) lose nothing: the notification is unchanged.

**Design:** `alerts.rs` adds `.action("default", "Open").action("mark-read", "Mark read")` and waits for the action in the alert thread (`notify_rust::NotificationHandle::wait_for_action`; the thread already exists). `Alerter` reports the action through a closure given by `TauriShell::alert`, which emits `UiEvent::OpenBuffer { buffer_id }` or `UiEvent::MarkRead { buffer_id }` and, for Open, calls `show_main`. The UI handles the new events in `AppState.onEvent`. Tray items follow the existing `on_menu_event` pattern.

**Tests:** unit: action name → event. e2e: the existing D-Bus test (`dbus-monitor` sees `Notify`) also checks the `actions` array contains `default` and `mark-read`; with the badge off, Mark read leaves the tray unbadged (existing pixel test).

#### G8. Drafts and input history that survive a restart (S)

**Behaviour:** **"Keep unsent text and sent lines after a restart"** (default **on**). Unsent text and the last 200 sent lines per buffer are kept per profile, by buffer full name, in `drafts.json` under the data directory, and restored when the buffer is seen again after a restart. A draft is dropped when sent or emptied. Turning the setting off stops writing; **Delete saved drafts** removes the file.

**Design:** `AppState.drafts` and `history` stay the page's source of truth; changes are pushed to a new `save_drafts` command, debounced like `save_soon` (2 s). `attach` returns the stored drafts; the composer and history pick them up per buffer as today.

**Tests:** unit: file round trip, permissions 0600. e2e (the connections suite already restarts the app): a typed draft is still there after the restart; sending removes it.

#### G9. `irc://` and `ircs://` links (S)

**Behaviour:** Blether registers as a handler for `irc:` and `ircs:` links. `irc[s]://host[:port]/#channel[?nick=…]` does: select the channel if it is open; else join it on the connected server whose host matches (from the server buffer's title `IRC: host/port`, or its name), selecting the buffer when it opens (the pending-join logic of F10). When no connected server matches, a dialog lists the connected IRC servers to choose from. When not connected, the link is applied after the next sync.

**Design:** parsing in Rust, pure (`parse_irc_link`), run on the arguments of a cold start (`std::env::args()`; the single-instance plugin only delivers arguments to an already running instance) and in the plugin callback (`lib.rs:698`). The result is emitted as `UiEvent::IrcLink { host, port: Option, channels, nick: Option }`; the UI matches servers and reuses `openChannel`. `packaging/linux/blether.desktop` gets `Exec=blether %u` and `MimeType=x-scheme-handler/irc;x-scheme-handler/ircs;`.

**Tests:** unit: the parser (IPv6 hosts, several channels, parameters, junk). e2e: a second launch of the built binary with `irc://127.0.0.1:16667/#<channel>` (ergo of the dev relay) joins and selects the channel.

### Tier 1 — Daily ergonomics

#### G10. Multi-line paste guard (S)

**Behaviour:** **"Ask before sending more than N pasted lines"** (default **5**; 0 = never). Pasting, or sending, a text with more than N lines into a buffer without multiline input shows a sheet: "This text has 12 lines." with **Send as 12 messages**, **Upload as a link** (G14, when uploads are on) and **Cancel** (the text stays in the composer). Today the lines are sent one by one without asking.

**Design:** `Composer.svelte` counts lines on paste and before `send` (typed Shift+Enter lines count too). Pure `inputLines(text)` (the same split as `split_input` in core.rs: empty lines dropped) and `pasteSheet(text, options)` in `format.ts`. On paste the composer text is split into `before | pasted | after` around the selection; the paste is held back while the sheet is open, and Cancel puts the whole text in the composer. The sheet is `PasteSheet.svelte`, shown by `App.svelte` from `AppState.pasteAsk`, whose callbacks belong to the composer that asked. WeeChat marks IRC buffers `input_multiline` when the server offers IRCv3 `draft/multiline` (ergo does), and then sends a pasted text as one message: no sheet there. The relay sends no event when `input_multiline` changes; Blether sees it with the next event of that buffer.

**Tests:** vitest: the threshold. e2e: paste 6 lines, the sheet appears; "Send as 6" produces 6 messages on ergo.

#### G11. Away, and automatic away (S) — skipped

**Skipped (2026-12-10):** the user dropped this feature while planning Phase 2. The text below is kept for reference; the Away items of G7 and G13 are not built.

**Behaviour:** **Away** in the tray menu (G7) and the quick switcher (G13), with an optional message (**"Away message"**, default `Away`). It sends `/away <message>` to every connected IRC server buffer of the profile; **Back** sends `/away` to each. **"Set away after N minutes without input"** (default 0 = off) sets away itself after that time and comes back at the next input in Blether, only when Blether set the away. The state is tracked by Blether (the relay doesn't report it) and shown in the header and tray tooltip.

**Design:** `Core::set_away(message: Option<&str>)` iterates buffers with `kind == "server"` and sends `/away …` through `input`. `Prefs.away_auto_minutes`, `Prefs.away_message`. The idle timer runs in the UI, which knows about input, and calls the same command.

**Tests:** live: away then back produce a line in each server buffer. e2e: toggle from the tray; auto-away is driven with a test-only interval override (`BLETHER_E2E_AWAY_SEC`, as `BLETHER_MEDIA_ALLOW` does for media).

#### G12. Per-buffer notifications (S)

**Behaviour:** the buffer menu gets **Notifications here: as in settings / Always / Never**. Never: no notification and no sound from that buffer (counts, tray and title unchanged). Always: ordinary messages (notify level *message*) alert too, not only highlights and private messages. Stored per profile by buffer name, like `media_overrides`.

**Design:** `Settings.notify_overrides: HashMap<profile_id, HashMap<name, "mute" | "always">>` and a `set_notify_override` command modelled on `set_media_override`. `Core` holds no copy of the settings (only `Prefs`), so it gets its own copy of the whole map: at startup and from `set_notify_override` (`Core::set_notify_overrides`); `handle_line` looks it up for the connected profile (`status.profile_id`) by the buffer's full name, through a pure `alerts(line, kind, override)`. A muted line returns before `sound_for`, which counts the sounds it hands out. In the sidebar buffer menu the three choices read "Notifications here: as in settings / every message / never", the active one checked.

**Tests:** live: a highlight in a muted buffer makes no alert; a message in an *always* buffer makes one. e2e: set from the menu; the bot's message produces no `Notify` on D-Bus while the count still rises.

#### G13. The quick switcher as a palette (M)

**Behaviour:** the same `Ctrl+K` / "Jump to…" box (no new shortcut) also finds:
- **Commands:** a query starting with `/` lists WeeChat's completion of it (`/api/completion`, context *command*); Enter puts the command in the composer; nothing runs from the palette.
- **People:** a nick present in any loaded nicklist, or among recent speakers; Enter selects the buffer where the nick is (a query buffer first) and puts the mention in the composer.
- **Mentions** (when G16 exists): Enter opens the Mentions view.

**Design:** a pure `paletteEntries(query, { metas, counts, current, people, commands })` in `format.ts`, which also holds the buffer ranking that was inside `Switcher.svelte`. People come from a pure `nickIndex(buffers)` over the store's channels and queries (visible nicklist entries and the nicks of loaded lines, not joins), one per nick and server, own nicks left out; their target is their query, else the buffer of their newest line, else a nicklist with them. People are listed from two characters on, below buffers with an equal score, and not when their query is a buffer row already. Commands are WeeChat's completion of the query on the current buffer (`complete`), debounced 150 ms with older answers dropped, plus the line as typed; Enter puts the command in an empty composer, else at the caret (`AppState.insert(text, 'command')`). The Mentions entry waits for G16 (Phase 3); the Away entries of G11 are not built.

**Tests:** vitest: entries per query kind. e2e: `/join` offers commands and fills the composer; a nick jumps to its channel with a mention.

#### G14. Long text as an encrypted link (S)

**Behaviour:** with uploads on (F12), the paste sheet (G10) offers **Upload as a link** when the text has more than **N lines** (**"Offer to upload pastes longer than"**, default **15** lines or 10 KB; 0 = off). The text goes through the existing upload path as `paste.txt` (`text/plain; charset=utf-8`): the same confirmation, history, expiry and deletion; the link is put in the composer. Blether users see the text in the Up1 preview (F11); others open it in a browser.

**Design:** `AppState.uploadText(text, restore)` calls `upload_prepare` with the UTF-8 bytes and the `x-name` / `x-mime` headers it already accepts. `Prefs.paste_upload_lines`. The offer looks at the pasted part only (lines or 10 KB) and opens the sheet by itself, also on buffers with multiline input (where Send is one message). Choosing it takes the pasted part out of the composer and puts the caret where it was, so the link lands there; cancelling the upload (or closing its error) puts the text back.

**Tests:** e2e (local Up1 server): paste 20 lines, upload, the link is sent and click-to-show shows the text. With uploads off, no offer.

### Tier 2 — Catching up and searching

#### G15. Message search (M)

**Behaviour:** a search field in the buffer header (a magnifier button; also `/search` in the palette) opens a results panel beside the timeline: date, nick and a snippet with the match marked. Clicking a result scrolls the timeline to the line and marks it; **Previous/Next** walk the matches in the open buffer. Options: match case; **scope** (this buffer, or all buffers of the profile, merged); **from** a nick; **only mentions of me** (highlighted lines); **since** a date. A search of all buffers stops at 500 results and says so.

Search covers the lines WeeChat still holds (by default 4096 per buffer, `weechat.history.max_buffer_lines_number`; more with WeeChat's logger) and, when the history store is on (G19), everything stored, including offline.

**Design:**
- `weechat-api`: `Connection::all_lines(id, colors)` issues `GET /api/buffers/{id}/lines` without a `lines` parameter, which returns every line (Appendix B); fetched with `colors=strip` so matching sees plain text, eight buffers at a time, cached for the session in the core.
- `weechat-model`: a pure `search(lines, query, options) -> Vec<Hit>`; hits carry buffer id, line id, date, nick and the snippet.
- Core command `search(profile, buffers, query, options)`: the store first (G19, when on), then WeeChat's lines, merged with lines already loaded; duplicates removed by line id and date.
- UI: `Search.svelte`, in the member list's place (beside the chat, or over it when narrow); its form and results live in `AppState` so they survive buffer changes, and it searches again 300 ms after a change (older answers dropped). A result goes through `AppState.openAt` and the Timeline's reveal (G16). Older/Newer (Enter, Shift+Enter in the field) walk the results of the buffer shown. "Search messages" is a palette action: a `/` query lists WeeChat's commands (G13), so there is no `/search`.
- The core's per-buffer cache is joined with the lines that arrived after the fetch (from the model) and is dropped on every resync, buffer clear and close. One buffer returns at most 2000 hits.
- Free-content buffers are not searched (their lines are indexed by row, not by count).

**Tests:** unit: matching (case, nick, highlights, snippets, limits). Live: a word written 400 lines earlier, outside the 300-line window, is found. e2e: search a recent line, click the result, the line is in view; all-buffers mode lists hits from two channels.

#### G16. Mentions view and mention history (M)

**Behaviour:** a **Mentions** entry at the top of the sidebar (under Pinned) with the number of highlights since it was last opened. It opens a catch-up view listing every line that mentioned the user, and every private message, newest last, grouped by buffer with a header ("#chan · libera · 3"); a click opens the buffer at that line. **"Keep a history of mentions on this computer"** (default **on**) writes highlights to `mentions.jsonl` in the data directory (`date`, buffer, nick, text) for **30 days** (**"Keep mentions for"**, days), so the view also shows earlier sessions; **Clear mention history** is in Settings → Notifications. With the history off, the view shows this session only.

**Design:** `src-tauri/src/mentions.rs`: append, load, purge, clear; entries keyed by profile, buffer full name, date and text (a line comes again in every resync, and as WeeChat's backlog after a restart with a new line id). Not from `handle_line`, which skips the buffer being read, muted buffers and every line of a resync: `Core::record_mentions` runs in the pump for each `LineAdded` and for the lines of each `Reset` (so mentions made while Blether was disconnected are kept), and hands highlighted lines (displayed, not one's own) to a `Shell::mention` hook; the Tauri shell appends them while the setting is on. Private messages are not logged: the view lists those of the last day from the loaded buffers. Commands `mentions(profile) -> Vec<Mention>`, `clear_mentions(profile)` and `set_mentions_seen(profile, ms)` (`Settings.mentions_seen`, for the count). UI: `MentionsView.svelte`; `AppState.view = 'mentions'` (the selected buffer stays, `set_view` gets no buffer so nothing is marked read); the entry sits at the top of the buffer list (also when there is no Pinned group), the top bar's mention count opens it, and the palette offers it. Opening at a line goes through `AppState.openAt` → `reveal`, consumed by the Timeline: by line id in this session, else by text and a date within a second, loading older lines (up to ten pages) while the line is older than what is loaded; the row is scrolled to a third of the view and flashed. G19 imports this file into the store once, then deletes it.

**Tests:** unit: log round trip and purge. Live: a highlight is logged once (not again on reconcile). e2e: a bot mentions the user in two channels; the entry shows 2; one click opens the right buffer and line; the history survives a restart; Clear empties it.

#### G17. Watch list (S)

**Behaviour:** **Watch** in the nick menu (G6); watched nicks show a star in the nicklist. Alerts: **"When a watched nick joins a channel"** (default **on**), **"… sends a message in any channel"** (default **off**), **"… leaves IRC"** (default **off**); each is a notification like a highlight (sound and rules of G12 apply). Joins of one nick in several channels within a minute make one alert ("alice joined #a, #b"); at most one alert per nick per minute, so netsplits don't flood. The list is kept per profile.

**Design:** `Settings.watch: HashMap<profile_id, Vec<String>>`; `Prefs.watch_join`, `watch_message`, `watch_quit`. Core holds its own copy (`Core::set_watch`, at startup and from `set_watch`), as for G12. A separate path from `handle_line` (joins have notify level 0, and smart-filtered joins are not displayed): `Core::watch_line` in the pump, with a pure `watch_kind(line, prefs)` (`src-tauri/src/watch.rs`) on the tags `irc_join`, `irc_quit`, or a shown message. A buffer muted with G12 stays silent; a message that alerts by itself (a highlight) or one in the buffer being read is not told twice. `WatchState`: joins and quits are gathered for 2 s into one alert ("alice joined #a, #b"; a quit is printed in every shared channel), messages go at once, and after an alert the same nick and kind stay quiet for a minute. `Alert` gains `kind: AlertKind { Line, Watch(WatchKind) }`; titles "alice joined #chan", "alice in #chan", "alice left IRC". The nick menu gets Watch / Stop watching (IRC buffers); watched nicks show a star in the member list; Settings → Notifications lists them with remove buttons.

**Tests:** unit: the collapse rule. Live: a bot joining two channels makes one alert; a quit alert only with the setting on. e2e: watch a bot; it joins; the notification appears on D-Bus and the star in the nicklist.

#### G18. Set up IRC from Blether ("This computer") (M)

**Behaviour:** "This computer" gives the user an empty WeeChat with no network; today they must type `/server add …` into the core buffer. After the first connection to a managed profile that was not set up yet (`Profile.onboarded`, false), Blether shows **Set up your IRC** (also in Settings → Connection; **Skip** sets the flag):
1. **Nick** (default: the system user name).
2. **Network:** Libera Chat, OFTC, hackint, Snoonet, Rizon (host and TLS port to be confirmed against each network's docs when implemented), or **Other** (host, port, TLS).
3. **Sign in:** none; NickServ password; SASL (username and password).
4. **Channels to join.**
5. **Options:** connect when WeeChat starts; keep channel logs in WeeChat (`logger`).

**Connect** runs the commands on `core.weechat`, in order, with the passwords stored in WeeChat's secure data (never in Blether's settings): `/server add <name> <host>/<port> -tls`; `/set irc.server.<name>.nicks "<nick>"`; NickServ: `/secure set blether_<name>_pass <pw>` and `/set irc.server.<name>.password "${sec.data.blether_<name>_pass}"`; SASL: `/secure set blether_<name>_sasl <pw>`, `/set irc.server.<name>.sasl_username <user>` and `…sasl_password "${sec.data.blether_<name>_sasl}"`; `/set irc.server.<name>.autojoin "#a,#b"`; the two options; `/connect <name>`; `/save`. A network that already exists is updated (`/set` only). Blether waits for the server buffer's welcome line (the `irc_001` tag) and selects it; WeeChat's own errors (nick in use, SASL refused) stay visible there, and the dialog says "See the server buffer".

**Design:** a pure `setup_commands(form, existing) -> Vec<command>` in `src-tauri/src/irc_setup.rs` (unit-tested), all run on `core.weechat` by the `setup_irc` command (`Core::run_commands`, which never logs the text). Values are quoted; spaces, quotes, commas and semicolons in hosts, nicks and channels are refused, and line breaks in passwords. A network that exists gets `/set` lines and `/disconnect` before `/connect`; signing in with none clears `password` and the SASL options (`/unset`), so running it again changes the sign-in too. Logs off is `/set logger.level.irc.<name> 0`. The network name is the preset's key, or derived from the host ("irc.libera.chat" → "libera"). Presets (checked 2026-12-10, TLS on 6697 for all): irc.libera.chat (libera.chat/guides/connect), irc.oftc.net (oftc.net), irc.hackint.org (hackint.org/connect), irc.snoonet.org (snoonet.org/irc-servers), irc.rizon.net (third-party guides only). **Offered** after a sync when the profile is managed, not `onboarded`, and WeeChat has no IRC server buffer: a profile made before this existed, with networks set up by hand, is marked set up silently instead. The dialog waits for an `irc_001` line in the server buffer, then selects it and marks the profile; after 20 s without one it points to the server buffer, where WeeChat prints why. Also in Settings → Connection for managed profiles. Tests: `TestErgo` (weechat-testkit, ergo in podman on free loopback ports) for the live test and the managed e2e.

**Tests:** unit: commands per sign-in choice. Live: against the testkit WeeChat and ergo: the wizard joins, autojoin works, running it again updates without a duplicate network. e2e (managed suite): the full wizard against ergo; Skip is remembered.

### Tier 3 — Foundations

#### G19. Local history store (L)

**Behaviour:** **"Keep a history of messages on this computer"** (per profile, default **off**; G18 offers it). When on, every line Blether sees (initial sync, events, older lines fetched) is written to `history.db` in the data directory, kept **90 days** by default (0 = forever); **Delete history** is in Settings → Connection. It brings:
- **Offline reading:** while the connection is down, the timeline shows the stored tail of the buffer under an "Offline · history from this computer" note; the live lines replace it at the next sync.
- **Full-history search** (G15) and **mentions** (G16) beyond what WeeChat holds.
- **Catch-up:** on reconnect, when the oldest line fetched for a buffer is newer than the newest stored line, Blether fetches back to the stored line (as far as WeeChat holds) and marks the gap "While you were away".

**Design:** a new crate `crates/blether-store` (no Tauri): SQLite through `rusqlite` with the `bundled` feature (no system dependency; see §5), one connection owned by a dedicated thread (SQLite is not async), tables `lines(profile_id, buffer, line_id, date_ms, prefix, message, tags, displayed, highlight, notify_level, self_msg)` keyed by `(profile_id, buffer, line_id, date_ms)` (line ids restart with WeeChat; the date makes the key unique) and `buffers(profile_id, name, last_seen_ms)`; writes are batched (200 lines or 2 s). `Core` writes from `emit_deltas`, where every line passes. Search uses a plain scan per buffer; a full-text index is added only if a 100 000-line profile measures slower than 200 ms.

**Tests:** unit: schema, idempotent upsert, purge. Live: lines seen are stored; a reconnect after the testkit's restart fetches the gap. e2e: turn on, quit, start again offline: the tail shows with the note; search finds last session's line; Delete empties the file.

*As built (0.9.0):*
- **Write path.** Deltas carry parsed lines, not what WeeChat sent, so lines are written where the raw `Line`s pass: the `Synced` buffers, `LineAdded`/`LineDataChanged` events (a changed line replaces the stored one), `load_more`, the G24 load and the catch-up fetches; buffer descriptions (the api `Buffer` without lines, as JSON) on sync, `BufferOpened` and `BufferChanged`. Search's colour-stripped fetches are not written. The key is `(profile, buffer, date in µs, line id)`.
- **Store.** `crates/blether-store` as specified; one writer thread; a read commits what is queued first. Opened by `src-tauri/src/history.rs` the first time a profile with the history on connects (no file before), trimmed when opened, once a day and when the days change. `Profile.history` and `Prefs.history_days` (Appendix A). Deleting a connection deletes its history.
- **Offline.** `Core::connect` shows the stored buffers (description plus the last 300 lines) while connecting, with `Status.offline_history`; the UI shows the chat in that state with the note in the buffer header; the sync replaces them. Commands that need WeeChat fail as when reconnecting.
- **Older lines.** When WeeChat has nothing older, `load_more` asks the store for the page before the oldest loaded line (by date); those lines get ids of their own below every loaded id and below -1 (the "no line" read marker); a note marks where they end ("The messages above come from this computer"). After a sync a buffer is marked `has_more` when the store has older lines. Search adds the stored lines older than WeeChat's oldest.
- **Catch-up.** Before the sync's lines are written, the newest stored date per buffer is read; for each loaded buffer whose oldest synced line is newer and WeeChat has more, pages of 400 are fetched until the stored date is reached (at most 4000 lines); `BufferSnapshot.away` (`Delta::BufferAway`) places a "While you were away" note before the first line after it, saying when WeeChat no longer held the start of the gap.

#### G20. Several connections at once (L)

**Behaviour:** any number of profiles connected at the same time. The sidebar's top-level groups are connections (collapsible, with the profile name and a total), then servers as today. The quick switcher, previous/next buffer and next-activity navigation cover all buffers; the window title and tray badge sum every profile; notifications carry the profile name when more than one is connected; Mark all as read applies to all. **"Connect when Blether starts"** becomes a per-profile choice (`last_profile` migrates to it). The connection manager connects and disconnects profiles while the others stay connected.

**Design:** one `Core` per profile (the type is independent of Tauri and built around one session), kept in a `Connections` map in `App`. Every event is wrapped with its profile id (`UiEvent` gains a `profile` field), and all commands take `profileId` with `bufferId`. WeeChat buffer ids are memory addresses (Appendix B) and can repeat across instances, so every UI key becomes `<profile id>/<buffer id>` and the UI keeps one `Store` per profile; `AppState` merges them for the sidebar. `Settings.launch_profiles: Vec<String>`; `Settings::VERSION` = 2 migrates `last_profile`.

**Tests:** unit: key composition and store merging with equal buffer ids from two profiles. Live: two testkit WeeChats at once; commands reach the right one. e2e: two profiles connected; groups per connection; a notification is prefixed; disconnecting one leaves the other working; both reconnect at launch.

#### G21. Translations (M)

*Skipped by the user on 2026-12-10 (Phase 4).*

**Behaviour:** the interface follows the system language when a translation exists, else English; Settings → Appearance → **Language** (System / English / …). The first translation (§5) proves the infrastructure. Messages that come from Rust (`Problem` texts, upload and media errors) become codes that the UI translates, with the detail (file name, version) as parameters.

**Design:** a `ui/src/lib/i18n.ts` wrapper over `svelte-i18n` (ICU messages, locales loaded on demand) so components never import the library directly; a script extracts strings; a vitest check fails on a missing key in any locale. Rust: `Problem` and setup errors gain a `code` next to the English `message`.

**Tests:** vitest: key coverage. e2e: the app suite runs once under the second locale (smoke).

#### G22. Export and import settings (S)

**Behaviour:** Settings → Connection → **Export…** writes the profiles, pins, overrides and preferences to a chosen file (passwords are never included: they live in the keyring or `secrets.json`); **Import…** adds the profiles that are not present and, for an existing id, asks to replace or keep; preferences are replaced or kept, by choice.

**Design:** `export_settings(path)` and `import_settings(path, replace_missing, replace_prefs)` using `tauri-plugin-dialog`'s `save` and `open` (already used). The file is `settings.json`'s format.

**Tests:** unit: round trip and merge. e2e: export, delete a profile, import, the profile is back.

*As built (0.9.0):* `src-tauri/src/settings_io.rs`. The file leaves out what belongs to one computer (`last_profile`, `last_buffer`, `mentions_seen`) and the Up1 API key (a credential for a private server; the default key is written instead, and import keeps the one here); profiles carry no `has_*_secret` flag, so an imported profile asks for its password. Commands: `export_settings(path)` (0600, through `write_private`), `import_preview(path)` (the file's profiles and which exist here) and `import_settings(path, replace, prefs)`; a profile added or replaced brings its pins, media and notification overrides and watched nicks, a replaced one keeps the secrets saved here; preferences go through `save_prefs`. The files are chosen with the dialog plugin's `save`/`open` (`dialog:allow-save` added) through `ui/src/lib/dialogs.ts`: the native dialog is outside the web view and Tauri's `invoke` cannot be replaced in the page, so the e2e queues the path the dialog would return (`window.__bletherDialogAnswers`) and runs the export and import for real.

#### G23. Relay through a proxy (M)

**Behaviour:** a remote profile gets **Proxy** (`socks5://host:port`, `socks5h://host:port` for name resolution on the proxy, `http://host:port`); empty means direct, as today. The proxy is used for the handshake and for the WebSocket.

**Design:** `Target::Remote` gains `proxy: Option<String>` (serde default none); `Endpoint::Tcp` carries it. `http.rs` uses reqwest's proxy support; `transport.rs` opens the WebSocket through a SOCKS5 or HTTP `CONNECT` handshake written in the crate (tokio-tungstenite has none).

**Tests:** live: the testkit gains a loopback-only SOCKS5 server; the session connects through it; a wrong proxy gives a clear setup error. e2e (connections suite): a profile with the proxy connects.

*As built (0.9.0):*
- **Scope (user decision, 2026-12-10).** Link previews and uploads use the connected profile's proxy too (`blether_net::set_proxy`, set on connect; every client rebuilds itself when it changes; a proxy that cannot be read blocks them rather than letting them go direct). Update checks are not proxied.
- **Relay.** `weechat_api::proxy` (`Proxy::parse`, SOCKS5 without sign-in, HTTP `CONNECT`), used by `Endpoint::connect` for the handshake, the WebSocket and the REST calls alike: `http.rs` is not reqwest but the crate's own client over `Endpoint::connect`, so it needs nothing of its own. `socks5://` tries every address the name resolves to here, as a direct connection does. Proxies with a user name and password are refused when the profile is saved (they would need the keyring). A proxy that cannot be reached is `Error::Proxy` ("proxy host:port: …"), retried like a relay that cannot be reached; one that cannot be read is a setup problem at save and connect.
- **Tests.** Real proxies: OpenSSH's `ssh -D` through the testkit's sshd (`TestSocks`, SOCKS5 and `socks5h`) and tinyproxy in podman (`TestHttpProxy`, an image built from Alpine once; its log shows the `CONNECT`); the serve example's `--socks` for the e2e.

#### G24. Faster start with many buffers (M)

**Behaviour:** today the initial sync fetches 300 lines and the nicklist of every buffer, eight at a time, before anything is shown; with a hundred buffers that is the whole wait. Lines are fetched at start for the first 25 buffers in sidebar order and for the buffer to reopen; the others get their lines the first time they are shown (a short "Loading…" in their timeline) and before they are searched. Nicklists come with each buffer's lines, as now. No setting: the content is the same, sooner.

**Design:** `Connection::initial_sync` takes the eager buffer ids; `Model` marks buffers whose lines are not loaded; `Core::set_view` loads them on first view (the path of `load_more`); `BufferSnapshot.has_more` is unchanged.

*As built (0.9.0):* the sidebar order lives in the UI, so the eager rule is computed from what Rust knows: `SessionConfig.eager = Eager { first: 25, names }` makes `Connection::sync` fetch the first 25 buffers **by WeeChat number**, the buffers named (pins and the buffer to reopen, from `Settings`), and every buffer whose hotlist has private messages or highlights, so that mentions made while away are logged at once (G16). The hotlist now comes in the sync's first frame, with the buffer list and the subscription. A buffer synced without lines (`lines == None`) is `loaded: false` in its snapshot; nick events for it are ignored (the nicklist comes with its lines) and new lines are kept. `Core::ensure_loaded` fetches `GET /api/buffers/{id}?lines=-300&nicks=true` from `set_view` and `load_more`, and `Model::load_buffer` sends `Delta::BufferLoaded` with the whole buffer (lines fetched plus newer lines, nicklist). In local read mode, a buffer keeps WeeChat's counts until it is loaded. Search fetches every line of each buffer anyway (G15), so it needs no loading.

**Tests:** live: a WeeChat with many buffers syncs before every buffer's lines are fetched; a viewed buffer loads; counts and markers are right. e2e: the existing suites keep passing; the app suite's time to first message is logged.

#### G25. Start at login (S)

**Behaviour:** Settings → Connection → **Start Blether when I log in** (off by default) and, under it while on, **Start in the tray** (on by default): Blether starts hidden, connecting and notifying as usual, until the tray icon is clicked or Blether is started again. Without a tray the window opens.

**Design:** an XDG autostart entry, `$XDG_CONFIG_HOME/autostart/blether.desktop`, which KDE Plasma, GNOME and the other XDG desktops start at login. The entry is the setting, not `Prefs`: removing it in the desktop's own autostart settings (or `Hidden=true`, `X-GNOME-Autostart-enabled=false`) shows as off, and an exported settings file (G22) never carries it to another computer. "Start in the tray" is `--tray` in its `Exec`, which creates the main window hidden. Its program follows the install (`updates::Kind`): the AppImage file (`$APPIMAGE`, not the program in its temporary mount), the install script's program, `blether` from a package, else this program; at each start an entry that is on but starts another program is written again for this one.

*As built (0.10.0):* `src-tauri/src/autostart.rs`; commands `autostart_status` and `set_autostart(enabled, tray)` (async, file system only, no settings lock). `scripts/uninstall.sh` removes the entry when it starts that install; a package cannot, and its leftover entry starts nothing once `blether` is gone.

**Tests:** unit: on, off, tray, quoting by the Desktop Entry specification, an entry turned off by the desktop, the program followed. e2e (app suite): the toggles write and remove the entry.

---

## 4. Order of work

| Phase | Features | Why |
|---|---|---|
| 1 | G1–G9 | Plumbing that exists; each ships alone. G6 introduces the menus G3, G7, G12 and G17 reuse |
| 2 | G10, G14, G12, G13 (G11 skipped) | Small ergonomics on the composer, alerts and the switcher; G14 reuses F12 |
| 3 | G16, G15, G17, G18 | Mentions first (the palette's entry in G13 uses it), then search, the watch list, onboarding |
| 4 | G24, G19, G22, G23 (G21 skipped) | Foundations; G19 extends G15 and G16, G24 makes every suite faster (done first: G19's catch-up uses its per-buffer loading) |
| 5 | G20 | Last by default: see below |

**On G20:** the later multi-connection lands, the more commands and keys it touches. If several relays at once is a near-term need, do it right after Phase 1, so Phase 2–3 are written with profile ids from the start. Otherwise the single-profile code is simpler until then.

Each phase ends with the full regression run of the predecessor's §4 (workspace tests, clippy, `pnpm check`/`test`, all e2e suites) and a packaging check where dependencies change (G19 `rusqlite`, G23 none, G9 the desktop entry).

## 5. Decisions (accepted 2026-12-10)

| Question | Proposal | Feature |
|---|---|---|
| Mention history default | **On**, 30 days, only highlighted lines, 0600; the README says so | G16 |
| History store default | **Off** per profile (all messages are more sensitive than highlights); onboarding offers it; SQLite `bundled` (no system dependency, about 1.5 MB more in the binary) | G19 |
| Multi-connection | Phase 5 unless several relays is a near-term need | G20 |
| Away state | Tracked by Blether per session (the relay does not report it). Moot: G11 skipped | G11 |
| Quote format | `<nick>: <text>` | G6 |
| First translation | To choose with a maintainer who can review it | G21 |
| Network presets | The five networks named; hosts and ports confirmed against their docs at implementation | G18 |
| `irc://` links | Join without a confirmation; joining is harmless and visible | G9 |

## Appendix A. Settings

| Setting (UI label) | Key | Scope | Type | Default | Feature |
|---|---|---|---|---|---|
| Show hidden buffers | `show_hidden_buffers` | global | bool | off | G3 |
| Show buffer keys | `show_buffer_keys` | global | bool | on | G4 |
| Show WeeChat's input line | `show_weechat_input` | global | bool | off | G5 |
| Keep unsent text and sent lines after a restart | `keep_drafts` | global | bool | on | G8 |
| Ask before sending more than … pasted lines | `paste_confirm_lines` | global | int (lines) | 5 | G10 |
| Notifications here (per buffer) | `notify_overrides` | profile | map name → `mute` \| `always` | — | G12 |
| Offer to upload pastes longer than … lines | `paste_upload_lines` | global | int (lines) | 15 | G14 |
| Keep a history of mentions on this computer | `mentions_history` | global | bool | on | G16 |
| Keep mentions for | `mentions_history_days` | global | int (days) | 30 | G16 |
| Watched nicks | `watch` | profile | list of nicks | — | G17 |
| When a watched nick joins a channel | `watch_join` | global | bool | on | G17 |
| … sends a message in any channel | `watch_message` | global | bool | off | G17 |
| … leaves IRC | `watch_quit` | global | bool | off | G17 |
| IRC set up done | `onboarded` | profile | bool | false | G18 |
| Keep a history of messages on this computer | `history` | profile | bool | off | G19 |
| Keep history for | `history_days` | global | int (days) | 90 | G19 |
| Connect when Blether starts | `launch_profiles` | global | list of profile ids | from `last_profile` | G20 |
| Language | `language` | global | string | "" (system) | G21 |
| Proxy | `proxy` (in `Target::Remote`) | profile | URL string | none | G23 |
| Start Blether when I log in / Start in the tray | none: `~/.config/autostart/blether.desktop`, `--tray` | computer | file | off / on | G25 |

Data files (all under `$XDG_DATA_HOME/blether/`, mode 0600): `drafts.json` (G8), `mentions.jsonl` (G16), `history.db` (G19).

## Appendix B. Protocol facts this spec relies on

Checked on 2026-12-09 against the relay `api` specification for WeeChat 4.10.5 (`relay_api_version` 0.6):

- `GET /api/buffers/{id}/lines` returns every line of the buffer when `lines` is omitted; there are no filter or search parameters (G15, G24).
- Buffer objects carry `keys`, `input` and `input_position` (G4, G5).
- With sync on, the events `input_text_changed` and `input_text_cursor_moved` carry the buffer (G5).
- The events `upgrade` and `upgrade_ended` are sent only on plain (non-TLS) connections; `quit` always (G2).
- `GET /api/scripts` returns name, version, description, author and license (G1).
- `POST /api/input` answers 204 before running the command; effects are observed through events (`Connection::input`) (all command features).
- Buffer ids are memory addresses (the specification's examples read `1709932823238637`), so two WeeChat instances can use the same id (G20).

WeeChat behaviour relied on (to confirm in the live tests of each feature): `/buffer close` on a joined channel sends PART; `/whois` output appears in the server buffer (checked in G6's e2e); `weechat.history.max_buffer_lines_number` defaults to 4096; `${sec.data.…}` is evaluated in configuration options (G6, G15, G18).
