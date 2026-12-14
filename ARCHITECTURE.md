# Architecture

How Blether's pieces fit together: which crate does what, the path a relay event takes to the
screen, where read state lives, and the rules for the core's locks. The README says what
Blether does; [`docs/development.md`](docs/development.md) says how to build and test it.

## Crates and the app

```
                         ┌──────────────────────────────┐
                         │ ui/ (Svelte page)            │
                         └──────────────▲───────────────┘
                                        │ Tauri commands, Channel<UiEvent>
┌───────────────────────────────────────┴───────────────────────────────────────┐
│ src-tauri (blether): core/, commands/, mobile.rs, desktop.rs, settings, …     │
└──┬───────────┬──────────────┬─────────────┬─────────────┬──────────┬──────────┘
   │           │              │             │             │          │
   ▼           ▼              ▼             ▼             ▼          ▼
weechat-   weechat-local  blether-store  blether-net     up1     blether-ssh
model      (managed        (history,     (HTTP to third  (Up1     (SSH in Rust,
(state,     WeeChat, ssh)   SQLite)       parties)        uploads) Android)
 deltas)       │              │             │                       │
   │           │              │             │                       │
   └───────────┴──────────────┴─────────────┴───────────────────────┘
                                   ▼
                     weechat-api (the relay "api" protocol)
```

Arrows point from a crate to what it depends on. `blether-ssh` uses `weechat-local` too, for
the tunnel's configuration. `weechat-testkit` starts throwaway WeeChats, IRC servers, sshd,
nginx and Up1 servers. It is used by the tests only.

| Crate | What it holds |
|---|---|
| `crates/weechat-api` | The relay client. `Connection` handles the HTTP handshake and the WebSocket, and `Session` reconnects and pings. Also the types of what the relay sends, and `Event`. |
| `crates/weechat-model` | The client-side state of one WeeChat: buffers, lines, nicklists and hotlist. `Model::apply` turns relay events into `Delta`s for the page. Also colour parsing (`color.rs`) and message search (`search.rs`). |
| `crates/weechat-local` | The built-in WeeChat: `weechat-headless` as a systemd user service, and SSH tunnels through the system `ssh`. |
| `crates/blether-ssh` | SSH tunnels in Rust (russh), for Android, which has no `ssh` program. |
| `crates/blether-store` | The history kept on this computer (SQLite). |
| `crates/blether-net` | HTTP to third-party servers (previews, uploads), without cookies or Referer, and refusing private addresses. |
| `crates/up1` | Up1 encrypted uploads (share.riseup.net). |
| `src-tauri` | The app. `core/` owns one connection, its model and read state, independent of Tauri behind the `Shell` trait. `connections.rs` keeps a core per open profile. `commands/` holds what the page calls. `lib.rs` wires them together, and `desktop.rs` and `mobile.rs` hold what is platform-specific. |
| `ui` | The page: `lib/app.svelte.ts` (state and actions), `lib/store.ts` (the reducer of deltas), `components/`. |

## A relay event, from the socket to the screen

1. **`Connection`** (`crates/weechat-api/src/connection.rs`) reads a WebSocket frame and turns
   it into an `Event` (`event.rs`, `Event::from_frame`).
2. **`Session`** (`session.rs`) passes it on as `SessionUpdate::Event`. It sends the other
   updates on the same channel: `Connecting`, `Synced` (after a (re)connection: the buffers and
   the hotlist), `Latency` (a ping answered) and `Disconnected`.
3. **`pump`** (`src-tauri/src/core/pump.rs`) receives the updates. It handles every kind of
   `SessionUpdate`: it takes events that arrived together as one batch, and handles the
   others in order.
4. **`Core::handle_events`** (`core/pump.rs`) applies the batch to the **`Model`** under one
   lock: `Model::apply` (`crates/weechat-model/src/lib.rs`) returns the `Delta`s. It then does
   the work each event calls for: the local history, the search cache, mentions, watched nicks,
   notifications and the read state.
5. **`Core::emit_deltas`** sends them as `UiEvent::Deltas` through the `Shell`. `TauriShell`
   (`src-tauri/src/lib.rs`) writes them to the page's `Channel<UiEvent>`.
6. **The page** (`ui/src/lib/app.svelte.ts`) receives the `UiEvent` and gives the deltas to
   **`applyDeltas`** (`ui/src/lib/store.ts`), which applies each `Delta` and returns a new store.
   The components show the store.

**Shared types.** The TypeScript types of what Rust sends (`ui/src/lib/generated.ts`) are
generated from the Rust types (`src-tauri/examples/ui_contract.rs`, `ui/scripts/gen-types.mjs`).
CI fails when they differ.

**Tests of the two models.** `store.test.ts` replays a session recorded from a real WeeChat
(`fixtures/session.json`, from `crates/weechat-model/examples/record_ui_fixture.rs`). It also
replays generated sequences (`fixtures/random-sessions.json`, from
`crates/weechat-model/tests/apply_props.rs`). In both, the page must end where the Rust model
does.

## Several connections

A `Core` is one connection. `Connections` (`src-tauri/src/connections.rs`) keeps one per open
profile, in the order they were opened, and `settings.json`'s `open_profiles` lists them for the
next launch.

- **Each core reports through a `ConnShell`**, which forwards to the window layer (the `Hub`,
  `TauriShell`) with the profile id: the page receives a `PageEvent`, a `UiEvent` and the
  connection it is about. The unread totals of the connections are added up for the tray.
- **Buffer ids are the app's** (`Ids`). Two WeeChats can give a buffer the same id, so a
  buffer keeps WeeChat's id unless another connection's buffer has it, and gets one of
  Blether's own then. `ConnShell` maps the ids of what a core sends (`Delta::map_buffer_ids`),
  and the commands map a page id back to its core and WeeChat's id (`Connections::resolve`).
  With one connection the page sees WeeChat's ids, as Android's notifications expect across
  restarts of the process.
- **The page** keeps a `Store` per connection (`app.svelte.ts`, `conns`), so a connection's
  reset replaces its own buffers only, and shows them merged (`mergeStores`), with the profile of
  each buffer (`owner`) for the settings kept per profile (pins, overrides, drafts).
- **Closing** a connection (`Connections::close`) disconnects it and sends an idle status with
  no profile, after which the page drops its store.

## Read state: three places that agree

- **WeeChat's hotlist.** These are the unread counts WeeChat keeps. With "Read state in sync
  with WeeChat" on, Blether tells WeeChat what was read (`core/read.rs`: `mark_read`,
  `sync_read`), and WeeChat's read marker moves with it.
  - WeeChat sends no event when its hotlist changes, for example when a buffer is read in
    another client. So `hotlist_reconciler` (`core/read.rs`) fetches the hotlist shortly
    after new lines and every minute, and sets the model's counts to it.
  - A fetch that may predate a read is not applied. The read epoch and the reads in flight
    (`Core::reading`) tell it so.
- **The model's local read mode.** With sync off, `Model::set_local_read` keeps the last line
  read per buffer in Blether only, and counts unread lines from it (`mark_read_local`). WeeChat
  is not told.
- **The page's `readMarkers`** (`app.svelte.ts`). This is where the "new messages" line goes
  in each buffer, kept for the session. When a buffer is left, its marker moves to its last
  line. When it is shown again, the line goes after the marker, or after WeeChat's
  `last_read_line_id` the first time.

Both modes send the result to the page as the same deltas (`Hotlist`, `BufferUpdated`), so the
page does not know which mode is on.

## Notifications off screen, and pushes (Android)

- **Live lines** alert in `Core::handle_line` (`core/alerts.rs`), unless their buffer is being
  read.
- **Lines missed while disconnected** arrive with a sync, not as new lines. While the core is
  off screen, `Core::notify_missed` alerts the unread ones newer than the profile's
  "alerted until" date: the newest line a connection has seen, kept by the shell in
  `alerted.json` (`src-tauri/src/alerted.rs`).
- **A push** (A1) reaches `PushService` (Kotlin), which runs `WakeWorker`. The worker calls
  `Native.wake`, which is `mobile::wake` in Rust. That function connects with the app's core,
  the window-less one, or a new one (`boot_connect`), and waits for the sync, whose
  `notify_missed` posts the notifications. Ten seconds later it disconnects again.
- **WeeChat's side** is a trigger built in `src-tauri/src/push.rs`. It posts a fixed body to
  the UnifiedPush address, so no message text leaves WeeChat that way.

## The core's locks

`Core` (`src-tauri/src/core/mod.rs`) has few locks, and the rules below keep them free of
deadlocks:

Each connection's core has its own locks; `Connections` takes its own (the cores, the ids, the
totals) briefly and alone, never while calling into a core that could lock it again.

- **`state: Mutex<State>`** holds what belongs to the connection: the model, the status, the
  buffer shown, the search cache, the history's bookkeeping and the pending read. It is taken
  through `Core::state()`.
- **`mirrors: Mutex<Mirrors>`** holds the settings the core reads (prefs, watched nicks,
  notification overrides, buffers to load at once). It is taken through `Core::mirrors()`.
- **`active: tokio::sync::Mutex<Option<Active>>`** holds the session and its tasks. It is the
  one lock held across `.await`s, and only briefly: `connect` opens the tunnel before taking
  it.
- **`ssh_prompts`** and **`askpass_program`** hold the SSH prompts' bookkeeping.
- **`secure`** holds what is known about WeeChat's secured data (`core/secure.rs`): whether it
  is still encrypted, the passphrase pop-up, and the waiters for WeeChat's answer to a
  `/secure decrypt`, which `handle_events` gives the core buffer's new lines. It is taken alone.

The rules:

- `state` and `mirrors` are taken one at a time and never across an `.await`. A guard bound
  with `let` lives to the end of its block, so such blocks call nothing that locks again.
  `emit_deltas` (it reads the unread total) and `set_status` are examples of calls that do
  lock again.
- `disconnect` clears the connection's state at once (`State::clear_connection`), and leaves
  nothing for the next sync to clean up.

## Contributing

[`CONTRIBUTING.md`](CONTRIBUTING.md) says what a change must pass, and how to record the fixtures
and regenerate the types named above.
