//! The app core (session → model → UI events, notifications, read state) against a real
//! weechat-headless, without a window.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use blether_lib::core::{ConnState, Core, Problem, Shell, UiEvent};
use blether_lib::settings::{Prefs, Profile, Target};
use weechat_api::{BufferId, Credentials};
use weechat_model::{Delta, Hotlist};
use weechat_testkit as tk;

#[derive(Default)]
struct Recorder {
    events: Mutex<Vec<UiEvent>>,
    notifications: Mutex<Vec<(String, String, BufferId)>>,
    unread: Mutex<Option<Hotlist>>,
}

impl Shell for Recorder {
    fn emit(&self, event: UiEvent) {
        self.events.lock().unwrap().push(event);
    }
    fn notify(&self, title: &str, body: &str, buffer_id: BufferId) {
        self.notifications.lock().unwrap().push((title.into(), body.into(), buffer_id));
    }
    fn unread_changed(&self, total: Hotlist) {
        *self.unread.lock().unwrap() = Some(total);
    }
}

impl Recorder {
    async fn wait<T>(&self, mut f: impl FnMut(&[UiEvent]) -> Option<T>) -> T {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(v) = f(&self.events.lock().unwrap()) {
                return v;
            }
            assert!(tokio::time::Instant::now() < deadline, "timed out; events: {:#?}", self.events.lock().unwrap().len());
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
    async fn buffer_id(&self, name: &str) -> BufferId {
        let name = name.to_owned();
        self.wait(move |evs| {
            evs.iter().rev().find_map(|e| match e {
                UiEvent::Delta { delta: Delta::BufferOpened { buffer } } if buffer.meta.name == name => Some(buffer.meta.id),
                UiEvent::Delta { delta: Delta::Reset { buffers, .. } } => {
                    buffers.iter().find(|b| b.meta.name == name).map(|b| b.meta.id)
                }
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
    }
}

async fn connected(wc: &tk::TestWeechat) -> (Arc<Core>, Arc<Recorder>) {
    let rec = Arc::new(Recorder::default());
    let core = Core::new(rec.clone(), Prefs::default());
    core.connect(&unix_profile(wc), Credentials::new(tk::PASSWORD)).await.unwrap();
    rec.wait(|evs| evs.iter().any(|e| matches!(e, UiEvent::Status { status } if status.state == ConnState::Connected)).then_some(()))
        .await;
    (core, rec)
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
            evs.iter().find_map(|e| match e {
                UiEvent::Delta { delta: Delta::LineAdded { buffer_id, line } } if *buffer_id == id => Some(line.clone()),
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

#[tokio::test(flavor = "multi_thread")]
async fn notifications_and_read_state_follow_the_view() {
    let Some(wc) = tk::Builder::default().script("lines.py").command("/buffer add seen").command("/buffer add other").start()
    else {
        return;
    };
    let (core, rec) = connected(&wc).await;
    let seen = rec.buffer_id("core.seen").await;
    let other = rec.buffer_id("core.other").await;
    core.set_view(Some(seen), true).await;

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

    // Reconciled with WeeChat: viewed buffer has no unread, the other one has.
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let hot = wc.get("/api/hotlist");
    let ids: Vec<i64> = hot.as_array().unwrap().iter().map(|h| h["buffer_id"].as_f64().unwrap() as i64).collect();
    assert!(!ids.contains(&seen), "viewed buffer must be removed from WeeChat's hotlist: {hot}");
    assert!(ids.contains(&other));
    let unread = rec.unread.lock().unwrap().expect("unread total reported");
    assert_eq!(unread.counts[1..], [1, 1, 1], "message/private/highlight in `other` (self msg excluded)");

    // Switching to `other` marks it read on WeeChat too.
    core.set_view(Some(other), true).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let hot = wc.get("/api/hotlist");
    assert!(hot.as_array().unwrap().iter().all(|h| h["buffer_id"].as_f64().unwrap() as i64 != other), "{hot}");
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
        id: format!("ssh-test-{}", std::process::id()),
        name: "ssh".into(),
        target: Target::Ssh {
            destination: sshd.destination(),
            port: Some(sshd.port),
            remote_socket: Some(wc.socket.display().to_string()),
            remote_port: None,
            options: sshd.client_options(),
        },
        has_totp_secret: false,
    };
    core.connect(&profile, Credentials::new(tk::PASSWORD)).await.unwrap();
    let connected_count = |evs: &[UiEvent]| {
        evs.iter().filter(|e| matches!(e, UiEvent::Status { status } if status.state == ConnState::Connected)).count()
    };
    rec.wait(|evs| (connected_count(evs) >= 1).then_some(())).await;
    let _ = rec.buffer_id("core.weechat").await;

    assert!(sshd.drop_connections() > 0);
    rec.wait(|evs| {
        evs.iter().any(|e| matches!(e, UiEvent::Status { status } if status.state == ConnState::Reconnecting)).then_some(())
    })
    .await;
    // Supervisor reopens the tunnel, session reconnects and resyncs.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(30);
    while connected_count(&rec.events.lock().unwrap()) < 2 {
        assert!(tokio::time::Instant::now() < deadline, "did not reconnect; statuses: {:#?}\nsshd log:\n{}", rec.events.lock().unwrap().iter().filter_map(|e| match e { UiEvent::Status { status } => Some(format!("{:?} {:?}", status.state, status.message)), _ => None }).collect::<Vec<_>>(), sshd.log());
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let resets = rec.events.lock().unwrap().iter().filter(|e| matches!(e, UiEvent::Delta { delta: Delta::Reset { .. } })).count();
    assert!(resets >= 2, "expected a resync after reconnect");
    assert_eq!(sshd.log().matches("Accepted publickey").count(), 2, "{}", sshd.log());
    core.disconnect().await;
}
