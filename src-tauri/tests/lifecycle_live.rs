//! A connection's lifecycle against real weechat-headless and ssh: a connection closed while it
//! was set up never connects, a disconnect ends an attempt at once wherever it is, a stale
//! attempt's teardown leaves a newer connection alone, and views switched quickly tell WeeChat
//! only the last one.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use blether_lib::connections::{Connections, Hub};
use blether_lib::core::{Alert, ConnState, Core, Problem, Shell, Status, UiEvent};
use blether_lib::settings::{Prefs, Profile, Target};
use weechat_api::{BufferId, Credentials};
use weechat_model::{Delta, Hotlist};
use weechat_testkit as tk;

#[derive(Default)]
struct Quiet {
    statuses: Mutex<Vec<Status>>,
}

impl Shell for Quiet {
    fn emit(&self, event: UiEvent) {
        if let UiEvent::Status { status } = event {
            self.statuses.lock().unwrap().push(status);
        }
    }
    fn alert(&self, _alert: Alert) {}
    fn unread_changed(&self, _total: Hotlist) {}
}

impl Hub for Quiet {
    fn send(&self, _profile_id: Option<&str>, event: UiEvent) {
        self.emit(event);
    }
    fn alert(&self, _alert: Alert) {}
    fn unread_changed(&self, _total: Hotlist) {}
}

fn profile(id: &str, target: Target) -> Profile {
    Profile {
        id: id.into(),
        name: id.into(),
        target,
        has_totp_secret: false,
        remember_password: true,
        has_ssh_secret: false,
        has_secure_passphrase: false,
        onboarded: false,
        history: false,
    }
}

fn unix(wc: &tk::TestWeechat) -> Target {
    Target::Unix { path: wc.socket.display().to_string() }
}

async fn until(what: &str, mut f: impl FnMut() -> bool) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(15);
    while !f() {
        assert!(tokio::time::Instant::now() < deadline, "timed out waiting for {what}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

async fn connected(wc: &tk::TestWeechat) -> Arc<Core> {
    let core = Core::new(Arc::new(Quiet::default()), Prefs::default());
    core.connect(&profile("p", unix(wc)), Credentials::new(tk::PASSWORD)).await.unwrap();
    until("connected", || core.status().state == ConnState::Connected).await;
    core
}

/// A buffer's id, by full name, once the model has it.
async fn buffer_id(core: &Core, name: &str) -> BufferId {
    let mut found = None;
    until(name, || {
        let Delta::Reset { buffers, .. } = core.snapshot() else { return false };
        found = buffers.iter().find(|b| b.meta.name == name).map(|b| b.meta.id);
        found.is_some()
    })
    .await;
    found.unwrap()
}

/// (a) A connection closed while it was still being set up (its password read from the
/// keyring, say) is gone for good: connecting it afterwards does nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_connection_closed_while_it_was_set_up_never_connects() {
    let Some(wc) = tk::start() else { return };
    let conns = Connections::new(Arc::new(Quiet::default()), Prefs::default());
    let core = conns.open("a");
    conns.close("a").await;
    assert!(core.connect(&profile("a", unix(&wc)), Credentials::new(tk::PASSWORD)).await.is_err(), "a closed connection connected");
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(conns.ids().is_empty());
    assert_ne!(core.status().state, ConnState::Connected);
    assert!(core.holds_no_connection(), "{:?}", core.status());
}

/// A connect asked for while the same connection is still closing (a disconnect, then Save
/// and connect at once) waits for the close and connects a new core, not the one closed.
#[tokio::test(flavor = "multi_thread")]
async fn a_connect_while_the_connection_closes_connects_anew() {
    let Some(wc) = tk::start() else { return };
    let conns = Connections::new(Arc::new(Quiet::default()), Prefs::default());
    let first = conns.open("a");
    first.connect(&profile("a", unix(&wc)), Credentials::new(tk::PASSWORD)).await.unwrap();
    until("connected", || first.status().state == ConnState::Connected).await;
    // A close under way (its teardown waiting on WeeChat): the connect waits for its end.
    let closing = conns.closing("a");
    let opened = std::sync::atomic::AtomicBool::new(false);
    let (core, ()) = tokio::join!(
        async {
            let core = conns.open_when_closed("a").await;
            opened.store(true, std::sync::atomic::Ordering::SeqCst);
            core
        },
        async {
            tokio::time::sleep(Duration::from_millis(300)).await;
            assert!(!opened.load(std::sync::atomic::Ordering::SeqCst), "a core was given while the connection was closing");
            conns.close("a").await;
            drop(closing);
        },
    );
    assert!(!Arc::ptr_eq(&core, &first), "the core being closed was given to the connect");
    core.connect(&profile("a", unix(&wc)), Credentials::new(tk::PASSWORD)).await.unwrap();
    until("connected again", || core.status().state == ConnState::Connected).await;
}

/// (b) A disconnect while ssh is still opening the tunnel (the server never answers) ends the
/// attempt at once: idle, with nothing kept.
#[tokio::test(flavor = "multi_thread")]
async fn a_disconnect_while_the_tunnel_opens_ends_the_attempt_at_once() {
    if !tk::require("ssh", tk::which("ssh").is_some()) {
        return;
    }
    // Accepts, and never says a word: ssh waits for its banner.
    let silent = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = silent.local_addr().unwrap().port();
    let target = Target::Ssh {
        destination: "nobody@127.0.0.1".into(),
        port: Some(port),
        remote_socket: Some("/nowhere/relay.sock".into()),
        remote_port: None,
        options: vec!["ConnectTimeout=60".into(), "BatchMode=yes".into()],
        host_key: None,
        public_key: None,
    };
    let core = Core::new(Arc::new(Quiet::default()), Prefs::default());
    let attempt = tokio::spawn({
        let core = core.clone();
        let p = profile("ssh", target);
        async move { core.connect(&p, Credentials::new(tk::PASSWORD)).await }
    });
    until("connecting", || core.status().state == ConnState::Connecting).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    core.disconnect().await;
    let ended = tokio::time::timeout(Duration::from_secs(3), attempt).await.expect("the attempt went on after the disconnect").unwrap();
    assert!(ended.is_err());
    assert_eq!(core.status(), Status::default());
    assert!(core.holds_no_connection());
    drop(silent);
}

/// (c) The teardown of an attempt a newer connect replaced (its SSH sign-in given up, say)
/// leaves the newer connection alone; the current attempt's ends it.
#[tokio::test(flavor = "multi_thread")]
async fn a_stale_attempts_teardown_leaves_the_newer_connection_alone() {
    let Some(wc) = tk::start() else { return };
    let core = connected(&wc).await;
    let first = core.attempt();
    core.connect(&profile("p", unix(&wc)), Credentials::new(tk::PASSWORD)).await.unwrap();
    until("connected again", || core.status().state == ConnState::Connected).await;
    let problem = || Problem::Setup { message: "given up".into() };
    core.give_up(first, "p", problem()).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(core.status().state, ConnState::Connected, "a stale attempt ended the newer connection");
    core.give_up(core.attempt(), "p", problem()).await;
    assert_eq!(core.status().state, ConnState::Failed);
    assert!(core.run_commands("core.weechat", &["/print x".into()]).await.is_err(), "still connected");
}

/// (d) Switching to a buffer still loading, and straight back, tells WeeChat nothing about the
/// buffer left behind: it is neither marked read there nor its read marker moved after the
/// buffer shown again was read.
#[tokio::test(flavor = "multi_thread")]
async fn a_view_switched_away_and_back_tells_weechat_only_the_last() {
    // Past the buffers whose lines come with the sync: `far` loads when shown, and slowly.
    let mut builder = tk::Builder::default().script("lines.py");
    for i in 0..30 {
        builder = builder.command(format!("/buffer add b{i}"));
    }
    let Some(wc) = builder.command("/buffer add far").start() else { return };
    let long = "x".repeat(4000);
    for i in 0..300 {
        wc.command(&format!("/print -buffer core.far line {i} {long}"));
    }
    wc.command("/tk_print core.far notify_message,nick_a a unread here");
    let core = connected(&wc).await;
    let home = buffer_id(&core, "core.weechat").await;
    let far = buffer_id(&core, "core.far").await;
    let in_hotlist = |id: BufferId| {
        wc.get("/api/hotlist").as_array().unwrap().iter().any(|h| h["buffer_id"].as_f64().unwrap() as i64 == id)
    };
    until("far in WeeChat's hotlist", || in_hotlist(far)).await;
    core.set_view(Some(home), None, true).await;
    let home_marker = wc.get("/api/buffers/core.weechat")["last_read_line_id"].clone();

    tokio::join!(core.set_view(Some(far), None, true), core.set_view(Some(home), None, true));
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(in_hotlist(far), "the buffer left while it loaded was marked read in WeeChat");
    assert_eq!(wc.get("/api/buffers/core.weechat")["last_read_line_id"], home_marker, "the buffer shown again had its read marker moved");
}
