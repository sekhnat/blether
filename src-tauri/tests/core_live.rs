//! The app core (session → model → UI events, notifications, read state) against a real
//! weechat-headless, without a window.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use blether_lib::core::{Alert, AlertKind, ConnState, Core, DropReason, Mention, Problem, SearchQuery, Shell, Sound, Status, UiEvent, WatchKind};
use blether_lib::settings::{NotifyOverride, Prefs, Profile, SoundMode, Target};
use weechat_api::{BufferId, Credentials};
use weechat_model::{Delta, Hotlist};
use weechat_testkit as tk;

/// The delta a recorded event carries (the [`Recorder`] keeps one per event).
fn delta(e: &UiEvent) -> Option<&Delta> {
    match e {
        UiEvent::Deltas { deltas } => deltas.first(),
        _ => None,
    }
}

#[derive(Default)]
struct Recorder {
    events: Mutex<Vec<UiEvent>>,
    notifications: Mutex<Vec<(String, String, BufferId)>>,
    alerts: Mutex<Vec<Alert>>,
    unread: Mutex<Option<Hotlist>>,
    mentions: Mutex<Vec<Mention>>,
    alerted: Mutex<HashMap<String, i64>>,
    kept_passwords: Mutex<Vec<(String, String, bool)>>,
}

impl Shell for Recorder {
    /// Each delta of a batch is recorded as an event of its own ([`delta`] reads it back).
    fn emit(&self, event: UiEvent) {
        let mut events = self.events.lock().unwrap();
        match event {
            UiEvent::Deltas { deltas } => events.extend(deltas.into_iter().map(|d| UiEvent::Deltas { deltas: vec![d] })),
            event => events.push(event),
        }
    }
    fn alert(&self, alert: Alert) {
        if alert.notify {
            self.notifications.lock().unwrap().push((alert.title.clone(), alert.body.clone(), alert.buffer_id));
        }
        self.alerts.lock().unwrap().push(alert);
    }
    fn unread_changed(&self, total: Hotlist) {
        *self.unread.lock().unwrap() = Some(total);
    }
    fn mention(&self, mention: Mention) {
        self.mentions.lock().unwrap().push(mention);
    }
    fn alerted_until(&self, profile_id: &str) -> Option<i64> {
        self.alerted.lock().unwrap().get(profile_id).copied()
    }
    fn set_alerted_until(&self, profile_id: &str, date: i64) {
        self.alerted.lock().unwrap().insert(profile_id.to_owned(), date);
    }
    fn keep_password(&self, profile_id: &str, password: String, remember: bool) {
        self.kept_passwords.lock().unwrap().push((profile_id.to_owned(), password, remember));
    }
}

impl Recorder {
    async fn wait<T>(&self, mut f: impl FnMut(&[UiEvent]) -> Option<T>) -> T {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(v) = f(&self.events.lock().unwrap()) {
                return v;
            }
            assert!(
                tokio::time::Instant::now() < deadline,
                "timed out; events: {:#?}",
                self.events.lock().unwrap().iter().map(|e| format!("{e:?}").chars().take(160).collect::<String>()).collect::<Vec<_>>()
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
    async fn buffer_id(&self, name: &str) -> BufferId {
        let name = name.to_owned();
        self.wait(move |evs| {
            evs.iter().rev().find_map(|e| match delta(e) {
                Some(Delta::BufferOpened { buffer }) if buffer.meta.name == name => Some(buffer.meta.id),
                Some(Delta::Reset { buffers, .. }) => buffers.iter().find(|b| b.meta.name == name).map(|b| b.meta.id),
                _ => None,
            })
        })
        .await
    }
}

fn unix_profile(wc: &tk::TestWeechat) -> Profile {
    Profile {
        id: "test".into(),
        name: "test".into(),
        target: Target::Unix { path: wc.socket.display().to_string() },
        has_totp_secret: false,
        remember_password: true,
        has_ssh_secret: false,
        has_secure_passphrase: false,
        onboarded: false,
        history: false,
    }
}

async fn connected(wc: &tk::TestWeechat) -> (Arc<Core>, Arc<Recorder>) {
    connected_with(wc, Prefs::default()).await
}

async fn connected_with(wc: &tk::TestWeechat, prefs: Prefs) -> (Arc<Core>, Arc<Recorder>) {
    let rec = Arc::new(Recorder::default());
    let core = Core::new(rec.clone(), prefs);
    core.connect(&unix_profile(wc), Credentials::new(tk::PASSWORD)).await.unwrap();
    rec.wait(|evs| evs.iter().any(|e| matches!(e, UiEvent::Status { status } if status.state == ConnState::Connected)).then_some(())).await;
    (core, rec)
}

/// Events received together give the deltas that applying each in turn gives, in order.
#[tokio::test(flavor = "multi_thread")]
async fn handle_events_equals_applying_each_event() {
    use weechat_api::{Buffer, Event, Line, Nick};
    let buffer = |id: BufferId, name: &str| Event::BufferOpened(Box::new(Buffer { id, name: name.into(), lines: Some(vec![]), ..Buffer::default() }));
    let line = |id, tags: &[&str], text: &str| {
        Box::new(Line { id, notify_level: 1, tags: tags.iter().map(|t| t.to_string()).collect(), message: text.into(), ..Line::default() })
    };
    let events = vec![
        buffer(1, "core.a"),
        buffer(2, "core.b"),
        Event::LineAdded { buffer_id: 1, line: line(10, &["irc_privmsg", "notify_message", "nick_x"], "hello") },
        Event::LineAdded { buffer_id: 1, line: line(11, &["irc_privmsg", "notify_message", "nick_me", "self_msg"], "mine") },
        Event::LineAdded { buffer_id: 2, line: line(12, &["irc_privmsg", "notify_highlight", "nick_y"], "ping") },
        Event::NickAdded { buffer_id: 1, nick: Box::new(Nick { id: 5, name: "x".into(), visible: true, ..Nick::default() }) },
        Event::LineDataChanged { buffer_id: 1, line: line(10, &["irc_privmsg", "notify_message", "nick_x"], "hello, edited") },
        Event::LineAdded { buffer_id: 1, line: line(10, &["irc_privmsg", "notify_message", "nick_x"], "hello") },
        Event::BufferClosed { buffer_id: 2 },
    ];

    let mut model = weechat_model::Model::new();
    let expected: Vec<Delta> = events.iter().flat_map(|ev| model.apply(ev)).collect();
    assert!(expected.len() > events.len(), "the events give several deltas: {expected:?}");

    let core = Core::new(Arc::new(Recorder::default()), Prefs::default());
    let got = core.handle_events(&events).await;
    assert_eq!(got, expected);
    assert_eq!(core.snapshot(), Delta::Reset { buffers: model.snapshots(), version: None });
}

#[tokio::test(flavor = "multi_thread")]
async fn connects_syncs_and_streams_deltas() {
    let Some(wc) = tk::Builder::default().script("lines.py").start() else { return };
    let (core, rec) = connected(&wc).await;
    let core_id = rec.buffer_id("core.weechat").await;

    core.send_input(core_id, "/buffer add app1").await.unwrap();
    let id = rec.buffer_id("core.app1").await;
    wc.command("/tk_print core.app1 notify_message,nick_zoe,irc_privmsg zoe hi \\x02there");
    let line = rec
        .wait(|evs| {
            evs.iter().find_map(|e| match delta(e) {
                Some(Delta::LineAdded { buffer_id, line }) if *buffer_id == id => Some(line.clone()),
                _ => None,
            })
        })
        .await;
    assert_eq!(line.nick.as_deref(), Some("zoe"));
    assert_eq!(line.message.iter().map(|s| s.text.as_str()).collect::<String>(), "hi there");

    // Snapshot for a re-attaching UI contains the new buffer and its line.
    let Delta::Reset { buffers, version } = core.snapshot() else { panic!() };
    assert!(version.is_some());
    assert!(buffers.iter().any(|b| b.meta.id == id && b.lines.iter().any(|l| l.id == line.id)));

    let c = core.complete(core_id, "/buf", 4).await.unwrap();
    assert!(c.list.contains(&"buffer".to_owned()), "{:?}", c.list);

    core.disconnect().await;
    assert_eq!(core.status().state, ConnState::Idle);
}

/// Settings → Connection: versions as the relay reports them, and the loaded scripts.
#[tokio::test(flavor = "multi_thread")]
async fn connection_info_reports_versions_and_scripts() {
    let Some(wc) = tk::Builder::default().script("lines.py").start() else { return };
    let (core, _rec) = connected(&wc).await;
    let info = core.connection_info().await.unwrap();
    let v = wc.get("/api/version");
    assert_eq!(info.weechat_version.as_deref(), v["weechat_version"].as_str());
    assert_eq!(info.relay_api_version.as_deref(), v["relay_api_version"].as_str());
    assert!(info.scripts.iter().any(|s| s.name.starts_with("tk_lines")), "{:?}", info.scripts);
    core.disconnect().await;
    assert!(core.connection_info().await.is_err());
    assert_eq!(core.status().latency_ms, None);
}

fn statuses(evs: &[UiEvent]) -> impl Iterator<Item = &Status> {
    evs.iter().filter_map(|e| match e {
        UiEvent::Status { status } => Some(status),
        _ => None,
    })
}

/// Connected over TCP without TLS: `upgrade` is announced on plain connections only.
async fn connected_plain(wc: &tk::TestWeechat) -> (Arc<Core>, Arc<Recorder>) {
    let rec = Arc::new(Recorder::default());
    let core = Core::new(rec.clone(), Prefs::default());
    let profile = Profile { target: Target::Remote { url: wc.url(), pinned_cert: None, proxy: None }, ..unix_profile(wc) };
    core.connect(&profile, Credentials::new(tk::PASSWORD)).await.unwrap();
    rec.wait(|evs| statuses(evs).any(|s| s.state == ConnState::Connected).then_some(())).await;
    (core, rec)
}

/// `/upgrade`: the status says WeeChat is restarting until Blether is connected again.
#[tokio::test(flavor = "multi_thread")]
async fn status_says_when_weechat_restarts() {
    let Some(wc) = tk::start() else { return };
    let (core, rec) = connected_plain(&wc).await;
    rec.events.lock().unwrap().clear();
    wc.command("/upgrade");
    let after = rec
        .wait(|evs| {
            let all: Vec<&Status> = statuses(evs).collect();
            let i = all.iter().position(|s| s.reason == Some(DropReason::Restarting))?;
            let j = all[i..].iter().position(|s| s.state == ConnState::Connected && s.reason.is_none())?;
            Some(all[i..i + j].iter().map(|s| (*s).clone()).collect::<Vec<_>>())
        })
        .await;
    assert_eq!(after[0].message.as_deref(), Some("WeeChat is restarting; Blether reconnects by itself"));
    assert!(after.iter().all(|s| s.reason == Some(DropReason::Restarting)), "{after:#?}");
    assert!(after.iter().any(|s| s.state == ConnState::Reconnecting), "{after:#?}");
    core.disconnect().await;
}

/// `/upgrade -save` announces an upgrade but WeeChat goes on: once it answers a ping, the
/// status stops saying it restarts, without a reconnect.
#[tokio::test(flavor = "multi_thread")]
async fn status_recovers_after_upgrade_save() {
    let Some(wc) = tk::start() else { return };
    let (core, rec) = connected_plain(&wc).await;
    rec.events.lock().unwrap().clear();
    wc.command("/upgrade -save");
    // `wait` gives up after 10 s.
    let between = rec
        .wait(|evs| {
            let all: Vec<&Status> = statuses(evs).collect();
            let i = all.iter().position(|s| s.reason == Some(DropReason::Restarting))?;
            let j = all[i..].iter().position(|s| s.state == ConnState::Connected && s.reason.is_none())?;
            Some(all[i..i + j].iter().map(|s| (*s).clone()).collect::<Vec<_>>())
        })
        .await;
    assert!(between.iter().all(|s| s.state == ConnState::Connected), "{between:#?}");
    assert_eq!(core.status().message, None);
    core.disconnect().await;
}

/// A disconnect forgets the connection at once: the model, the status, and what was kept about
/// its buffers (search cache, scripts…), rather than waiting for the next sync.
#[tokio::test(flavor = "multi_thread")]
async fn disconnect_forgets_the_connection() {
    let Some(wc) = tk::start() else { return };
    let (core, rec) = connected(&wc).await;
    let weechat = rec.buffer_id("core.weechat").await;
    core.search(vec![weechat], SearchQuery { text: "anything".into(), ..SearchQuery::default() }).await.unwrap();
    core.connection_info().await.unwrap();
    assert!(!core.holds_no_connection(), "nothing was kept while connected");
    core.disconnect().await;
    assert!(core.holds_no_connection());
    assert_eq!(core.status(), Status::default());
}

/// The words that mention the user: read from WeeChat, set, and read back as WeeChat has them.
#[tokio::test(flavor = "multi_thread")]
async fn highlight_words_are_read_and_set_in_weechat() {
    let Some(wc) = tk::Builder::default().command("/set weechat.look.highlight \"rust,blether\"").start() else { return };
    let (core, _rec) = connected(&wc).await;
    assert_eq!(core.highlight_words().await.unwrap(), ["rust", "blether"]);
    core.set_highlight_words(&["  ferris ".into(), "".into(), "crab".into()]).await.unwrap();
    // WeeChat runs input on its next main-loop turn.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while core.highlight_words().await.unwrap() != ["ferris", "crab"] {
        assert!(tokio::time::Instant::now() < deadline, "{:?}", core.highlight_words().await);
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(core.set_highlight_words(&["a,b".into()]).await.is_err());
    core.set_highlight_words(&[]).await.unwrap();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while !core.highlight_words().await.unwrap().is_empty() {
        assert!(tokio::time::Instant::now() < deadline);
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    core.disconnect().await;
}

/// `/quit`: the status says WeeChat was stopped while Blether keeps trying.
#[tokio::test(flavor = "multi_thread")]
async fn status_says_when_weechat_stops() {
    let Some(wc) = tk::start() else { return };
    let (core, rec) = connected_plain(&wc).await;
    rec.events.lock().unwrap().clear();
    // Relay clients may not run /quit (relay.network.commands "*,!quit"); SIGTERM runs it, as
    // `systemctl stop` does (weechat.signal.sigterm "quit -yes").
    std::process::Command::new("kill").args(["-TERM", &wc.pid().to_string()]).status().unwrap();
    let stopped = rec.wait(|evs| statuses(evs).find(|s| s.state == ConnState::Reconnecting && s.reason == Some(DropReason::Stopped)).cloned()).await;
    let message = stopped.message.unwrap();
    assert!(message.starts_with("WeeChat was stopped; Blether keeps trying every "), "{message}");
    core.disconnect().await;
    assert_eq!(core.status().reason, None);
}

/// The buffer menu's commands act on the buffer they are sent to (G6).
#[tokio::test(flavor = "multi_thread")]
async fn buffer_menu_commands_act_on_their_buffer() {
    let Some(wc) = tk::Builder::default().script("lines.py").command("/buffer add menu1").start() else { return };
    let (core, rec) = connected(&wc).await;
    let id = rec.buffer_id("core.menu1").await;
    wc.command("/tk_print core.menu1 notify_message,nick_zoe zoe hello");
    rec.wait(|evs| evs.iter().any(|e| matches!(delta(e), Some(Delta::LineAdded { buffer_id, .. }) if *buffer_id == id)).then_some(())).await;

    core.send_input(id, "/buffer clear").await.unwrap();
    rec.wait(|evs| evs.iter().any(|e| matches!(delta(e), Some(Delta::LinesCleared { buffer_id }) if *buffer_id == id)).then_some(())).await;
    core.send_input(id, "/buffer close").await.unwrap();
    rec.wait(|evs| evs.iter().any(|e| matches!(delta(e), Some(Delta::BufferClosed { buffer_id }) if *buffer_id == id)).then_some(())).await;
    assert!(core.buffer_name(id).is_none());
}

/// A `/filter` sent from Blether reaches the lines already shown (WeeChat sends no event for
/// it): they are fetched again and the filtered ones updated.
#[tokio::test(flavor = "multi_thread")]
async fn a_filter_command_updates_the_lines_shown() {
    let Some(wc) = tk::Builder::default().script("lines.py").command("/buffer add filt").start() else { return };
    let (core, rec) = connected(&wc).await;
    let id = rec.buffer_id("core.filt").await;
    wc.command("/tk_print core.filt irc_join,nick_zoe --> zoe has joined");
    wc.command("/tk_print core.filt notify_message,nick_zoe zoe hello");
    rec.wait(|evs| evs.iter().filter(|e| matches!(delta(e), Some(Delta::LineAdded { buffer_id, .. }) if *buffer_id == id)).nth(1).map(|_| ())).await;

    core.send_input(id, "/filter add zjoins core.filt irc_join *").await.unwrap();
    let updated = rec
        .wait(|evs| {
            evs.iter().find_map(|e| match delta(e) {
                Some(Delta::LineUpdated { buffer_id, line }) if *buffer_id == id => Some(line.clone()),
                _ => None,
            })
        })
        .await;
    assert!(updated.tags.iter().any(|t| t == "irc_join") && !updated.displayed, "{updated:?}");

    rec.events.lock().unwrap().clear();
    core.send_input(id, "/filter del zjoins").await.unwrap();
    let shown = rec
        .wait(|evs| {
            evs.iter().find_map(|e| match delta(e) {
                Some(Delta::LineUpdated { buffer_id, line }) if *buffer_id == id => Some(line.clone()),
                _ => None,
            })
        })
        .await;
    assert!(shown.displayed);
}

/// Free-content buffers carry their keys (G4); WeeChat's input line follows the buffer (G5).
#[tokio::test(flavor = "multi_thread")]
async fn buffer_keys_and_weechat_input_reach_the_ui() {
    let Some(wc) = tk::Builder::default().command("/buffer add typing").start() else { return };
    let (core, rec) = connected(&wc).await;
    let core_id = rec.buffer_id("core.weechat").await;
    core.send_input(core_id, "/fset weechat.look.buffer_time").await.unwrap();
    let keys = rec
        .wait(|evs| {
            evs.iter().find_map(|e| match delta(e) {
                Some(Delta::BufferOpened { buffer }) if buffer.meta.name == "fset.fset" => Some(buffer.meta.keys.clone()),
                _ => None,
            })
        })
        .await;
    assert!(keys.iter().any(|k| k.key == "down" && k.command.starts_with("/fset")), "{keys:?}");

    let id = rec.buffer_id("core.typing").await;
    core.send_input(id, "/input insert hello").await.unwrap();
    let meta = rec
        .wait(|evs| {
            evs.iter().rev().find_map(|e| match delta(e) {
                Some(Delta::BufferUpdated { meta }) if meta.id == id && !meta.input.is_empty() => Some(meta.clone()),
                _ => None,
            })
        })
        .await;
    assert_eq!((meta.input.as_str(), meta.input_position), ("hello", 5));
}

#[tokio::test(flavor = "multi_thread")]
async fn notifications_and_read_state_follow_the_view() {
    let Some(wc) = tk::Builder::default().script("lines.py").command("/buffer add seen").command("/buffer add other").start() else {
        return;
    };
    let (core, rec) = connected(&wc).await;
    let seen = rec.buffer_id("core.seen").await;
    let other = rec.buffer_id("core.other").await;
    core.set_view(Some(seen), None, true).await;

    wc.command("/tk_print core.seen notify_highlight,nick_a a ping in viewed buffer");
    wc.command("/tk_print core.other notify_highlight,nick_b b ping elsewhere");
    wc.command("/tk_print core.other notify_private,nick_c c private-ish");
    wc.command("/tk_print core.other notify_message,nick_d d plain message");
    wc.command("/tk_print core.other notify_none,no_highlight,nick_e,self_msg e my own message");

    let notes = {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        loop {
            let n = rec.notifications.lock().unwrap().clone();
            if n.len() >= 2 || tokio::time::Instant::now() > deadline {
                break n;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    assert_eq!(notes.len(), 2, "{notes:?}");
    assert_eq!(notes[0], ("b in other".into(), "ping elsewhere".into(), other));
    assert_eq!(notes[1].0, "c");

    // Reconciled with WeeChat: viewed buffer has no unread (told once its lines stop, after
    // READ_SYNC_DELAY), the other one has.
    poll("viewed buffer removed from WeeChat's hotlist", || weechat_counts(&wc, seen).is_none()).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    let hot = wc.get("/api/hotlist");
    let ids: Vec<i64> = hot.as_array().unwrap().iter().map(|h| h["buffer_id"].as_f64().unwrap() as i64).collect();
    assert!(!ids.contains(&seen), "viewed buffer must be removed from WeeChat's hotlist: {hot}");
    assert!(ids.contains(&other));
    let unread = rec.unread.lock().unwrap().expect("unread total reported");
    assert_eq!(unread.counts[1..], [1, 1, 1], "message/private/highlight in `other` (self msg excluded)");

    // Switching to `other` marks it read on WeeChat too.
    core.set_view(Some(other), None, true).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let hot = wc.get("/api/hotlist");
    assert!(hot.as_array().unwrap().iter().all(|h| h["buffer_id"].as_f64().unwrap() as i64 != other), "{hot}");
}

/// Marking read a buffer with no counts in Blether (its lines came while it was being read)
/// still clears WeeChat's, at once.
#[tokio::test(flavor = "multi_thread")]
async fn marking_read_clears_weechats_counts_when_blether_has_none() {
    let Some(wc) = tk::Builder::default().script("lines.py").command("/buffer add read").start() else {
        return;
    };
    let (core, rec) = connected(&wc).await;
    let read = rec.buffer_id("core.read").await;
    core.set_view(Some(read), None, true).await;
    wc.command("/tk_print core.read notify_message,nick_a a line while reading");
    poll("WeeChat counts the line", || weechat_counts(&wc, read).is_some()).await;
    let Delta::Reset { buffers, .. } = core.snapshot() else { panic!() };
    assert!(buffers.iter().any(|b| b.meta.id == read && b.hotlist.is_empty()), "Blether counts nothing");
    core.mark_read(read).await;
    // Well before the read would be told after a quiet time (READ_SYNC_DELAY).
    let deadline = tokio::time::Instant::now() + Duration::from_millis(1000);
    while weechat_counts(&wc, read).is_some() {
        assert!(tokio::time::Instant::now() < deadline, "WeeChat still counts it: {}", wc.get("/api/hotlist"));
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

/// Lines in the buffer being read raise no hotlist count, in Blether or (after a short
/// quiet time) in WeeChat; once the buffer is not focused they count again.
#[tokio::test(flavor = "multi_thread")]
async fn focused_buffer_lines_make_no_hotlist_traffic() {
    let Some(wc) = tk::Builder::default().script("lines.py").command("/buffer add read").command("/buffer add other").start() else {
        return;
    };
    let (core, rec) = connected(&wc).await;
    let read = rec.buffer_id("core.read").await;
    let other = rec.buffer_id("core.other").await;
    core.set_view(Some(read), None, true).await;
    let mark = rec.events.lock().unwrap().len();
    let lines_in = |n: usize| {
        let rec = rec.clone();
        async move {
            rec.wait(|evs| {
                let added = evs[mark..].iter().filter(|e| matches!(delta(e), Some(Delta::LineAdded { buffer_id, .. }) if *buffer_id == read)).count();
                (added >= n).then_some(())
            })
            .await
        }
    };
    let print = |from: usize| {
        for i in from..from + 5 {
            wc.command(&format!("/tk_print core.read notify_message,nick_x x line {i}"));
        }
    };

    print(0);
    lines_in(5).await;
    assert!(weechat_counts(&wc, read).is_some_and(|c| c.iter().any(|n| *n > 0)), "WeeChat counts the lines until told");
    let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
    while weechat_counts(&wc, read).is_some_and(|c| c.iter().any(|n| *n > 0)) {
        assert!(tokio::time::Instant::now() < deadline, "WeeChat's hotlist still counts the buffer being read");
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    let hotlist_deltas = rec.events.lock().unwrap()[mark..]
        .iter()
        .filter(|e| matches!(delta(e), Some(Delta::Hotlist { buffer_id, .. }) if *buffer_id == read))
        .count();
    assert_eq!(hotlist_deltas, 0, "no hotlist delta for the buffer being read");
    assert_eq!(local_counts(&core, read), [0; 4]);

    // Switching away tells WeeChat at once.
    print(5);
    lines_in(10).await;
    assert!(weechat_counts(&wc, read).is_some_and(|c| c.iter().any(|n| *n > 0)));
    core.set_view(Some(other), None, true).await;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(1);
    while weechat_counts(&wc, read).is_some_and(|c| c.iter().any(|n| *n > 0)) {
        assert!(tokio::time::Instant::now() < deadline, "switching buffers did not clear WeeChat's hotlist within 1 s");
        tokio::time::sleep(Duration::from_millis(25)).await;
    }

    // Shown but not focused: the lines count.
    core.set_view(Some(read), None, false).await;
    print(10);
    poll("5 unread messages", || local_counts(&core, read) == [0, 5, 0, 0]).await;
}

/// Joins, parts, quits and nick changes never notify, also in a query, where everything else
/// does.
#[tokio::test(flavor = "multi_thread")]
async fn joins_parts_and_quits_in_a_query_do_not_notify() {
    let Some(wc) = tk::Builder::default()
        .script("lines.py")
        .command("/buffer add pv")
        .command("/command -buffer core.pv * /buffer set localvar_set_type private")
        .start()
    else {
        return;
    };
    let (_core, rec) = connected(&wc).await;
    let pv = rec.buffer_id("core.pv").await;
    wc.command("/tk_print core.pv irc_join,nick_d,log4 --> d has joined");
    wc.command("/tk_print core.pv irc_part,nick_d,log4 <-- d has left");
    wc.command("/tk_print core.pv irc_quit,nick_d,log4 <-- d has quit (bye)");
    wc.command("/tk_print core.pv irc_nick,irc_nick1_d,irc_nick2_e,log2 -- d is now known as e");
    wc.command("/tk_print core.pv notify_private,nick_e e a word in private");
    poll("the message's notification", || rec.notifications.lock().unwrap().iter().any(|n| n.2 == pv)).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let notes: Vec<_> = rec.notifications.lock().unwrap().iter().map(|n| n.1.clone()).collect();
    assert_eq!(notes, ["a word in private"]);
}

/// A1: off screen, a sync notifies the highlights and private messages that arrived while
/// Blether was disconnected, unread and newer than any line seen before; on screen, or seen
/// once already, they do not.
#[tokio::test(flavor = "multi_thread")]
async fn a_sync_off_screen_notifies_what_was_missed() {
    let Some(wc) = tk::Builder::default()
        .script("lines.py")
        .command("/buffer add busy")
        .command("/buffer add seen")
        .command("/buffer add pv")
        .command("/command -buffer core.pv * /buffer set localvar_set_type private")
        .start()
    else {
        return;
    };
    wc.command("/tk_print core.busy notify_highlight,nick_a a before the first connection");
    let (core, rec) = connected(&wc).await;
    let busy = rec.buffer_id("core.busy").await;
    let pv = rec.buffer_id("core.pv").await;
    // The first connection only notes what it has seen.
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(rec.notifications.lock().unwrap().is_empty());
    assert!(rec.alerted.lock().unwrap().contains_key("test"));

    let reconnect = async |core: &Arc<Core>| {
        core.disconnect().await;
        rec.notifications.lock().unwrap().clear();
        // Dates have a second's precision in some WeeChats: later than anything seen.
        tokio::time::sleep(Duration::from_millis(1100)).await;
    };
    let resync = async |core: &Arc<Core>| {
        let syncs = rec.events.lock().unwrap().len();
        core.connect(&unix_profile(&wc), Credentials::new(tk::PASSWORD)).await.unwrap();
        poll("the sync", || {
            rec.events.lock().unwrap()[syncs..].iter().any(|e| matches!(e, UiEvent::Status { status } if status.state == ConnState::Connected))
        })
        .await;
        tokio::time::sleep(Duration::from_millis(300)).await;
        let mut got: Vec<(String, BufferId)> = rec.notifications.lock().unwrap().iter().map(|n| (n.1.clone(), n.2)).collect();
        got.sort();
        got
    };

    core.set_off_screen(true).await;
    reconnect(&core).await;
    wc.command("/tk_print core.busy notify_highlight,nick_b b mentioned you");
    wc.command("/tk_print core.busy notify_message,nick_c c just talking");
    wc.command("/tk_print core.busy notify_highlight,nick_me,self_msg me my own");
    wc.command("/tk_print core.pv notify_private,nick_d d a private word");
    wc.command("/tk_print core.pv irc_quit,nick_d,log4 <-- d has quit (bye)");
    // Read in WeeChat meanwhile (another client): not told.
    wc.command("/tk_print core.seen notify_highlight,nick_e e read elsewhere");
    wc.command("/command -buffer core.seen * /buffer set unread");
    let got = resync(&core).await;
    assert_eq!(got, [("a private word".to_owned(), pv), ("mentioned you".to_owned(), busy)]);

    // Told once: the next sync has nothing new.
    reconnect(&core).await;
    assert_eq!(resync(&core).await, []);

    // On screen, the page shows what came: no notification, and it counts as seen.
    core.set_off_screen(false).await;
    reconnect(&core).await;
    wc.command("/tk_print core.busy notify_highlight,nick_f f while on screen");
    assert_eq!(resync(&core).await, []);
    core.set_off_screen(true).await;
    reconnect(&core).await;
    assert_eq!(resync(&core).await, []);
}

/// A1 past the buffers synced with their lines (C3.4): a buffer set to alert on every message,
/// beyond the first 25, has only plain messages in the hotlist; it is fetched with the sync all
/// the same, so what it missed is told, and "alerted until" does not pass over it.
#[tokio::test(flavor = "multi_thread")]
async fn a_buffer_that_alerts_on_every_message_past_the_first_25_is_told_what_it_missed() {
    let mut builder = tk::Builder::default().script("lines.py");
    for i in 1..=30 {
        builder = builder.command(format!("/buffer add b{i:02}"));
    }
    let Some(wc) = builder.start() else { return };
    let (core, rec) = connected(&wc).await;
    let b28 = rec.buffer_id("core.b28").await;
    core.set_notify_overrides(HashMap::from([("test".to_owned(), HashMap::from([("core.b28".to_owned(), NotifyOverride::Always)]))]));
    tokio::time::sleep(Duration::from_millis(300)).await;
    core.set_off_screen(true).await;
    core.disconnect().await;
    tokio::time::sleep(Duration::from_millis(1100)).await;

    wc.command("/tk_print core.b28 notify_message,nick_c c talking in the 29th buffer");
    let syncs = rec.events.lock().unwrap().len();
    core.connect(&unix_profile(&wc), Credentials::new(tk::PASSWORD)).await.unwrap();
    poll("the sync", || {
        rec.events.lock().unwrap()[syncs..].iter().any(|e| matches!(e, UiEvent::Status { status } if status.state == ConnState::Connected))
    })
    .await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let got: Vec<(String, BufferId)> = rec.notifications.lock().unwrap().iter().map(|n| (n.1.clone(), n.2)).collect();
    assert_eq!(got, [("talking in the 29th buffer".to_owned(), b28)]);
}

/// Push (A1, C3.8): the trigger set up in WeeChat, and its removal, are saved at once, so a
/// WeeChat that ends without saving (killed, a crash) keeps them.
#[tokio::test(flavor = "multi_thread")]
async fn the_push_trigger_is_saved_in_weechat_as_it_is_set_up_and_removed() {
    let Some(wc) = tk::Builder::default().start() else { return };
    let (core, _rec) = connected(&wc).await;
    let conf = wc.dir().join("trigger.conf");
    let saved = || std::fs::read_to_string(&conf).unwrap_or_default().contains("blether_push_abc123");
    let setup = blether_lib::push::setup_commands("abc123", "https://ntfy.example.org/upXyz?up=1").unwrap();
    core.run_commands(blether_lib::push::CORE_BUFFER, &setup).await.unwrap();
    poll("the trigger in trigger.conf", saved).await;
    core.run_commands(blether_lib::push::CORE_BUFFER, &blether_lib::push::remove_commands("abc123").unwrap()).await.unwrap();
    poll("the trigger gone from trigger.conf", || !saved()).await;
}

/// A split view (W3): lines in either pane are read, in Blether and in WeeChat; a buffer in
/// neither counts.
#[tokio::test(flavor = "multi_thread")]
async fn both_panes_of_a_split_view_are_read() {
    let Some(wc) =
        tk::Builder::default().script("lines.py").command("/buffer add left").command("/buffer add right").command("/buffer add other").start()
    else {
        return;
    };
    let (core, rec) = connected(&wc).await;
    let left = rec.buffer_id("core.left").await;
    let right = rec.buffer_id("core.right").await;
    let other = rec.buffer_id("core.other").await;
    core.set_view(Some(left), Some(right), true).await;
    for buffer in ["left", "right", "other"] {
        for i in 0..3 {
            wc.command(&format!("/tk_print core.{buffer} notify_message,nick_x x line {i}"));
        }
    }
    poll("3 unread messages in the buffer in neither pane", || local_counts(&core, other) == [0, 3, 0, 0]).await;
    assert_eq!(local_counts(&core, left), [0; 4]);
    assert_eq!(local_counts(&core, right), [0; 4]);
    // WeeChat is told of both, after their quiet time.
    poll("both panes read in WeeChat", || [left, right].iter().all(|id| weechat_counts(&wc, *id).is_none_or(|c| c.iter().all(|n| *n == 0)))).await;
    assert!(weechat_counts(&wc, other).is_some_and(|c| c.iter().any(|n| *n > 0)));

    // The split closed: the other pane's lines count again.
    core.set_view(Some(left), None, true).await;
    wc.command("/tk_print core.right notify_message,nick_x x after the split");
    poll("the closed pane counts again", || local_counts(&core, right) == [0, 1, 0, 0]).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn load_more_fetches_history_beyond_initial_window() {
    let Some(wc) = tk::Builder::default().command("/buffer add big").start() else { return };
    wc.input("core.big", "/repeat 1000 /print -buffer core.big history");
    // Wait until WeeChat has printed everything before syncing.
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while wc.get("/api/buffers/core.big/lines?lines=-100000").as_array().unwrap().len() < 1000 {
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(50));
    }
    let (core, rec) = connected(&wc).await;
    let id = rec.buffer_id("core.big").await;
    let Delta::Reset { buffers, .. } = core.snapshot() else { panic!() };
    let big = buffers.iter().find(|b| b.meta.id == id).unwrap();
    assert_eq!(big.lines.len(), 300);
    assert!(big.has_more);
    assert!(core.load_more(id).await.unwrap(), "700 → still more");
    assert!(!core.load_more(id).await.unwrap(), "all 1000 loaded");
    let Delta::Reset { buffers, .. } = core.snapshot() else { panic!() };
    let big = buffers.iter().find(|b| b.meta.id == id).unwrap();
    assert_eq!(big.lines.len(), 1000);
    assert!(big.lines.windows(2).all(|w| w[0].id < w[1].id));
}

#[tokio::test(flavor = "multi_thread")]
async fn bad_password_surfaces_a_problem() {
    let Some(wc) = tk::start() else { return };
    let rec = Arc::new(Recorder::default());
    let core = Core::new(rec.clone(), Prefs::default());
    core.connect(&unix_profile(&wc), Credentials::new("wrong")).await.unwrap();
    let problem = rec
        .wait(|evs| {
            evs.iter().find_map(|e| match e {
                UiEvent::Status { status } if status.state == ConnState::Failed => status.problem.clone(),
                _ => None,
            })
        })
        .await;
    assert!(matches!(problem, Problem::Auth { .. }), "{problem:?}");
}

/// A password typed for a connection is kept only once WeeChat accepts it: a mistyped one
/// never replaces one that works, and one given without typing (from the keyring) is not
/// saved again.
#[tokio::test(flavor = "multi_thread")]
async fn a_typed_password_is_kept_only_once_it_works() {
    let Some(wc) = tk::start() else { return };
    let rec = Arc::new(Recorder::default());
    let core = Core::new(rec.clone(), Prefs::default());
    let failed = |rec: Arc<Recorder>| async move {
        rec.wait(|evs| evs.iter().any(|e| matches!(e, UiEvent::Status { status } if status.state == ConnState::Failed)).then_some(())).await
    };
    let connected = |rec: Arc<Recorder>| async move {
        rec.wait(|evs| evs.iter().any(|e| matches!(e, UiEvent::Status { status } if status.state == ConnState::Connected)).then_some(())).await
    };

    core.connect_with(&unix_profile(&wc), Credentials::new("mistyped"), Some(true)).await.unwrap();
    failed(rec.clone()).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(rec.kept_passwords.lock().unwrap().is_empty(), "a refused password was kept");

    rec.events.lock().unwrap().clear();
    core.connect_with(&unix_profile(&wc), Credentials::new(tk::PASSWORD), Some(false)).await.unwrap();
    connected(rec.clone()).await;
    assert_eq!(*rec.kept_passwords.lock().unwrap(), [("test".to_owned(), tk::PASSWORD.to_owned(), false)]);

    // Kept once: a resync of the same connection does not keep it again.
    rec.events.lock().unwrap().clear();
    core.disconnect().await;
    core.connect(&unix_profile(&wc), Credentials::new(tk::PASSWORD)).await.unwrap();
    connected(rec.clone()).await;
    assert_eq!(rec.kept_passwords.lock().unwrap().len(), 1);
}

/// SSH profile: the core opens a real `ssh -L` tunnel (through a private sshd) to the relay's
/// UNIX socket, syncs, and recovers when the SSH connection drops.
#[tokio::test(flavor = "multi_thread")]
async fn ssh_profile_connects_and_recovers_from_tunnel_drop() {
    let (Some(wc), Some(sshd)) = (tk::start(), tk::TestSshd::start()) else {
        eprintln!("SKIP: needs weechat-headless and OpenSSH");
        return;
    };
    let rec = Arc::new(Recorder::default());
    let core = Core::new(rec.clone(), Prefs::default());
    let profile = Profile {
        remember_password: true,
        id: format!("ssh-test-{}", std::process::id()),
        name: "ssh".into(),
        target: Target::Ssh {
            destination: sshd.destination(),
            port: Some(sshd.port),
            remote_socket: Some(wc.socket.display().to_string()),
            remote_port: None,
            options: sshd.client_options(),
            host_key: None,
            public_key: None,
        },
        has_totp_secret: false,
        has_ssh_secret: false,
        has_secure_passphrase: false,
        onboarded: false,
        history: false,
    };
    core.connect(&profile, Credentials::new(tk::PASSWORD)).await.unwrap();
    let connected_count =
        |evs: &[UiEvent]| evs.iter().filter(|e| matches!(e, UiEvent::Status { status } if status.state == ConnState::Connected)).count();
    rec.wait(|evs| (connected_count(evs) >= 1).then_some(())).await;
    let _ = rec.buffer_id("core.weechat").await;

    assert!(sshd.drop_connections() > 0);
    rec.wait(|evs| evs.iter().any(|e| matches!(e, UiEvent::Status { status } if status.state == ConnState::Reconnecting)).then_some(())).await;
    // Supervisor reopens the tunnel, session reconnects and resyncs.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(30);
    while connected_count(&rec.events.lock().unwrap()) < 2 {
        assert!(
            tokio::time::Instant::now() < deadline,
            "did not reconnect; statuses: {:#?}\nsshd log:\n{}",
            rec.events
                .lock()
                .unwrap()
                .iter()
                .filter_map(|e| match e {
                    UiEvent::Status { status } => Some(format!("{:?} {:?}", status.state, status.message)),
                    _ => None,
                })
                .collect::<Vec<_>>(),
            sshd.log()
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let resets = rec.events.lock().unwrap().iter().filter(|e| matches!(delta(e), Some(Delta::Reset { .. }))).count();
    assert!(resets >= 2, "expected a resync after reconnect");
    assert_eq!(sshd.accepted(2), 2, "{}", sshd.log());
    core.disconnect().await;
}

/// Counts per buffer in the core's current state.
fn local_counts(core: &Core, id: BufferId) -> [u32; 4] {
    let Delta::Reset { buffers, .. } = core.snapshot() else { unreachable!() };
    buffers.iter().find(|b| b.meta.id == id).map(|b| b.hotlist.counts).expect("buffer")
}

/// WeeChat's hotlist counts for a buffer (`None` if it is not in the hotlist).
fn weechat_counts(wc: &tk::TestWeechat, id: BufferId) -> Option<Vec<u64>> {
    let hot = wc.get("/api/hotlist");
    hot.as_array()
        .unwrap()
        .iter()
        .find(|h| h["buffer_id"].as_f64().unwrap() as i64 == id)
        .map(|h| h["count"].as_array().unwrap().iter().map(|c| c.as_u64().unwrap()).collect())
}

async fn poll(desc: &str, mut f: impl FnMut() -> bool) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    while !f() {
        assert!(tokio::time::Instant::now() < deadline, "timed out: {desc}");
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

/// Read-state sync off (F2): reading in Blether clears Blether's counts only. WeeChat's
/// hotlist and read marker are untouched, the reconciler does not bring the counts back,
/// and new lines count again.
#[tokio::test(flavor = "multi_thread")]
async fn read_state_stays_local_when_sync_is_off() {
    let Some(wc) = tk::Builder::default().script("lines.py").command("/buffer add r").command("/buffer add elsewhere").start() else {
        return;
    };
    let (core, rec) = connected_with(&wc, Prefs { sync_read_state: false, ..Prefs::default() }).await;
    let r = rec.buffer_id("core.r").await;
    let elsewhere = rec.buffer_id("core.elsewhere").await;
    let marker_before = wc.get("/api/buffers/core.r")["last_read_line_id"].clone();
    wc.command("/tk_print core.r notify_message,nick_a a one");
    wc.command("/tk_print core.r notify_highlight,nick_b b two");
    poll("lines counted", || local_counts(&core, r) == [0, 1, 0, 1]).await;

    core.set_view(Some(r), None, true).await;
    assert_eq!(local_counts(&core, r), [0; 4]);
    core.set_view(Some(elsewhere), None, true).await; // leaving does not move WeeChat's marker either
    for _ in 0..2 {
        core.reconcile_hotlist_soon();
        tokio::time::sleep(Duration::from_millis(1500)).await;
        assert_eq!(local_counts(&core, r), [0; 4], "reconciling must not bring read counts back");
    }
    assert_eq!(weechat_counts(&wc, r), Some(vec![0, 1, 0, 1]), "WeeChat's hotlist is untouched");
    assert_eq!(wc.get("/api/buffers/core.r")["last_read_line_id"], marker_before, "WeeChat's read marker is untouched");

    wc.command("/tk_print core.r notify_message,nick_a a three");
    poll("new line counts", || local_counts(&core, r) == [0, 1, 0, 0]).await;
    core.reconcile_hotlist_soon();
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert_eq!(local_counts(&core, r), [0, 1, 0, 0]);
}

/// Mark all as read (F6): with sync on WeeChat's hotlist is cleared and every read marker
/// moves to the last line; with sync off only Blether's counts are cleared.
#[tokio::test(flavor = "multi_thread")]
async fn mark_all_read_with_and_without_sync() {
    let Some(wc) = tk::Builder::default().script("lines.py").command("/buffer add m1").command("/buffer add m2").command("/buffer add m3").start()
    else {
        return;
    };
    for sync in [false, true] {
        let (core, rec) = connected_with(&wc, Prefs { sync_read_state: sync, ..Prefs::default() }).await;
        let mut ids = vec![];
        for b in ["m1", "m2", "m3"] {
            ids.push(rec.buffer_id(&format!("core.{b}")).await);
            wc.command(&format!("/tk_print core.{b} notify_message,nick_a a unread in {b} sync={sync}"));
        }
        // The lines themselves, not only counts: those of the round before may still be there
        // (WeeChat's hotlist kept them with sync off), and a line arriving after the read counts.
        for b in ["m1", "m2", "m3"] {
            let text = format!("unread in {b} sync={sync}");
            rec.wait(|evs| {
                evs.iter().any(|e| matches!(delta(e), Some(Delta::LineAdded { line, .. }) if line.plain_text().contains(&text))).then_some(())
            })
            .await;
        }
        poll("unread everywhere", || ids.iter().all(|id| local_counts(&core, *id)[1] > 0)).await;
        poll("WeeChat hotlist", || ids.iter().all(|id| weechat_counts(&wc, *id).is_some())).await;

        core.mark_all_read().await.unwrap();
        let counts: Vec<_> = ids.iter().map(|id| local_counts(&core, *id)).collect();
        assert!(counts.iter().all(|c| *c == [0; 4]), "sync={sync}: {counts:?}");
        assert_eq!(rec.unread.lock().unwrap().unwrap().counts, [0; 4]);
        if sync {
            poll("WeeChat hotlist cleared", || wc.get("/api/hotlist").as_array().unwrap().is_empty()).await;
            for b in ["m1", "m2", "m3"] {
                let last = wc.get(&format!("/api/buffers/core.{b}/lines?lines=-1"))[0]["id"].clone();
                assert_eq!(wc.get(&format!("/api/buffers/core.{b}"))["last_read_line_id"], last, "read marker of {b}");
            }
        } else {
            core.reconcile_hotlist_soon();
            tokio::time::sleep(Duration::from_millis(1500)).await;
            assert!(ids.iter().all(|id| weechat_counts(&wc, *id).is_some()), "WeeChat's hotlist is untouched");
            assert!(ids.iter().all(|id| local_counts(&core, *id) == [0; 4]));
        }
        core.disconnect().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn sound_follows_focus_preferences_and_rate_limit() {
    let Some(wc) = tk::Builder::default().script("lines.py").command("/buffer add seen").command("/buffer add other").start() else {
        return;
    };
    let prefs = Prefs { sound: SoundMode::Theme, notifications: true, ..Prefs::default() };
    let (core, rec) = connected_with(&wc, prefs.clone()).await;
    let seen = rec.buffer_id("core.seen").await;
    let other = rec.buffer_id("core.other").await;
    let mut n = 0;
    // Print a highlight in `other` and return the alert it raised, if any.
    let mut ping = async |rec: &Recorder| -> Option<Alert> {
        n += 1;
        let before = rec.alerts.lock().unwrap().len();
        wc.command(&format!("/tk_print core.other notify_highlight,nick_b b ping {n}"));
        let text = format!("ping {n}");
        // A line in a buffer that is never viewed always reaches the model; wait for it.
        rec.wait(|evs| evs.iter().any(|e| matches!(delta(e), Some(Delta::LineAdded { line, .. }) if line.plain_text() == text)).then_some(())).await;
        tokio::time::sleep(Duration::from_millis(50)).await;
        let alerts = rec.alerts.lock().unwrap();
        assert!(alerts.len() <= before + 1);
        alerts.get(before).cloned()
    };

    // Window unfocused: notification with the sound.
    core.set_view(Some(seen), None, false).await;
    let a = ping(&rec).await.expect("alert");
    assert_eq!((a.notify, a.sound, a.buffer_id), (true, Some(Sound::Theme), other));
    // A second one within 2 s: notified, silent.
    let a = ping(&rec).await.expect("alert");
    assert_eq!((a.notify, a.sound), (true, None));

    // Focused (looking at another buffer): no sound unless asked for.
    tokio::time::sleep(blether_lib::core::SOUND_INTERVAL).await;
    core.set_view(Some(seen), None, true).await;
    let a = ping(&rec).await.expect("alert");
    assert_eq!(a.sound, None);
    core.set_prefs(Prefs { sound_when_focused: true, ..prefs.clone() });
    let a = ping(&rec).await.expect("alert");
    assert_eq!(a.sound, Some(Sound::Theme));

    // Sound without notifications, with a custom file.
    tokio::time::sleep(blether_lib::core::SOUND_INTERVAL).await;
    core.set_view(Some(seen), None, false).await;
    core.set_prefs(Prefs { notifications: false, sound: SoundMode::File, sound_file: Some("/x/ding.oga".into()), ..prefs.clone() });
    let a = ping(&rec).await.expect("alert");
    assert_eq!((a.notify, a.sound), (false, Some(Sound::File("/x/ding.oga".into()))));

    // Neither: nothing at all. A file mode without a file is silent too.
    tokio::time::sleep(blether_lib::core::SOUND_INTERVAL).await;
    core.set_prefs(Prefs { notifications: false, sound: SoundMode::Off, ..prefs.clone() });
    assert_eq!(ping(&rec).await, None);
    core.set_prefs(Prefs { notifications: false, sound: SoundMode::File, sound_file: None, ..prefs });
    assert_eq!(ping(&rec).await, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn notifications_can_be_muted_or_always_on_per_buffer() {
    let Some(wc) =
        tk::Builder::default().script("lines.py").command("/buffer add seen").command("/buffer add busy").command("/buffer add quiet").start()
    else {
        return;
    };
    let prefs = Prefs { sound: SoundMode::Theme, notifications: true, ..Prefs::default() };
    let (core, rec) = connected_with(&wc, prefs).await;
    let seen = rec.buffer_id("core.seen").await;
    core.set_view(Some(seen), None, false).await;
    let overrides = HashMap::from([(
        "test".to_owned(),
        HashMap::from([("core.busy".to_owned(), NotifyOverride::Mute), ("core.quiet".to_owned(), NotifyOverride::Always)]),
    )]);
    core.set_notify_overrides(overrides);
    let mut n = 0;
    // Print a line and return the alert it raised, if any.
    let mut print = async |buffer: &str, tags: &str| -> Option<Alert> {
        n += 1;
        let before = rec.alerts.lock().unwrap().len();
        wc.command(&format!("/tk_print core.{buffer} {tags},nick_b b line {n}"));
        let text = format!("line {n}");
        rec.wait(|evs| evs.iter().any(|e| matches!(delta(e), Some(Delta::LineAdded { line, .. }) if line.plain_text() == text)).then_some(())).await;
        tokio::time::sleep(Duration::from_millis(50)).await;
        rec.alerts.lock().unwrap().get(before).cloned()
    };

    // Muted: no notification and no sound for a highlight, and the sound is not used up.
    assert_eq!(print("busy", "notify_highlight").await, None);
    assert_eq!(print("busy", "notify_private").await, None);
    let a = print("quiet", "notify_highlight").await.expect("alert from an always buffer");
    assert_eq!((a.notify, a.sound.is_some()), (true, true), "the muted lines took no sound");
    // Always: an ordinary message alerts; a low line (join) does not.
    let a = print("quiet", "notify_message").await.expect("ordinary message in an always buffer");
    assert_eq!(a.title, "b in quiet");
    assert_eq!(print("quiet", "notify_low").await, None);
    // Back to the settings: the muted buffer's highlights alert again.
    core.set_notify_overrides(HashMap::new());
    assert!(print("busy", "notify_highlight").await.is_some());
    assert_eq!(print("quiet", "notify_message").await, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn mentions_are_reported_in_any_buffer_and_again_after_a_resync() {
    let Some(wc) = tk::Builder::default().script("lines.py").command("/buffer add seen").command("/buffer add busy").start() else {
        return;
    };
    let (core, rec) = connected(&wc).await;
    let seen = rec.buffer_id("core.seen").await;
    // Read and focused, or muted: a mention all the same.
    core.set_view(Some(seen), None, true).await;
    core.set_notify_overrides(HashMap::from([("test".to_owned(), HashMap::from([("core.busy".to_owned(), NotifyOverride::Mute)]))]));
    wc.command("/tk_print core.seen notify_highlight,nick_a a in view");
    wc.command("/tk_print core.busy notify_highlight,nick_b b muted");
    wc.command("/tk_print core.busy notify_message,nick_c c not a mention");
    wc.command("/tk_print core.busy notify_highlight,nick_me,self_msg me my own");
    let texts = |rec: &Recorder| rec.mentions.lock().unwrap().iter().map(|m| m.text.clone()).collect::<Vec<_>>();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while texts(&rec).len() < 2 && tokio::time::Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(texts(&rec), ["in view", "muted"]);
    let m = rec.mentions.lock().unwrap()[1].clone();
    assert_eq!((m.profile.as_str(), m.buffer.as_str(), m.label.as_str(), m.nick.as_deref()), ("test", "core.busy", "busy", Some("b")));
    assert!(m.date > 0);

    // While Blether is away, someone mentions the user: the resync reports it, with the
    // earlier ones again (the receiver drops those).
    core.disconnect().await;
    wc.command("/tk_print core.busy notify_highlight,nick_d d while away");
    rec.mentions.lock().unwrap().clear();
    core.connect(&unix_profile(&wc), Credentials::new(tk::PASSWORD)).await.unwrap();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    while !texts(&rec).iter().any(|t| t == "while away") && tokio::time::Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let mut got = texts(&rec);
    got.sort();
    assert_eq!(got, ["in view", "muted", "while away"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn search_finds_lines_older_than_those_loaded_in_every_buffer() {
    let Some(wc) = tk::Builder::default().script("lines.py").command("/buffer add one").command("/buffer add two").start() else {
        return;
    };
    // A marker, then 400 lines: outside the 300 lines loaded at sync.
    wc.command("/tk_print core.one nick_alice alice the needle is here");
    wc.command("/tk_print core.one notify_highlight,nick_bob bob me: a needle for you");
    for i in 0..400 {
        wc.command(&format!("/tk_print core.one nick_carol carol filler {i}"));
    }
    wc.command("/tk_print core.two nick_alice alice another NEEDLE");
    let (core, rec) = connected(&wc).await;
    let one = rec.buffer_id("core.one").await;
    let two = rec.buffer_id("core.two").await;
    let weechat = rec.buffer_id("core.weechat").await;
    let q = |text: &str| SearchQuery { text: text.into(), ..SearchQuery::default() };

    let r = core.search(vec![one], q("needle")).await.unwrap();
    assert!(!r.truncated);
    let texts: Vec<&str> = r.hits.iter().map(|h| h.hit.snippet.as_str()).collect();
    assert_eq!(texts, ["me: a needle for you", "the needle is here"], "newest first");
    assert!(r.hits.iter().all(|h| h.buffer_id == one));

    // Several buffers, merged newest first; the core buffer has no match.
    let r = core.search(vec![one, two, weechat], q("needle")).await.unwrap();
    assert_eq!(r.hits.len(), 3);
    assert_eq!(r.hits[0].buffer_id, two);
    // Conditions.
    let r = core.search(vec![one, two], SearchQuery { nick: Some("alice".into()), ..q("needle") }).await.unwrap();
    assert_eq!(r.hits.len(), 2);
    let r = core.search(vec![one, two], SearchQuery { mentions_only: true, ..q("") }).await.unwrap();
    assert_eq!(r.hits.iter().map(|h| h.hit.snippet.as_str()).collect::<Vec<_>>(), ["me: a needle for you"]);

    // A line that arrives after the fetch is found too (from the model).
    wc.command("/tk_print core.one nick_dave dave a late needle");
    rec.wait(|evs| evs.iter().any(|e| matches!(delta(e), Some(Delta::LineAdded { line, .. }) if line.plain_text() == "a late needle")).then_some(()))
        .await;
    let r = core.search(vec![one], q("late needle")).await.unwrap();
    assert_eq!(r.hits.len(), 1);
    // Clearing the buffer empties what is searched.
    wc.command("/buffer clear core.one");
    rec.wait(|evs| evs.iter().any(|e| matches!(delta(e), Some(Delta::LinesCleared { buffer_id }) if *buffer_id == one)).then_some(())).await;
    assert!(core.search(vec![one], q("needle")).await.unwrap().hits.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn watched_nicks_alert_once_for_joins_messages_and_quits() {
    let Some(wc) = tk::Builder::default()
        .script("lines.py")
        .command("/buffer add seen")
        .command("/buffer add a")
        .command("/buffer add b")
        .command("/buffer add muted")
        .start()
    else {
        return;
    };
    let prefs = Prefs { notifications: true, ..Prefs::default() };
    let (core, rec) = connected_with(&wc, prefs.clone()).await;
    let seen = rec.buffer_id("core.seen").await;
    let a = rec.buffer_id("core.a").await;
    core.set_view(Some(seen), None, false).await;
    core.set_watch(HashMap::from([("test".to_owned(), vec!["Alice".to_owned(), "bob".to_owned()])]));
    core.set_notify_overrides(HashMap::from([("test".to_owned(), HashMap::from([("core.muted".to_owned(), NotifyOverride::Mute)]))]));
    let watch_alerts =
        |rec: &Recorder| rec.alerts.lock().unwrap().iter().filter(|a| matches!(a.kind, AlertKind::Watch(_))).cloned().collect::<Vec<_>>();
    let settle = || tokio::time::sleep(blether_lib::watch::GATHER + Duration::from_millis(700));

    // Joins in two buffers at once: one alert naming both; a join in a muted buffer: none.
    wc.command("/tk_print core.a irc_join,nick_alice --> alice has joined a");
    wc.command("/tk_print core.b irc_join,nick_alice --> alice has joined b");
    wc.command("/tk_print core.muted irc_join,nick_bob --> bob has joined muted");
    wc.command("/tk_print core.a irc_join,nick_carol --> carol is not watched");
    settle().await;
    let got = watch_alerts(&rec);
    assert_eq!(got.len(), 1, "{got:?}");
    assert_eq!((got[0].title.as_str(), got[0].buffer_id, got[0].kind), ("alice joined a, b", a, AlertKind::Watch(WatchKind::Join)));

    // Quits and messages are off by default.
    wc.command("/tk_print core.a irc_quit,nick_alice <-- alice has quit (bye)");
    wc.command("/tk_print core.a notify_message,nick_alice alice hello");
    settle().await;
    assert_eq!(watch_alerts(&rec).len(), 1);

    core.set_prefs(Prefs { watch_quit: true, watch_message: true, ..prefs });
    wc.command("/tk_print core.a irc_quit,nick_bob <-- bob has quit (later)");
    wc.command("/tk_print core.b irc_quit,nick_bob <-- bob has quit (later)");
    wc.command("/tk_print core.b notify_message,nick_alice alice says hi");
    // A highlight alerts by itself, not twice.
    wc.command("/tk_print core.a notify_highlight,nick_alice alice me: ping");
    settle().await;
    let got = watch_alerts(&rec);
    let titles: Vec<&str> = got.iter().map(|a| a.title.as_str()).collect();
    assert_eq!(titles, ["alice joined a, b", "alice in b", "bob left IRC"], "{got:?}");
    assert_eq!(got[2].body, "bob has quit (later)");
    let line_alerts = rec.alerts.lock().unwrap().iter().filter(|a| a.kind == AlertKind::Line).count();
    assert_eq!(line_alerts, 1, "the highlight");
}

#[tokio::test(flavor = "multi_thread")]
async fn irc_setup_connects_joins_and_updates_without_duplicates() {
    use blether_lib::irc_setup::{IrcSetup, SignIn, setup_commands};
    let Some(ergo) = tk::TestErgo::start() else { return };
    let Some(wc) = tk::Builder::default().start() else { return };
    let (core, rec) = connected(&wc).await;
    let form = |nick: &str, sign_in: SignIn| IrcSetup {
        name: "testnet".into(),
        host: "127.0.0.1".into(),
        port: ergo.port,
        tls: false,
        nick: nick.into(),
        sign_in,
        channels: vec!["#setup".into()],
        autoconnect: false,
        logs: false,
    };
    let server = "irc.server.testnet";
    assert!(!core.has_buffer(server));
    core.run_commands("core.weechat", &setup_commands(&form("ada", SignIn::None), false).unwrap()).await.unwrap();
    // The welcome line in the server buffer, then the channel joined.
    let welcome = |rec: &Recorder| {
        let id = rec.events.lock().unwrap().iter().rev().find_map(|e| match delta(e) {
            Some(Delta::BufferOpened { buffer }) if buffer.meta.name == server => Some(buffer.meta.id),
            _ => None,
        });
        id.is_some_and(|id| {
            rec.events.lock().unwrap().iter().any(
                |e| matches!(delta(e), Some(Delta::LineAdded { buffer_id, line }) if *buffer_id == id && line.tags.iter().any(|t| t == "irc_001")),
            )
        })
    };
    let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
    while !welcome(&rec) {
        assert!(tokio::time::Instant::now() < deadline, "no welcome line; ergo log:\n{}", ergo.log());
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    rec.buffer_id("irc.testnet.#setup").await;
    assert!(core.has_buffer(server));

    // Again, with SASL and another nick: updated in place, the password only in secure data.
    let commands = setup_commands(&form("ada2", SignIn::Sasl { username: "ada".into(), password: "pa ss-word".into() }), true).unwrap();
    core.run_commands("core.weechat", &commands).await.unwrap();
    let conf = wc.dir().join("irc.conf");
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    loop {
        let text = std::fs::read_to_string(&conf).unwrap_or_default();
        if text.contains("testnet.nicks = \"ada2\"") {
            assert!(text.contains("testnet.sasl_password = \"${sec.data.blether_testnet_sasl}\""), "{text}");
            assert!(!text.contains("pa ss-word"), "clear password in irc.conf");
            assert_eq!(text.matches("testnet.addresses").count(), 1, "one network");
            break;
        }
        assert!(tokio::time::Instant::now() < deadline, "irc.conf not saved:\n{text}");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let servers = wc.get("/api/buffers").as_array().unwrap().iter().filter(|b| b["name"] == server).count();
    assert_eq!(servers, 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn many_buffers_sync_without_their_lines_until_shown() {
    let mut b = tk::Builder::default().script("lines.py").script("nicklist.py");
    for n in 1..=40 {
        b = b.command(format!("/buffer add b{n:02}"));
    }
    let Some(wc) = b.start() else { return };
    for n in 1..=40 {
        wc.command(&format!("/tk_print core.b{n:02} notify_message,nick_bob bob hello b{n:02}"));
    }
    wc.command("/tk_nick b40 add alice");
    wc.command("/tk_print core.b39 notify_highlight,nick_carol carol you there?");
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while !wc.get("/api/buffers/core.b39/lines?lines=-1").to_string().contains("you there") {
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(50));
    }

    let rec = Arc::new(Recorder::default());
    let core = Core::new(rec.clone(), Prefs::default());
    core.set_eager_names(vec!["core.b30".into()]);
    core.connect(&unix_profile(&wc), Credentials::new(tk::PASSWORD)).await.unwrap();
    rec.wait(|evs| evs.iter().any(|e| matches!(e, UiEvent::Status { status } if status.state == ConnState::Connected)).then_some(())).await;
    let Delta::Reset { buffers, .. } = core.snapshot() else { panic!() };
    let snap = |name: &str| buffers.iter().find(|b| b.meta.name == name).unwrap().clone();
    assert_eq!(buffers.iter().filter(|b| b.loaded).count(), blether_lib::core::EAGER_FIRST + 2, "first 25, the named one, the mention");
    assert!(snap("core.b24").loaded && !snap("core.b25").loaded, "core.weechat is number 1");
    assert!(snap("core.b30").loaded);
    assert!(snap("core.b39").loaded, "a highlight in the hotlist");
    assert_eq!(rec.mentions.lock().unwrap().len(), 1, "the mention made while away is seen");
    let b40 = snap("core.b40");
    assert!(!b40.loaded && b40.lines.is_empty());
    assert_eq!(b40.hotlist.counts, [0, 1, 0, 0], "counts come from WeeChat's hotlist");

    // Shown: its lines and nicklist arrive.
    core.set_view(Some(b40.meta.id), None, false).await;
    let loaded = rec
        .wait(|evs| {
            evs.iter().find_map(|e| match delta(e) {
                Some(Delta::BufferLoaded { buffer }) if buffer.meta.id == b40.meta.id => Some(buffer.clone()),
                _ => None,
            })
        })
        .await;
    assert!(loaded.loaded);
    assert_eq!(loaded.lines.last().unwrap().plain_text(), "hello b40");
    assert!(loaded.nicklist.nicks.iter().any(|n| n.name == "alice"));
    assert_eq!(loaded.hotlist.counts, [0, 1, 0, 0]);
    // load_more on a buffer not loaded loads it first.
    let b35 = snap("core.b35").meta.id;
    assert!(!core.load_more(b35).await.unwrap(), "one line: nothing older");
    let Delta::Reset { buffers, .. } = core.snapshot() else { panic!() };
    let b35 = buffers.iter().find(|b| b.meta.id == b35).unwrap();
    assert!(b35.loaded && b35.lines.len() == 1);
}

/// A Core keeping its history in `store`, connected to `wc`.
async fn connected_keeping(wc: &tk::TestWeechat, store: &Arc<blether_store::Store>) -> (Arc<Core>, Arc<Recorder>) {
    let rec = Arc::new(Recorder::default());
    let core = Core::new(rec.clone(), Prefs::default());
    core.set_history(Some(store.clone()));
    core.connect(&unix_profile(wc), Credentials::new(tk::PASSWORD)).await.unwrap();
    rec.wait(|evs| evs.iter().any(|e| matches!(e, UiEvent::Status { status } if status.state == ConnState::Connected)).then_some(())).await;
    (core, rec)
}

fn texts(core: &Core, id: BufferId) -> Vec<String> {
    let Delta::Reset { buffers, .. } = core.snapshot() else { panic!() };
    buffers.iter().find(|b| b.meta.id == id).map(|b| b.lines.iter().map(|l| l.plain_text()).collect()).unwrap_or_default()
}

#[tokio::test(flavor = "multi_thread")]
async fn history_keeps_lines_for_older_scrollback_search_and_offline_reading() {
    let Some(mut wc) = tk::Builder::default().script("lines.py").command("/buffer add h").start() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(blether_store::Store::open(&dir.path().join("history.db")).unwrap());
    let (core, rec) = connected_keeping(&wc, &store).await;
    let h = rec.buffer_id("core.h").await;
    for i in 0..5 {
        wc.command(&format!("/tk_print core.h notify_message,nick_bob bob old {i}"));
    }
    poll("old lines", || texts(&core, h).len() == 5).await;
    // WeeChat forgets them; the history does not.
    wc.input("core.h", "/buffer clear");
    poll("cleared", || texts(&core, h).is_empty()).await;
    wc.command("/tk_print core.h notify_message,nick_bob bob new 0");
    poll("new line", || texts(&core, h).len() == 1).await;
    store.flush().unwrap();
    assert_eq!(store.all("test", "core.h").unwrap().len(), 6);

    // Scrolling up: WeeChat has nothing older, the history has.
    assert!(core.load_more(h).await.unwrap(), "older lines in the history");
    assert!(!core.load_more(h).await.unwrap(), "all five");
    assert_eq!(texts(&core, h), ["old 0", "old 1", "old 2", "old 3", "old 4", "new 0"]);
    let Delta::Reset { buffers, .. } = core.snapshot() else { panic!() };
    let lines = &buffers.iter().find(|b| b.meta.id == h).unwrap().lines;
    assert!(lines.windows(2).all(|w| w[0].id < w[1].id) && lines[4].id < -1, "ids of their own, below WeeChat's");

    // Search finds what only the history holds.
    let q = SearchQuery { text: "old 3".into(), ..SearchQuery::default() };
    let r = core.search(vec![h], q).await.unwrap();
    assert_eq!(r.hits.len(), 1);
    assert_eq!(r.hits[0].hit.snippet, "old 3");

    // Offline: another start while WeeChat is down shows the buffers and their last lines.
    core.disconnect().await;
    drop(core);
    wc.kill();
    let rec = Arc::new(Recorder::default());
    let core = Core::new(rec.clone(), Prefs::default());
    core.set_history(Some(store.clone()));
    core.connect(&unix_profile(&wc), Credentials::new(tk::PASSWORD)).await.unwrap();
    rec.wait(|evs| evs.iter().any(|e| matches!(e, UiEvent::Status { status } if status.offline_history)).then_some(())).await;
    let h = rec.buffer_id("core.h").await;
    assert_eq!(texts(&core, h), ["old 0", "old 1", "old 2", "old 3", "old 4", "new 0"], "the last 300 stored");
    assert!(core.status().offline_history);
    assert!(!core.load_more(h).await.unwrap(), "nothing older, offline");

    // WeeChat back: its sync replaces the history.
    wc.restart();
    rec.wait(|evs| evs.iter().any(|e| matches!(e, UiEvent::Status { status } if status.state == ConnState::Connected)).then_some(())).await;
    assert!(!core.status().offline_history);
}

/// The page knows WeeChat's lines to the millisecond: stored lines older than the oldest
/// one shown but within its millisecond are found too, and the pages after go on by the
/// stored lines' own dates and ids. History turned off, older lines come from WeeChat again.
#[tokio::test(flavor = "multi_thread")]
async fn history_pages_keep_the_lines_sharing_a_millisecond() {
    let Some(wc) = tk::Builder::default().script("lines.py").command("/buffer add ms").start() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(blether_store::Store::open(&dir.path().join("history.db")).unwrap());
    let (core, rec) = connected_keeping(&wc, &store).await;
    let b = rec.buffer_id("core.ms").await;
    wc.command("/tk_print core.ms notify_message,nick_bob bob shown");
    poll("shown", || texts(&core, b).len() == 1).await;
    store.flush().unwrap();
    let shown = store.all("test", "core.ms").unwrap().pop().unwrap();
    // A burst WeeChat no longer holds: the same date, lower ids; and an older line.
    let older = |id: i64, text: &str, date| weechat_api::Line {
        id,
        date,
        date_printed: date,
        message: text.into(),
        tags: vec!["notify_message".into()],
        displayed: true,
        ..Default::default()
    };
    store.write_lines(
        "test",
        "core.ms",
        &[
            older(shown.id - 3, "before", shown.date - chrono::Duration::seconds(1)),
            older(shown.id - 2, "burst 1", shown.date),
            older(shown.id - 1, "burst 2", shown.date),
        ],
    );
    store.flush().unwrap();

    assert!(core.load_more(b).await.unwrap(), "older lines in the history");
    // One page of three: and none older.
    assert!(!core.load_more(b).await.unwrap());
    assert_eq!(texts(&core, b), ["before", "burst 1", "burst 2", "shown"]);

    core.set_history(None);
    assert_eq!(core.load_more(b).await, Ok(false), "WeeChat's, not the history's that is off");
}

#[tokio::test(flavor = "multi_thread")]
async fn reconnecting_fills_the_gap_since_the_last_visit() {
    let Some(wc) = tk::Builder::default().script("lines.py").command("/buffer add g").start() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(blether_store::Store::open(&dir.path().join("history.db")).unwrap());
    let (core, rec) = connected_keeping(&wc, &store).await;
    let g = rec.buffer_id("core.g").await;
    wc.command("/tk_print core.g notify_message,nick_bob bob before leaving");
    poll("seen", || texts(&core, g).len() == 1).await;
    core.disconnect().await;

    // 700 lines while away: more than the 300 of a sync.
    wc.input("core.g", "/repeat 700 /print -buffer core.g away ${repeat_index}");
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while wc.get("/api/buffers/core.g/lines?lines=-100000").as_array().unwrap().len() < 701 {
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(50));
    }
    let rec2 = Arc::new(Recorder::default());
    let core = {
        let core2 = Core::new(rec2.clone(), Prefs::default());
        core2.set_history(Some(store.clone()));
        core2.connect(&unix_profile(&wc), Credentials::new(tk::PASSWORD)).await.unwrap();
        core2
    };
    let g = rec2.buffer_id("core.g").await;
    let away = rec2
        .wait(|evs| {
            evs.iter().find_map(|e| match delta(e) {
                Some(Delta::BufferAway { buffer_id, away }) if *buffer_id == g => Some(*away),
                _ => None,
            })
        })
        .await;
    assert!(away.complete, "WeeChat still held every line since");
    let t = texts(&core, g);
    assert!(t.len() >= 701, "{} lines", t.len());
    assert!(t.contains(&"before leaving".to_owned()) && t.last().unwrap() == "away 700");
    let lines = {
        let Delta::Reset { buffers, .. } = core.snapshot() else { panic!() };
        buffers.into_iter().find(|b| b.meta.id == g).unwrap()
    };
    assert_eq!(lines.away, Some(away));
    let first_away = lines.lines.iter().find(|l| l.plain_text() == "away 1").unwrap();
    assert!(first_away.date > away.after);
    drop(rec);
}

#[tokio::test(flavor = "multi_thread")]
async fn history_turned_on_after_the_sync_knows_every_buffer() {
    let Some(wc) = tk::Builder::default().script("lines.py").command("/buffer add late").start() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(blether_store::Store::open(&dir.path().join("history.db")).unwrap());
    let (core, rec) = connected(&wc).await;
    let late = rec.buffer_id("core.late").await;
    core.set_history(Some(store.clone()));
    wc.command("/tk_print core.late notify_message,nick_bob bob kept");
    poll("line", || texts(&core, late).len() == 1).await;
    store.flush().unwrap();
    let names: Vec<String> = store.buffers("test").unwrap().into_iter().map(|b| b.meta.name).collect();
    assert!(names.contains(&"core.late".to_owned()) && names.contains(&"core.weechat".to_owned()), "{names:?}");
    assert_eq!(store.all("test", "core.late").unwrap().len(), 1);
}

/// G23: a remote profile with a proxy connects through it; one that cannot be read is a
/// setup problem, not a silent direct connection.
#[tokio::test(flavor = "multi_thread")]
async fn remote_profiles_connect_through_their_proxy() {
    let Some(wc) = tk::start() else { return };
    let Some(socks) = tk::TestSocks::start() else { return };
    let rec = Arc::new(Recorder::default());
    let core = Core::new(rec.clone(), Prefs::default());
    let remote =
        |proxy: &str| Profile { target: Target::Remote { url: wc.url(), pinned_cert: None, proxy: Some(proxy.into()) }, ..unix_profile(&wc) };
    core.connect(&remote(&socks.url("socks5h")), Credentials::new(tk::PASSWORD)).await.unwrap();
    rec.wait(|evs| statuses(evs).any(|s| s.state == ConnState::Connected).then_some(())).await;
    core.disconnect().await;

    let err = core.connect(&remote("socks4://127.0.0.1:1080"), Credentials::new(tk::PASSWORD)).await.unwrap_err();
    assert!(err.contains("socks5h://"), "{err}");
    let status = core.status();
    assert_eq!(status.state, ConnState::Failed);
    assert!(matches!(status.problem, Some(Problem::Setup { .. })));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_query_alerts_for_its_message_not_its_backlog() {
    let Some(wc) = tk::Builder::default().script("lines.py").command("/buffer add seen").start() else {
        return;
    };
    let (core, rec) = connected(&wc).await;
    let seen = rec.buffer_id("core.seen").await;
    core.set_view(Some(seen), None, false).await;

    // As a query from someone: the buffer opens, the logger replays the last lines (tagged
    // notify_none), then the message comes.
    wc.command("/buffer add fresh");
    wc.command("/command -buffer core.fresh * /buffer set localvar_set_type private");
    for n in 1..=3 {
        wc.command(&format!("/tk_print core.fresh no_highlight,notify_none,logger_backlog,nick_c c old line {n}"));
    }
    wc.command("/tk_print core.fresh notify_private,nick_c c hello from a new query");
    let fresh = rec.buffer_id("core.fresh").await;
    poll("the message's notification", || rec.notifications.lock().unwrap().iter().any(|n| n.2 == fresh)).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let notes: Vec<_> = rec.notifications.lock().unwrap().iter().filter(|n| n.2 == fresh).map(|n| n.1.clone()).collect();
    assert_eq!(notes, ["hello from a new query"], "the backlog alerted");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_irc_query_from_someone_new_alerts() {
    let Some(ergo) = tk::TestErgo::start() else { return };
    let server = |nick: &str| format!("/server add e 127.0.0.1/{} -notls -nicks={nick} -username={nick}", ergo.port);
    let Some(wc) = tk::Builder::default().command(server("ada")).command("/connect e").start() else { return };
    let Some(bob) = tk::Builder::default().command(server("bob")).command("/connect e").start() else { return };
    let (core, rec) = connected(&wc).await;
    let srv = rec.buffer_id("irc.server.e").await;
    core.set_view(Some(srv), None, false).await;
    tokio::time::sleep(Duration::from_secs(2)).await;

    bob.command("/msg -server e ada hello from bob");
    poll("bob's query notified", || rec.notifications.lock().unwrap().iter().any(|n| n.1 == "hello from bob")).await;
}

/// The values `/secure` shows (alt-v in WeeChat) are decrypted secrets: they never reach the
/// local history, nor does any other free buffer's content (fset, /list, /script).
#[tokio::test(flavor = "multi_thread")]
async fn secured_data_values_never_reach_the_history() {
    let Some(wc) = tk::Builder::default().command("/secure set tk_secret s3cr3t-value").start() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(blether_store::Store::open(&dir.path().join("history.db")).unwrap());
    let (core, rec) = connected_keeping(&wc, &store).await;
    wc.command("/secure");
    let sec = rec.buffer_id("core.secured_data").await;
    wc.input("core.secured_data", "/secure toggle_values");
    poll("values shown", || texts(&core, sec).iter().any(|t| t.contains("s3cr3t-value"))).await;
    store.flush().unwrap();
    assert!(store.all("test", "core.secured_data").unwrap().is_empty(), "free buffers are not kept");
    let text = std::fs::read(dir.path().join("history.db")).unwrap();
    assert!(!text.windows(12).any(|w| w == b"s3cr3t-value"), "the secret is nowhere in the database");
}

/// Lines WeeChat's logger skips (`no_log`) are not kept in the local history either.
#[tokio::test(flavor = "multi_thread")]
async fn no_log_lines_are_not_kept_in_the_history() {
    let Some(wc) = tk::Builder::default().command("/buffer add nl").start() else { return };
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(blether_store::Store::open(&dir.path().join("history.db")).unwrap());
    let (core, rec) = connected_keeping(&wc, &store).await;
    let nl = rec.buffer_id("core.nl").await;
    wc.command("/print -buffer core.nl -tags no_log not kept");
    wc.command("/print -buffer core.nl kept");
    poll("both lines", || texts(&core, nl).len() == 2).await;
    store.flush().unwrap();
    let stored: Vec<String> = store.all("test", "core.nl").unwrap().iter().map(|l| l.message.clone()).collect();
    assert_eq!(stored, ["kept"]);
}

/// Clearing a free buffer's line (printing nothing at its `y`) sends no event: Blether fetches
/// the buffer again after its next lines, and when it is shown.
#[tokio::test(flavor = "multi_thread")]
async fn free_buffer_lines_cleared_in_weechat_are_cleared_here() {
    let Some(wc) = tk::Builder::default().command("/print -newbuffer fc -free -y 0 zero").start() else { return };
    wc.command("/print -buffer core.fc -y 1 one");
    wc.command("/print -buffer core.fc -y 2 two");
    let (core, rec) = connected(&wc).await;
    let fc = rec.buffer_id("core.fc").await;
    poll("three lines", || texts(&core, fc) == ["zero", "one", "two"]).await;

    // Cleared, then a redraw of another row.
    wc.command("/print -buffer core.fc -y 0");
    wc.command("/print -buffer core.fc -y 1 one again");
    poll("cleared with the redraw", || texts(&core, fc) == ["", "one again", "two"]).await;

    // Cleared alone (the last line is freed): seen when the buffer is shown.
    wc.command("/print -buffer core.fc -y 2");
    tokio::time::sleep(Duration::from_millis(300)).await;
    core.set_view(Some(fc), None, true).await;
    poll("cleared when shown", || texts(&core, fc) == ["", "one again"]).await;
}

/// WeeChat lowers the numbers of the buffers after one that closes, without an event:
/// Blether's numbers follow.
#[tokio::test(flavor = "multi_thread")]
async fn buffer_numbers_follow_weechat_after_a_close() {
    let Some(wc) = tk::Builder::default().command("/buffer add na").command("/buffer add nb").command("/buffer add nc").start() else {
        return;
    };
    let (core, rec) = connected(&wc).await;
    let nc = rec.buffer_id("core.nc").await;
    let number = |id| {
        let Delta::Reset { buffers, .. } = core.snapshot() else { unreachable!() };
        buffers.iter().find(|b| b.meta.id == id).map(|b| b.meta.number)
    };
    assert_eq!(number(nc), Some(4));
    wc.input("core.nb", "/buffer close");
    poll("nc renumbered", || number(nc) == Some(3)).await;
}
