//! Integration tests against a real `weechat-headless` (skipped if it is not installed).

use std::time::Duration;

use tokio::sync::mpsc::Receiver;
use weechat_api::auth::{AuthParams, Totp};
use weechat_api::connection::Incoming;
use weechat_api::event::BufferChange;
use weechat_api::session::{FatalError, SessionUpdate};
use weechat_api::*;
use weechat_testkit as tk;

async fn connect(ep: &Endpoint, creds: &Credentials, offer: &[HashAlgo]) -> Result<(Connection, Receiver<Incoming>)> {
    let params = http::handshake(ep, offer).await?;
    Connection::connect(ep, &params, creds).await
}

fn creds() -> Credentials {
    Credentials::new(tk::PASSWORD)
}

/// Wait for the first event matching `pred`, failing after 5 s.
async fn wait_event(rx: &mut Receiver<Incoming>, mut pred: impl FnMut(&Event) -> bool) -> Event {
    let fut = async {
        loop {
            match rx.recv().await {
                Some(Incoming::Event(e)) if pred(&e) => return e,
                Some(Incoming::Event(_)) => continue,
                other => panic!("connection ended while waiting: {other:?}"),
            }
        }
    };
    tokio::time::timeout(Duration::from_secs(5), fut).await.expect("timed out waiting for event")
}

#[tokio::test(flavor = "multi_thread")]
async fn handshake_reports_negotiated_algo() {
    let Some(wc) = tk::start() else { return };
    let ep = Endpoint::parse(&wc.url()).unwrap();
    let p = http::handshake(&ep, &HashAlgo::ALL).await.unwrap();
    assert_eq!(p, AuthParams { algo: HashAlgo::Pbkdf2Sha512, iterations: 1000, totp_required: false });
    let p = http::handshake(&ep, &[HashAlgo::Sha256]).await.unwrap();
    assert_eq!(p.algo, HashAlgo::Sha256);
}

#[tokio::test(flavor = "multi_thread")]
async fn every_hash_algo_authenticates_over_tcp_and_unix() {
    let Some(wc) = tk::start() else { return };
    let tcp = Endpoint::parse(&wc.url()).unwrap();
    let unix = Endpoint::Unix { path: wc.socket.clone() };
    for ep in [&tcp, &unix] {
        for algo in HashAlgo::ALL {
            let (conn, _rx) = connect(ep, &creds(), &[algo]).await.unwrap_or_else(|e| panic!("{algo} over {ep}: {e}"));
            let v = conn.version().await.unwrap();
            assert!(v.relay_api_version_number >= MIN_RELAY_API_VERSION, "{v:?}");
            assert!(v.weechat_version.starts_with('4') || v.weechat_version_number >= 0x04000000);
            conn.close();
        }
    }
}

/// A connection closed, or dropped without `close` (an attempt that failed or was cancelled
/// during its sync), must leave the relay at once: WeeChat counts every open socket against
/// `relay.network.max_clients`, a socket left open keeps receiving the synced events, and
/// WeeChat does not answer a close frame by closing its side.
#[tokio::test(flavor = "multi_thread")]
async fn a_closed_or_dropped_connection_leaves_the_relay() {
    let Some(wc) = tk::Builder::default().command("/set relay.network.max_clients 1").start() else { return };
    let ep = Endpoint::parse(&wc.url()).unwrap();

    // The relay's only client slot must come free soon after.
    let take_the_slot = || async {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
        loop {
            match connect(&ep, &creds(), &HashAlgo::ALL).await {
                Ok(c) => return c,
                Err(_) if tokio::time::Instant::now() < deadline => tokio::time::sleep(Duration::from_millis(50)).await,
                Err(e) => panic!("the previous connection still holds the relay's only slot: {e}"),
            }
        }
    };

    let (conn, rx) = take_the_slot().await;
    conn.sync(-10, Colors::Weechat, None).await.unwrap();
    drop((conn, rx));

    let (conn, _rx) = take_the_slot().await;
    conn.sync(-10, Colors::Weechat, None).await.unwrap();
    conn.close();

    let (conn, _rx) = take_the_slot().await;
    conn.version().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn wrong_password_is_auth_error() {
    let Some(wc) = tk::start() else { return };
    let ep = Endpoint::parse(&wc.url()).unwrap();
    for algo in [HashAlgo::Plain, HashAlgo::Sha512, HashAlgo::Pbkdf2Sha256] {
        let err = connect(&ep, &Credentials::new("nope"), &[algo]).await.err().expect("must fail");
        assert!(matches!(err, Error::Auth(ref m) if m.contains("Invalid password")), "{algo}: {err:?}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn tls_requires_pinning_for_self_signed_cert() {
    let Some(wc) = tk::Builder::default().tls().start() else { return };
    let ep = Endpoint::parse(&wc.tls_url().unwrap()).unwrap();
    let err = connect(&ep, &creds(), &HashAlgo::ALL).await.err().expect("self-signed must be rejected");
    let Error::UntrustedCertificate { fingerprint_sha256, pinned, reason } = err else { panic!("{err:?}") };
    assert_eq!(fingerprint_sha256.len(), 64);
    assert_eq!((pinned, reason), (None, CertProblem::Untrusted));

    let Endpoint::Tcp { host, port, .. } = ep else { unreachable!() };
    let pinned = Endpoint::tcp(host, port, Some(TlsConfig { pinned_sha256: Some(fingerprint_sha256.clone()) }));
    let (conn, _rx) = connect(&pinned, &creds(), &[HashAlgo::Plain]).await.unwrap();
    conn.version().await.unwrap();

    let Endpoint::Tcp { host, port, .. } = pinned else { unreachable!() };
    let wrong = Endpoint::tcp(host, port, Some(TlsConfig { pinned_sha256: Some("00".repeat(32)) }));
    // A changed certificate names the one trusted before.
    let err = connect(&wrong, &creds(), &HashAlgo::ALL).await.err().expect("a wrong pin must be refused");
    let Error::UntrustedCertificate { fingerprint_sha256: seen, pinned, .. } = err else { panic!("{err:?}") };
    assert_eq!((seen, pinned), (fingerprint_sha256, Some("00".repeat(32))));
}

#[tokio::test(flavor = "multi_thread")]
async fn totp_secret_generates_valid_codes() {
    const SECRET: &str = "JBSWY3DPEHPK3PXP";
    let Some(wc) = tk::Builder::default().totp_secret(SECRET).start() else { return };
    let ep = Endpoint::parse(&wc.url()).unwrap();
    let params = http::handshake(&ep, &HashAlgo::ALL).await.unwrap();
    assert!(params.totp_required);

    assert!(matches!(Connection::connect(&ep, &params, &creds()).await, Err(Error::TotpRequired)));

    let bad = Credentials { password: tk::PASSWORD.into(), totp: Totp::Code("000000".into()) };
    let err = Connection::connect(&ep, &params, &bad).await.err().unwrap();
    // A fixed code is almost surely invalid (1-in-a-million collision aside).
    assert!(matches!(err, Error::TotpInvalid), "{err:?}");
    // WeeChat checks the code first: a wrong password with a valid code is a plain auth error.
    let wrong_pw = Credentials { password: "nope".into(), totp: Totp::Secret(SECRET.into()) };
    let err = Connection::connect(&ep, &params, &wrong_pw).await.err().unwrap();
    assert!(matches!(err, Error::Auth(_)), "{err:?}");

    let good = Credentials { password: tk::PASSWORD.into(), totp: Totp::Secret(SECRET.into()) };
    let (conn, _rx) = Connection::connect(&ep, &params, &good).await.unwrap();
    conn.version().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn initial_sync_then_buffer_lifecycle_events() {
    let Some(wc) = tk::Builder::default().script("lines.py").start() else { return };
    let ep = Endpoint::parse(&wc.url()).unwrap();
    let (conn, mut rx) = connect(&ep, &creds(), &HashAlgo::ALL).await.unwrap();
    let buffers = conn.initial_sync(-10, Colors::Weechat).await.unwrap();
    assert!(buffers.iter().any(|b| b.name == "core.weechat" && b.number == 1));
    assert!(buffers.iter().all(|b| b.lines.is_some() && b.nicklist_root.is_some()));

    wc.command("/buffer add tk1");
    let Event::BufferOpened(b) = wait_event(&mut rx, |e| matches!(e, Event::BufferOpened(_))).await else { unreachable!() };
    assert_eq!(b.name, "core.tk1");
    assert_eq!(b.local_var("type"), Some("user"));
    let id = b.id;

    wc.command("/tk_print core.tk1 notify_message,nick_bob,irc_privmsg bob hello \\x02world");
    let Event::LineAdded { buffer_id, line } = wait_event(&mut rx, |e| matches!(e, Event::LineAdded { .. })).await else {
        unreachable!()
    };
    assert_eq!(buffer_id, id);
    assert_eq!(line.prefix, "bob");
    assert_eq!(line.message, "hello \u{2}world");
    assert_eq!(line.notify_level, 1);
    assert_eq!(line.nick(), Some("bob"));
    assert_eq!(line.y, -1);

    wc.input("core.tk1", "/buffer set title Hello title");
    let ev = wait_event(&mut rx, |e| matches!(e, Event::BufferChanged { change: BufferChange::TitleChanged, .. })).await;
    let Event::BufferChanged { buffer, .. } = ev else { unreachable!() };
    assert_eq!(buffer.title, "Hello title");

    wc.input("core.tk1", "/buffer set modes +nt");
    let ev = wait_event(&mut rx, |e| matches!(e, Event::BufferChanged { change: BufferChange::ModesChanged, .. })).await;
    let Event::BufferChanged { buffer, .. } = ev else { unreachable!() };
    assert_eq!(buffer.modes, "+nt");

    wc.input("core.tk1", "/buffer set localvar_set_server testnet");
    let ev = wait_event(&mut rx, |e| matches!(e, Event::BufferChanged { change: BufferChange::LocalvarAdded, .. })).await;
    let Event::BufferChanged { buffer, .. } = ev else { unreachable!() };
    assert_eq!(buffer.server(), Some("testnet"));

    wc.input("core.tk1", "/buffer clear");
    wait_event(&mut rx, |e| matches!(e, Event::BufferChanged { change: BufferChange::Cleared, .. })).await;

    wc.input("core.tk1", "/buffer hide");
    wait_event(&mut rx, |e| matches!(e, Event::BufferChanged { change: BufferChange::Hidden, .. })).await;

    wc.input("core.tk1", "/buffer close");
    wait_event(&mut rx, |e| matches!(e, Event::BufferClosing(b) if b.id == id)).await;
    wait_event(&mut rx, |e| matches!(e, Event::BufferClosed { buffer_id } if *buffer_id == id)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn buffer_move_merge_and_unmerge_events() {
    let Some(wc) = tk::start() else { return };
    let ep = Endpoint::parse(&wc.url()).unwrap();
    wc.command("/buffer add tka");
    wc.command("/buffer add tkb");
    let (conn, mut rx) = connect(&ep, &creds(), &HashAlgo::ALL).await.unwrap();
    conn.initial_sync(0, Colors::Weechat).await.unwrap();

    wc.input("core.tkb", "/buffer move 1");
    wait_event(&mut rx, |e| matches!(e, Event::BufferChanged { change: BufferChange::Moved, .. })).await;

    wc.input("core.tka", "/buffer merge core.weechat");
    wait_event(&mut rx, |e| matches!(e, Event::BufferChanged { change: BufferChange::Merged, .. })).await;
    wc.input("core.tka", "/buffer unmerge");
    wait_event(&mut rx, |e| matches!(e, Event::BufferChanged { change: BufferChange::Unmerged, .. })).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn nicklist_events_and_snapshot() {
    let Some(wc) = tk::Builder::default().script("nicklist.py").command("/buffer add tkn").start() else { return };
    let ep = Endpoint::parse(&wc.url()).unwrap();
    let (conn, mut rx) = connect(&ep, &creds(), &HashAlgo::ALL).await.unwrap();
    let buffers = conn.initial_sync(0, Colors::Weechat).await.unwrap();
    let id = buffers.iter().find(|b| b.name == "core.tkn").unwrap().id;

    wc.command("/tk_nick tkn group 000|o");
    let Event::NickGroupAdded { group, .. } = wait_event(&mut rx, |e| matches!(e, Event::NickGroupAdded { .. })).await else {
        unreachable!()
    };
    assert_eq!(group.display_name(), "o");
    assert_eq!(group.parent_group_id, 0);

    wc.command("/tk_nick tkn add alice 000|o");
    let Event::NickAdded { buffer_id, nick } = wait_event(&mut rx, |e| matches!(e, Event::NickAdded { .. })).await else {
        unreachable!()
    };
    assert_eq!((buffer_id, nick.name.as_str(), nick.prefix.as_str()), (id, "alice", "@"));
    assert_eq!(nick.parent_group_id, group.id);
    assert_eq!(nick.color, "\u{19}F06", "lightgreen as a WeeChat color code");

    wc.command("/tk_nick tkn prefix alice +");
    let Event::NickChanged { nick, .. } = wait_event(&mut rx, |e| matches!(e, Event::NickChanged { .. })).await else {
        unreachable!()
    };
    assert_eq!(nick.prefix, "+");

    let root = conn.nicks(id, Colors::Weechat).await.unwrap();
    assert_eq!(root.groups[0].nicks[0].name, "alice");

    wc.command("/tk_nick tkn remove alice");
    wait_event(&mut rx, |e| matches!(e, Event::NickRemoving { nick, .. } if nick.name == "alice")).await;
}

/// Poll `f` until it returns `Some`, failing after 5 s. Needed because `POST /api/input`
/// returns before WeeChat executes the command.
async fn eventually<T, F: std::future::Future<Output = Option<T>>>(mut f: impl FnMut() -> F) -> T {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(v) = f().await {
            return v;
        }
        assert!(tokio::time::Instant::now() < deadline, "condition not reached in time");
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn hotlist_counts_and_read_marker() {
    let Some(wc) = tk::Builder::default().script("lines.py").command("/buffer add tkh").start() else { return };
    let ep = Endpoint::parse(&wc.url()).unwrap();
    let (conn, mut rx) = connect(&ep, &creds(), &HashAlgo::ALL).await.unwrap();
    let buffers = conn.initial_sync(0, Colors::Weechat).await.unwrap();
    let id = buffers.iter().find(|b| b.name == "core.tkh").unwrap().id;
    let before = buffers.iter().find(|b| b.id == id).unwrap().last_read_line_id;

    wc.command("/tk_print core.tkh notify_message,nick_a a one");
    wc.command("/tk_print core.tkh notify_message,nick_a a two");
    wc.command("/tk_print core.tkh notify_private,nick_b b three");
    wc.command("/tk_print core.tkh notify_highlight,nick_c c four");
    let mut levels = Vec::new();
    while levels.len() < 4 {
        if let Event::LineAdded { buffer_id, line } = wait_event(&mut rx, |e| matches!(e, Event::LineAdded { .. })).await
            && buffer_id == id
        {
            levels.push((line.notify_level, line.highlight));
        }
    }
    assert_eq!(levels, vec![(1, false), (1, false), (2, false), (3, true)]);

    let hot = conn.hotlist().await.unwrap();
    let entry = hot.iter().find(|h| h.buffer_id == id).unwrap_or_else(|| panic!("buffer {id} not in hotlist {hot:?}"));
    assert_eq!(entry.count, [0, 2, 1, 1], "[low, message, private, highlight]");
    assert_eq!(entry.priority, 3);

    conn.input(id, "/hotlist remove").await.unwrap();
    conn.input(id, "/buffer set unread").await.unwrap();
    eventually(|| async { (!conn.hotlist().await.unwrap().iter().any(|h| h.buffer_id == id)).then_some(()) }).await;
    let after = eventually(|| async {
        let b = conn.buffer(id, -1, false, Colors::Weechat).await.unwrap();
        (b.last_read_line_id != before).then_some(b)
    })
    .await;
    assert_eq!(after.last_read_line_id, after.lines.unwrap()[0].id, "read marker is after the newest line");
}

#[tokio::test(flavor = "multi_thread")]
async fn completion_and_command_restrictions() {
    let Some(wc) = tk::start() else { return };
    let ep = Endpoint::parse(&wc.url()).unwrap();
    let (conn, _rx) = connect(&ep, &creds(), &HashAlgo::ALL).await.unwrap();
    let buffers = conn.initial_sync(0, Colors::Weechat).await.unwrap();
    let core = buffers.iter().find(|b| b.name == "core.weechat").unwrap().id;

    let c = conn.completion(core, "/hel", None).await.unwrap();
    assert_eq!(c.context.as_deref(), Some("command"));
    assert_eq!(c.list, vec!["help"]);
    assert_eq!((c.position_replace, c.add_space), (1, true));

    let c = conn.completion(core, "/buffer cl", None).await.unwrap();
    assert_eq!(c.context.as_deref(), Some("command_arg"));
    assert!(c.list.contains(&"clear".to_owned()), "{:?}", c.list);

    // /quit is denied by the default relay.network.commands ("*,!quit"): WeeChat must survive.
    let _ = conn.input(core, "/quit").await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    conn.version().await.expect("WeeChat must still be running");
}

#[tokio::test(flavor = "multi_thread")]
async fn scrollback_paging_by_growing_window() {
    let Some(wc) = tk::Builder::default().command("/buffer add tks").start() else { return };
    wc.input("core.tks", "/repeat 1500 /print -buffer core.tks line");
    let ep = Endpoint::parse(&wc.url()).unwrap();
    let (conn, _rx) = connect(&ep, &creds(), &HashAlgo::ALL).await.unwrap();
    let id = conn.buffers(0, false, Colors::Strip).await.unwrap().into_iter().find(|b| b.name == "core.tks").unwrap().id;
    eventually(|| async { (conn.lines(id, -100_000, Colors::Strip).await.unwrap().len() == 1500).then_some(()) }).await;
    let last200 = conn.lines(id, -200, Colors::Strip).await.unwrap();
    let last700 = conn.lines(id, -700, Colors::Strip).await.unwrap();
    assert_eq!(last200.len(), 200);
    assert_eq!(last700.len(), 700);
    assert!(last700.windows(2).all(|w| w[0].id < w[1].id), "lines are oldest → newest");
    assert_eq!(&last700[500..], &last200[..], "the newest 200 are a suffix of the newest 700");
    let all = conn.lines(id, -100_000, Colors::Strip).await.unwrap();
    assert_eq!(all.len(), 1500);
}

/// The composer's formatting codes (mIRC bold, colour…) reach WeeChat as typed.
#[tokio::test(flavor = "multi_thread")]
async fn input_keeps_formatting_codes() {
    let Some(wc) = tk::Builder::default().command("/buffer add tkf").start() else { return };
    let ep = Endpoint::parse(&wc.url()).unwrap();
    let (conn, _rx) = connect(&ep, &creds(), &HashAlgo::ALL).await.unwrap();
    let id = conn.buffers(0, false, Colors::Strip).await.unwrap().into_iter().find(|b| b.name == "core.tkf").unwrap().id;
    let text = "\u{2}bold\u{2} \u{3}04,01red\u{3} \u{1d}i\u{1d}\u{1f}u\u{1f}\u{1e}s\u{1e}\u{16}r\u{16}\u{f}";
    conn.input(id, &format!("/print -buffer core.tkf {text}")).await.unwrap();
    let line = eventually(|| async { conn.lines(id, -1, Colors::Weechat).await.unwrap().pop() }).await;
    assert_eq!(line.message, text);
}

#[tokio::test(flavor = "multi_thread")]
async fn batch_executes_in_order_with_mixed_results() {
    let Some(wc) = tk::start() else { return };
    let ep = Endpoint::parse(&wc.url()).unwrap();
    let (conn, _rx) = connect(&ep, &creds(), &HashAlgo::ALL).await.unwrap();
    use weechat_api::connection::Request;
    let frames = conn
        .batch(&[Request::get("/api/version"), Request::get("/api/buffers/core.nope"), Request::get("/api/hotlist")])
        .await
        .unwrap();
    assert_eq!(frames.iter().map(|f| f.code).collect::<Vec<_>>(), vec![200, 404, 200]);
    assert_eq!(frames[0].body_type.as_deref(), Some("version"));
}

#[tokio::test(flavor = "multi_thread")]
async fn session_resyncs_after_weechat_restart() {
    let Some(mut wc) = tk::start() else { return };
    let mut cfg = SessionConfig::new(Endpoint::parse(&wc.url()).unwrap(), creds());
    cfg.ping_interval = Duration::from_secs(1);
    cfg.ping_timeout = Duration::from_secs(1);
    let (session, mut up) = Session::start(cfg);

    async fn next_synced(up: &mut Receiver<SessionUpdate>) -> Vec<Buffer> {
        let fut = async {
            loop {
                match up.recv().await.expect("session ended") {
                    SessionUpdate::Synced { buffers, version, .. } => {
                        assert!(!version.weechat_version.is_empty());
                        return buffers;
                    }
                    SessionUpdate::Disconnected { fatal: Some(f), .. } => panic!("fatal: {f:?}"),
                    _ => {}
                }
            }
        };
        tokio::time::timeout(Duration::from_secs(20), fut).await.expect("no sync")
    }

    let first = next_synced(&mut up).await;
    assert!(first.iter().any(|b| b.name == "core.weechat"));
    session.wait_connected().await.unwrap();

    // Keep the restarted instance alive until the end of the test.
    let _wc = tokio::task::spawn_blocking(move || {
        wc.restart();
        wc.command("/buffer add after_restart");
        wc
    })
    .await
    .unwrap();

    let second = loop {
        let b = next_synced(&mut up).await;
        if b.iter().any(|b| b.name == "core.after_restart") {
            break b;
        }
    };
    assert!(second.iter().any(|b| b.name == "core.weechat"));
    session.stop();
}

/// "Reconnect now": a session waiting a long time between attempts tries again at once.
#[tokio::test(flavor = "multi_thread")]
async fn retry_now_skips_the_wait_between_attempts() {
    let Some(mut wc) = tk::start() else { return };
    let mut cfg = SessionConfig::new(Endpoint::parse(&wc.url()).unwrap(), creds());
    cfg.ping_interval = Duration::from_secs(1);
    cfg.ping_timeout = Duration::from_secs(1);
    let (session, mut up) = Session::start(cfg);
    let mut seen = vec![];
    session_until(&mut up, &mut seen, |u| matches!(u, SessionUpdate::Synced { .. })).await;

    let mut wc = tokio::task::spawn_blocking(move || {
        wc.kill();
        wc
    })
    .await
    .unwrap();
    // Failed attempts double the wait: 1 s, 2 s, 4 s, 8 s…
    session_until(&mut up, &mut seen, |u| {
        matches!(u, SessionUpdate::Disconnected { retry_in: Some(d), .. } if *d >= Duration::from_secs(8))
    })
    .await;
    let _wc = tokio::task::spawn_blocking(move || {
        wc.restart();
        wc
    })
    .await
    .unwrap();
    let asked = std::time::Instant::now();
    session.retry_now();
    session_until(&mut up, &mut seen, |u| matches!(u, SessionUpdate::Synced { .. })).await;
    assert!(asked.elapsed() < Duration::from_secs(5), "took {:?}", asked.elapsed());
    session.stop();
}

/// A network change (Android) drops a live connection and connects again at once, without
/// waiting for a ping to time out.
#[tokio::test(flavor = "multi_thread")]
async fn reconnect_now_drops_a_live_connection_and_connects_again() {
    let Some(wc) = tk::start() else { return };
    let cfg = SessionConfig::new(Endpoint::parse(&wc.url()).unwrap(), creds());
    let (session, mut up) = Session::start(cfg);
    let mut seen = vec![];
    session_until(&mut up, &mut seen, |u| matches!(u, SessionUpdate::Synced { .. })).await;
    session.wait_connected().await.unwrap();
    let asked = std::time::Instant::now();
    session.reconnect_now();
    session_until(&mut up, &mut seen, |u| {
        matches!(u, SessionUpdate::Disconnected { error: Some(e), retry_in: Some(d), .. } if e == "the network changed" && *d < Duration::from_secs(1))
    })
    .await;
    session_until(&mut up, &mut seen, |u| matches!(u, SessionUpdate::Synced { .. })).await;
    assert!(asked.elapsed() < Duration::from_secs(5), "took {:?}: {seen:?}", asked.elapsed());
    session.stop();
    drop(wc);
}

/// A phone off screen pings less often, back on screen more often: a new interval applies
/// at once, not after the old one ran out.
#[tokio::test(flavor = "multi_thread")]
async fn ping_interval_changes_while_connected() {
    let Some(wc) = tk::start() else { return };
    let cfg = SessionConfig::new(Endpoint::parse(&wc.url()).unwrap(), creds());
    let (session, mut up) = Session::start(cfg);
    let mut seen = vec![];
    session_until(&mut up, &mut seen, |u| matches!(u, SessionUpdate::Synced { .. })).await;
    let asked = std::time::Instant::now();
    session.set_ping_interval(Duration::from_millis(300));
    for _ in 0..3 {
        session_until(&mut up, &mut seen, |u| matches!(u, SessionUpdate::Latency(_))).await;
    }
    assert!(asked.elapsed() < Duration::from_secs(5), "three pings took {:?}", asked.elapsed());
    session.stop();
    drop(wc);
}

/// `ping_now` notices a relay that stopped answering (here: WeeChat stopped with SIGSTOP)
/// within the probe timeout, rather than at the next keepalive, and the session connects
/// again once it answers.
#[tokio::test(flavor = "multi_thread")]
async fn ping_now_replaces_a_connection_that_stopped_answering() {
    let Some(wc) = tk::start() else { return };
    let mut cfg = SessionConfig::new(Endpoint::parse(&wc.url()).unwrap(), creds());
    cfg.probe_timeout = Duration::from_secs(2);
    let (session, mut up) = Session::start(cfg);
    let mut seen = vec![];
    session_until(&mut up, &mut seen, |u| matches!(u, SessionUpdate::Synced { .. })).await;
    session.ping_now();
    session_until(&mut up, &mut seen, |u| matches!(u, SessionUpdate::Latency(_))).await;

    let signal = |sig: &str| {
        let ok = std::process::Command::new("kill").args([sig, &wc.pid().to_string()]).status().unwrap().success();
        assert!(ok, "kill {sig}");
    };
    signal("-STOP");
    let asked = std::time::Instant::now();
    session.ping_now();
    let dropped = std::panic::AssertUnwindSafe(session_until(&mut up, &mut seen, |u| {
        matches!(u, SessionUpdate::Disconnected { error: Some(e), .. } if e == "ping timeout")
    }));
    // WeeChat continues even if this fails, or it would outlive the test stopped.
    let dropped = futures_util::FutureExt::catch_unwind(dropped).await;
    signal("-CONT");
    dropped.unwrap_or_else(|p| std::panic::resume_unwind(p));
    assert!(asked.elapsed() < Duration::from_secs(4), "noticed after {:?}", asked.elapsed());
    session_until(&mut up, &mut seen, |u| matches!(u, SessionUpdate::Synced { .. })).await;
    session.stop();
    drop(wc);
}

/// Stopped (here: WeeChat with SIGSTOP), and again on `drop`, whatever the test did.
struct Stopped(u32);

impl Stopped {
    fn new(pid: u32) -> Stopped {
        assert!(std::process::Command::new("kill").args(["-STOP", &pid.to_string()]).status().unwrap().success());
        Stopped(pid)
    }
}

impl Drop for Stopped {
    fn drop(&mut self) {
        let _ = std::process::Command::new("kill").args(["-CONT", &self.0.to_string()]).status();
    }
}

/// A keepalive waiting for its answer holds nothing up: stopping the session, or the network
/// changing, takes effect at once rather than after the ping's timeout.
#[tokio::test(flavor = "multi_thread")]
async fn a_ping_waiting_for_its_answer_holds_nothing_up() {
    let Some(wc) = tk::start() else { return };
    let mut cfg = SessionConfig::new(Endpoint::parse(&wc.url()).unwrap(), creds());
    cfg.ping_interval = Duration::from_millis(200);
    cfg.ping_timeout = Duration::from_secs(30);
    let (session, mut up) = Session::start(cfg.clone());
    let mut seen = vec![];
    session_until(&mut up, &mut seen, |u| matches!(u, SessionUpdate::Synced { .. })).await;
    {
        let _stopped = Stopped::new(wc.pid());
        // A ping goes out, and gets no answer.
        tokio::time::sleep(Duration::from_millis(600)).await;
        let asked = std::time::Instant::now();
        session.reconnect_now();
        session_until(&mut up, &mut seen, |u| matches!(u, SessionUpdate::Disconnected { error: Some(e), .. } if e == "the network changed")).await;
        assert!(asked.elapsed() < Duration::from_secs(3), "reconnected after {:?}", asked.elapsed());
    }
    session_until(&mut up, &mut seen, |u| matches!(u, SessionUpdate::Synced { .. })).await;
    {
        let _stopped = Stopped::new(wc.pid());
        tokio::time::sleep(Duration::from_millis(600)).await;
        let asked = std::time::Instant::now();
        session.stop();
        let ended = tokio::time::timeout(Duration::from_secs(3), async { while up.recv().await.is_some() {} }).await;
        assert!(ended.is_ok(), "the session did not end: {seen:?}");
        assert!(asked.elapsed() < Duration::from_secs(3));
    }
    drop(wc);
}

/// The network changing while connecting starts the next attempt at once, from the
/// shortest wait, rather than after that attempt's timeout.
#[tokio::test(flavor = "multi_thread")]
async fn the_network_changing_while_connecting_starts_again() {
    let Some(wc) = tk::start() else { return };
    let cfg = SessionConfig::new(Endpoint::parse(&wc.url()).unwrap(), creds());
    let stopped = Stopped::new(wc.pid());
    let (session, mut up) = Session::start(cfg);
    let mut seen = vec![];
    session_until(&mut up, &mut seen, |u| matches!(u, SessionUpdate::Connecting { attempt: 0 })).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let asked = std::time::Instant::now();
    session.reconnect_now();
    session_until(&mut up, &mut seen, |u| matches!(u, SessionUpdate::Connecting { attempt: 0 })).await;
    assert!(asked.elapsed() < Duration::from_secs(3), "started again after {:?}", asked.elapsed());
    drop(stopped);
    session_until(&mut up, &mut seen, |u| matches!(u, SessionUpdate::Synced { .. })).await;
    session.stop();
    drop(wc);
}

#[tokio::test(flavor = "multi_thread")]
async fn session_reports_fatal_auth_error() {
    let Some(wc) = tk::start() else { return };
    let (_s, mut up) = Session::start(SessionConfig::new(Endpoint::parse(&wc.url()).unwrap(), Credentials::new("bad")));
    loop {
        match tokio::time::timeout(Duration::from_secs(10), up.recv()).await.unwrap().unwrap() {
            SessionUpdate::Disconnected { fatal: Some(FatalError::Auth(_)), retry_in: None, .. } => break,
            SessionUpdate::Connecting { .. } => {}
            other => panic!("unexpected {other:?}"),
        }
    }
}

/// Collect session updates until `pred` matches one (20 s timeout).
async fn session_until(
    up: &mut Receiver<SessionUpdate>,
    seen: &mut Vec<String>,
    mut pred: impl FnMut(&SessionUpdate) -> bool,
) -> SessionUpdate {
    let fut = async {
        loop {
            let u = up.recv().await.expect("session ended");
            seen.push(match &u {
                SessionUpdate::Event(e) => format!("event {e:?}").chars().take(80).collect(),
                SessionUpdate::Synced { .. } => "synced".into(),
                SessionUpdate::Disconnected { error, .. } => format!("disconnected {error:?}"),
                SessionUpdate::Connecting { attempt } => format!("connecting {attempt}"),
                SessionUpdate::Latency(_) => "latency".into(),
            });
            if let SessionUpdate::Disconnected { fatal: Some(f), .. } = &u {
                panic!("fatal: {f:?}");
            }
            if pred(&u) {
                return u;
            }
        }
    };
    match tokio::time::timeout(Duration::from_secs(20), fut).await {
        Ok(u) => u,
        Err(_) => panic!("timed out; updates: {seen:#?}"),
    }
}

/// A real `/upgrade` (WeeChat re-executes itself): plain connections survive and receive
/// `upgrade` / `upgrade_ended`; the session then resyncs and buffer ids are unchanged.
#[tokio::test(flavor = "multi_thread")]
async fn real_upgrade_over_tcp_emits_events_and_session_resyncs() {
    let Some(wc) = tk::Builder::default().command("/buffer add keepme").start() else { return };
    let pid_before = wc.pid();
    let (session, mut up) = Session::start(SessionConfig::new(Endpoint::parse(&wc.url()).unwrap(), creds()));
    let mut seen = vec![];
    let SessionUpdate::Synced { buffers, .. } =
        session_until(&mut up, &mut seen, |u| matches!(u, SessionUpdate::Synced { .. })).await
    else {
        unreachable!()
    };
    let keep_id = buffers.iter().find(|b| b.name == "core.keepme").expect("keepme").id;

    wc.command("/upgrade");
    session_until(&mut up, &mut seen, |u| matches!(u, SessionUpdate::Event(Event::Upgrade))).await;
    session_until(&mut up, &mut seen, |u| matches!(u, SessionUpdate::Event(Event::UpgradeEnded))).await;
    let SessionUpdate::Synced { buffers, .. } =
        session_until(&mut up, &mut seen, |u| matches!(u, SessionUpdate::Synced { .. })).await
    else {
        unreachable!()
    };
    assert_eq!(buffers.iter().find(|b| b.name == "core.keepme").map(|b| b.id), Some(keep_id), "ids survive /upgrade");
    assert_eq!(wc.pid(), pid_before, "/upgrade re-executes in place");
    assert!(wc.core_text(30).contains("Upgrade done"), "{}", wc.core_text(30));
    session.stop();
}

/// Over TLS, WeeChat closes relay clients on `/upgrade`; the session must reconnect
/// (still pinned) and resync.
#[tokio::test(flavor = "multi_thread")]
async fn real_upgrade_over_tls_reconnects_and_resyncs() {
    let Some(wc) = tk::Builder::default().tls().command("/buffer add keepme").start() else { return };
    let ep = Endpoint::parse(&wc.tls_url().unwrap()).unwrap();
    let Err(Error::UntrustedCertificate { fingerprint_sha256, .. }) = connect(&ep, &creds(), &HashAlgo::ALL).await else {
        panic!("expected untrusted cert")
    };
    let Endpoint::Tcp { host, port, .. } = ep else { unreachable!() };
    let pinned = Endpoint::tcp(host, port, Some(TlsConfig { pinned_sha256: Some(fingerprint_sha256) }));
    let (session, mut up) = Session::start(SessionConfig::new(pinned, creds()));
    let mut seen = vec![];
    session_until(&mut up, &mut seen, |u| matches!(u, SessionUpdate::Synced { .. })).await;

    wc.command("/upgrade");
    session_until(&mut up, &mut seen, |u| matches!(u, SessionUpdate::Disconnected { .. })).await;
    let SessionUpdate::Synced { buffers, .. } =
        session_until(&mut up, &mut seen, |u| matches!(u, SessionUpdate::Synced { .. })).await
    else {
        unreachable!()
    };
    assert!(buffers.iter().any(|b| b.name == "core.keepme"));
    assert!(wc.core_text(30).contains("Upgrade done"), "{}", wc.core_text(30));
    eprintln!("TLS upgrade sequence: {seen:?}");
    session.stop();
}

/// The relay published by a real nginx under `/weechat/` (plain HTTP and TLS terminated at
/// nginx with a self-signed certificate): only the handshake and the WebSocket upgrade carry
/// the prefix, certificate pinning applies to the proxy's certificate, and the session
/// resyncs through the proxy after WeeChat restarts.
#[tokio::test(flavor = "multi_thread")]
async fn relay_behind_reverse_proxy_under_a_path() {
    let Some(mut wc) = tk::start() else { return };
    let Some(proxy) = tk::TestNginx::start(wc.port, "/weechat") else {
        eprintln!("skipping: podman, openssl or the nginx image is unavailable");
        return;
    };
    async fn synced(up: &mut Receiver<SessionUpdate>, want: &str) {
        let mut seen = vec![];
        session_until(up, &mut seen, |u| matches!(u, SessionUpdate::Synced { buffers, .. } if buffers.iter().any(|b| b.name == want)))
            .await;
    }

    // Without the path, nginx answers 404 instead of the relay.
    let root = Endpoint::parse(&format!("http://127.0.0.1:{}", proxy.port)).unwrap();
    assert!(http::handshake(&root, &HashAlgo::ALL).await.is_err(), "the root must not reach the relay");

    // TLS: unknown certificate first, then pinned.
    let tls_url = format!("https://localhost:{}/weechat/", proxy.tls_port);
    let err = connect(&Endpoint::parse(&tls_url).unwrap(), &creds(), &HashAlgo::ALL).await.err().expect("untrusted cert accepted");
    match err {
        Error::UntrustedCertificate { fingerprint_sha256, .. } => assert_eq!(fingerprint_sha256, proxy.fingerprint),
        other => panic!("expected an untrusted certificate, got {other:?}\nnginx: {}", proxy.log()),
    }
    let Endpoint::Tcp { host, port, base_path, .. } = Endpoint::parse(&tls_url).unwrap() else { unreachable!() };
    assert_eq!(base_path, "/weechat");
    let pinned = Endpoint::Tcp { host, port, base_path, tls: Some(TlsConfig { pinned_sha256: Some(proxy.fingerprint.clone()) }), proxy: None };
    let (tls_session, mut tls_up) = Session::start(SessionConfig::new(pinned, creds()));
    synced(&mut tls_up, "core.weechat").await;
    tls_session.stop();

    // Plain HTTP, through a WeeChat restart.
    let mut cfg = SessionConfig::new(Endpoint::parse(&format!("http://127.0.0.1:{}/weechat", proxy.port)).unwrap(), creds());
    cfg.ping_interval = Duration::from_secs(1);
    cfg.ping_timeout = Duration::from_secs(1);
    let (session, mut up) = Session::start(cfg);
    synced(&mut up, "core.weechat").await;
    let conn = session.connection().expect("connected");
    conn.input_by_name("core.weechat", "/buffer add via_proxy").await.unwrap();
    eventually(|| {
        let conn = conn.clone();
        async move { conn.buffers(0, false, Colors::Strip).await.unwrap().iter().any(|b| b.name == "core.via_proxy").then_some(()) }
    })
    .await;

    let _wc = tokio::task::spawn_blocking(move || {
        wc.restart();
        wc.command("/buffer add after_restart");
        wc
    })
    .await
    .unwrap();
    synced(&mut up, "core.after_restart").await;
    session.stop();
}

/// WeeChat 4.10.5 disconnects a client when more than 8 MiB is already queued for it and
/// another message is added. The initial sync must not produce one reply that large: here
/// 40 buffers × 300 lines of ~1 KB, about 14 MB in a single `GET /api/buffers?lines=-300`.
#[tokio::test(flavor = "multi_thread")]
async fn initial_sync_of_more_than_8_mib_of_lines() {
    let Some(wc) = tk::start() else { return };
    let text = "x".repeat(1000);
    for i in 0..40 {
        wc.command(&format!("/buffer add big{i}"));
        wc.command(&format!("/repeat 300 /print -buffer core.big{i} {i} {text}"));
    }
    let ep = Endpoint::parse(&wc.url()).unwrap();
    let (conn, mut rx) = connect(&ep, &creds(), &HashAlgo::ALL).await.unwrap();
    let buffers = conn.initial_sync(-300, Colors::Weechat).await.unwrap();
    let big: Vec<_> = buffers.iter().filter(|b| b.name.starts_with("core.big")).collect();
    assert_eq!(big.len(), 40);
    for b in &big {
        let lines = b.lines.as_ref().unwrap();
        assert_eq!(lines.len(), 300, "{}", b.name);
        assert!(lines.windows(2).all(|w| w[0].id < w[1].id), "{}: lines in order", b.name);
    }
    assert!(buffers.iter().all(|b| b.lines.is_some() && b.nicklist_root.is_some()));
    // Still connected and synced: new lines arrive as events.
    wc.command("/print -buffer core.big0 after the sync");
    let ev = wait_event(&mut rx, |e| matches!(e, Event::LineAdded { line, .. } if line.message == "after the sync")).await;
    assert!(matches!(ev, Event::LineAdded { .. }));
}

/// Sync once through `proxy`, over TLS (pinned) or plain; returns the buffer count.
async fn synced_through(url: &str, pin: Option<String>, proxy: &str) -> usize {
    let mut ep = Endpoint::parse(url).unwrap().with_proxy(Some(Proxy::parse(proxy).unwrap()));
    if let Endpoint::Tcp { tls: Some(tls), .. } = &mut ep {
        tls.pinned_sha256 = pin;
    }
    let (session, mut up) = Session::start(SessionConfig::new(ep, creds()));
    let mut seen = vec![];
    let SessionUpdate::Synced { buffers, .. } = session_until(&mut up, &mut seen, |u| matches!(u, SessionUpdate::Synced { .. })).await
    else {
        unreachable!()
    };
    session.stop();
    buffers.len()
}

/// G23: the handshake and the WebSocket go through a real SOCKS5 proxy (OpenSSH's `ssh -D`),
/// with the name resolved here or by the proxy, and over TLS through it.
#[tokio::test(flavor = "multi_thread")]
async fn sessions_go_through_a_socks5_proxy() {
    let Some(wc) = tk::Builder::default().tls().start() else { return };
    let Some(socks) = tk::TestSocks::start() else { return };
    assert!(synced_through(&wc.url(), None, &socks.url("socks5")).await > 0);
    // A name, resolved by the proxy.
    let by_name = wc.url().replace("127.0.0.1", "localhost");
    assert!(synced_through(&by_name, None, &socks.url("socks5h")).await > 0);
    // TLS through the proxy: the certificate is checked (and pinned) as directly.
    let tls_url = wc.tls_url().unwrap();
    let ep = Endpoint::parse(&tls_url).unwrap().with_proxy(Some(Proxy::parse(&socks.url("socks5")).unwrap()));
    let Err(Error::UntrustedCertificate { fingerprint_sha256, .. }) = http::handshake(&ep, &HashAlgo::ALL).await else {
        panic!("self-signed must be rejected through the proxy too")
    };
    assert!(synced_through(&tls_url, Some(fingerprint_sha256), &socks.url("socks5")).await > 0);
}

/// G23: the same through an HTTP proxy's CONNECT (tinyproxy), which logs the relay it reached.
#[tokio::test(flavor = "multi_thread")]
async fn sessions_go_through_an_http_proxy() {
    let Some(wc) = tk::start() else { return };
    let Some(http) = tk::TestHttpProxy::start() else { return };
    assert!(synced_through(&wc.url(), None, &http.url()).await > 0);
    let log = http.log();
    assert!(log.contains(&format!("127.0.0.1:{}", wc.port)), "tinyproxy log: {log}");
}

/// G23: a proxy that is not there gives an error that names it; the session keeps retrying.
#[tokio::test(flavor = "multi_thread")]
async fn an_unreachable_proxy_is_named_in_the_error() {
    let Some(wc) = tk::start() else { return };
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let dead = format!("socks5://127.0.0.1:{port}");
    let ep = Endpoint::parse(&wc.url()).unwrap().with_proxy(Some(Proxy::parse(&dead).unwrap()));
    let (session, mut up) = Session::start(SessionConfig::new(ep, creds()));
    let mut seen = vec![];
    let SessionUpdate::Disconnected { error, fatal, retry_in } =
        session_until(&mut up, &mut seen, |u| matches!(u, SessionUpdate::Disconnected { .. })).await
    else {
        unreachable!()
    };
    let error = error.unwrap();
    assert!(error.starts_with(&format!("proxy {}", dead.trim_start_matches("socks5://"))), "{error}");
    assert!(fatal.is_none() && retry_in.is_some(), "retries: the proxy may come up");
    session.stop();
}

/// WeeChat's filters (`/filter`) set a line's `displayed`, but WeeChat tells relay clients
/// nothing when a filter is added, toggled or removed: lines already sent keep their old
/// `displayed` until fetched again (Blether refetches them, Core::refresh_filters).
#[tokio::test(flavor = "multi_thread")]
async fn filters_change_displayed_without_an_event() {
    let Some(wc) = tk::Builder::default().script("lines.py").command("/buffer add tkf").start() else { return };
    let ep = Endpoint::parse(&wc.url()).unwrap();
    let (conn, mut rx) = connect(&ep, &creds(), &HashAlgo::ALL).await.unwrap();
    conn.initial_sync(-10, Colors::Strip).await.unwrap();
    let id = conn.buffers(0, false, Colors::Strip).await.unwrap().into_iter().find(|b| b.name == "core.tkf").unwrap().id;
    wc.command("/tk_print core.tkf irc_join,nick_bob --> bob has joined");
    wc.command("/tk_print core.tkf irc_privmsg,nick_bob bob hello");
    wait_event(&mut rx, |e| matches!(e, Event::LineAdded { line, .. } if line.message == "hello")).await;

    wc.command("/filter add tkjoins core.tkf irc_join *");
    // Nothing comes for the lines already there.
    let quiet = tokio::time::timeout(Duration::from_millis(800), async {
        loop {
            match rx.recv().await {
                Some(Incoming::Event(Event::LineDataChanged { .. })) => return true,
                Some(_) => continue,
                None => return false,
            }
        }
    })
    .await;
    assert!(quiet.is_err(), "WeeChat sent a line change after /filter add");
    // The join is filtered when fetched again.
    let lines = eventually(|| async {
        let lines = conn.lines(id, -10, Colors::Strip).await.unwrap();
        lines.iter().any(|l| l.tags.iter().any(|t| t == "irc_join") && !l.displayed).then_some(lines)
    })
    .await;
    assert!(lines.iter().find(|l| l.message == "hello").unwrap().displayed);

    // A new filtered line comes with displayed false.
    wc.command("/tk_print core.tkf irc_join,nick_al --> al has joined");
    let Event::LineAdded { line, .. } = wait_event(&mut rx, |e| matches!(e, Event::LineAdded { line, .. } if line.message.contains("al has joined"))).await
    else {
        unreachable!()
    };
    assert!(!line.displayed);

    // Filters off: every line shown.
    wc.command("/filter toggle");
    eventually(|| async { conn.lines(id, -10, Colors::Strip).await.unwrap().iter().all(|l| l.displayed).then_some(()) }).await;
}

/// A connection the relay went away from says it is closed, while its handle is still held.
#[tokio::test(flavor = "multi_thread")]
async fn is_closed_once_the_relay_goes_away() {
    let Some(mut wc) = tk::start() else { return };
    let ep = Endpoint::parse(&wc.url()).unwrap();
    let (conn, mut rx) = connect(&ep, &creds(), &HashAlgo::ALL).await.unwrap();
    conn.version().await.unwrap();
    assert!(!conn.is_closed());
    wc.kill();
    let closed = tokio::time::timeout(Duration::from_secs(10), async {
        while let Some(m) = rx.recv().await {
            if matches!(m, Incoming::Closed(_)) {
                return true;
            }
        }
        false
    })
    .await
    .unwrap_or(false);
    assert!(closed, "no Closed from the reader");
    assert!(conn.is_closed());
    assert!(matches!(conn.version().await, Err(Error::Closed)));
}
