//! The incrementally maintained model must match a model rebuilt from a fresh sync,
//! after driving a real WeeChat through buffer, line and nicklist changes.

use std::time::Duration;

use weechat_api::connection::Incoming;
use weechat_api::*;
use weechat_model::{Delta, Model};
use weechat_testkit as tk;

const LINES: i32 = -10_000;

async fn connect(wc: &tk::TestWeechat) -> (Connection, tokio::sync::mpsc::UnboundedReceiver<Incoming>) {
    let ep = Endpoint::parse(&wc.url()).unwrap();
    let params = http::handshake(&ep, &HashAlgo::ALL).await.unwrap();
    Connection::connect(&ep, &params, &Credentials::new(tk::PASSWORD)).await.unwrap()
}

/// Apply events until `marker` appears as a line in core.weechat (all prior commands done).
async fn drain_until_marker(model: &mut Model, rx: &mut tokio::sync::mpsc::UnboundedReceiver<Incoming>, marker: &str) -> Vec<Delta> {
    let mut deltas = Vec::new();
    let fut = async {
        loop {
            match rx.recv().await {
                Some(Incoming::Event(e)) => {
                    let done = matches!(&e, Event::LineAdded { line, .. } if line.message.contains(marker));
                    deltas.extend(model.apply(&e));
                    if done {
                        return;
                    }
                }
                other => panic!("connection ended: {other:?}"),
            }
        }
    };
    tokio::time::timeout(Duration::from_secs(10), fut).await.expect("marker not seen");
    deltas
}

#[tokio::test(flavor = "multi_thread")]
async fn incremental_model_equals_fresh_sync() {
    let Some(wc) = tk::Builder::default().script("lines.py").script("nicklist.py").start() else { return };
    let (conn, mut rx) = connect(&wc).await;
    let mut model = Model::new();
    let buffers = conn.initial_sync(LINES, Colors::Weechat).await.unwrap();
    model.reset(None, &buffers, &[], LINES);

    for cmd in [
        "/buffer add m1",
        "/buffer add m2",
        "/buffer add m3",
        "/tk_print core.m1 notify_message,nick_bob,irc_privmsg bob hello https://weechat.org",
        "/tk_print core.m2 irc_join,nick_carol - carol has joined",
        "/tk_nick m1 group 000|o",
        "/tk_nick m1 group 001|v",
        "/tk_nick m1 add alice 000|o",
        "/tk_nick m1 add bob 001|v",
        "/tk_nick m1 add carol",
        "/tk_nick m1 prefix bob +",
        "/tk_nick m1 remove carol",
    ] {
        wc.command(cmd);
    }
    // Commands run asynchronously: wait until they are done before addressing new buffers.
    wc.command("/print marker-0");
    drain_until_marker(&mut model, &mut rx, "marker-0").await;
    wc.input("core.m1", "/buffer set title Topic for m1");
    wc.input("core.m3", "/buffer move 2");
    wc.input("core.m2", "/buffer set localvar_set_server testnet");
    wc.input("core.m2", "/buffer close");
    wc.command("/print marker-1");
    let mut deltas = drain_until_marker(&mut model, &mut rx, "marker-1").await;
    // marker-1 was queued on core.weechat; the commands on m2/m3 may still be pending.
    wc.command("/print marker-2");
    deltas.extend(drain_until_marker(&mut model, &mut rx, "marker-2").await);
    assert!(deltas.iter().any(|d| matches!(d, Delta::BufferClosed { .. })));
    assert!(deltas.iter().any(|d| matches!(d, Delta::BufferOrder { .. })));

    let fresh_buffers = conn.initial_sync(LINES, Colors::Weechat).await.unwrap();
    let mut fresh = Model::new();
    fresh.reset(None, &fresh_buffers, &[], LINES);

    let a = model.snapshots();
    let b = fresh.snapshots();
    assert_eq!(a.iter().map(|s| &s.meta.name).collect::<Vec<_>>(), b.iter().map(|s| &s.meta.name).collect::<Vec<_>>());
    for (x, y) in a.iter().zip(&b) {
        assert_eq!(x.meta, y.meta, "meta of {}", x.meta.name);
        assert_eq!(x.lines, y.lines, "lines of {}", x.meta.name);
        let mut xn = x.nicklist.clone();
        let mut yn = y.nicklist.clone();
        for n in [&mut xn, &mut yn] {
            n.groups.sort_by_key(|g| g.id);
            n.nicks.sort_by_key(|n| n.id);
        }
        assert_eq!(xn, yn, "nicklist of {}", x.meta.name);
    }

    let m1 = a.iter().find(|s| s.meta.name == "core.m1").unwrap();
    assert_eq!(m1.meta.title[0].text, "Topic for m1");
    assert_eq!(m1.nicklist.nicks.iter().map(|n| (n.name.as_str(), n.prefix.as_str())).collect::<Vec<_>>(), vec![
        ("alice", "@"),
        ("bob", "+")
    ]);
    let line = m1.lines.last().unwrap();
    assert_eq!(line.nick.as_deref(), Some("bob"));
    assert!(line.message.iter().any(|s| s.href.as_deref() == Some("https://weechat.org")));
    assert_eq!(m1.hotlist.counts, [0, 1, 0, 0], "optimistic local hotlist");
}

#[tokio::test(flavor = "multi_thread")]
async fn local_hotlist_matches_server_and_prepend_dedupes() {
    let Some(wc) = tk::Builder::default().script("lines.py").command("/buffer add h1").start() else { return };
    let (conn, mut rx) = connect(&wc).await;
    let mut model = Model::new();
    let buffers = conn.initial_sync(-5, Colors::Weechat).await.unwrap();
    model.reset(None, &buffers, &conn.hotlist().await.unwrap(), -5);
    let id = model.find_by_name("core.h1").unwrap();

    for (tags, n) in [("notify_message", 3), ("notify_private", 2), ("notify_highlight", 1), ("notify_none", 2), ("", 1)] {
        for i in 0..n {
            wc.command(&format!("/tk_print core.h1 {},nick_x x msg {tags} {i}", if tags.is_empty() { "nick_x" } else { tags }));
        }
    }
    wc.command("/print marker-2");
    drain_until_marker(&mut model, &mut rx, "marker-2").await;
    let local = model.hotlist(id);
    let server = conn.hotlist().await.unwrap();
    let server_counts = server.iter().find(|h| h.buffer_id == id).map(|h| h.count).unwrap_or_default();
    assert_eq!(local.counts, server_counts, "optimistic counts must match WeeChat's hotlist");
    assert!(model.set_hotlist(&server).is_empty() || model.hotlist(id).counts == server_counts);

    // History: 9 lines in the buffer, 9 in memory (all arrived as events after a 0-line sync).
    assert_eq!(model.line_count(id), 9);
    let all = conn.lines(id, -50, Colors::Weechat).await.unwrap();
    let Some(Delta::LinesPrepended { lines, has_more, .. }) = model.prepend_lines(id, &all, 50) else { panic!() };
    assert!(lines.is_empty(), "nothing older than what we have");
    assert!(!has_more);
}

#[tokio::test(flavor = "multi_thread")]
async fn parses_colors_generated_by_weechat() {
    use weechat_model::color::{attr, parse};
    let Some(wc) = tk::Builder::default().command("/buffer add col").start() else { return };
    let (conn, mut rx) = connect(&wc).await;
    let mut model = Model::new();
    model.reset(None, &conn.initial_sync(0, Colors::Weechat).await.unwrap(), &[], 0);
    // /eval evaluates ${color:...} into WeeChat color codes, then runs /print.
    wc.input(
        "core.col",
        "/eval /print ${color:*214}bold-orange${color:reset} ${color:/_lightred,blue}it-ul${color:reset} ${color:chat_nick}nick${color:reset} ${color:|green}keep",
    );
    wc.command("/print marker-c");
    let mut raw = None;
    let fut = async {
        loop {
            if let Some(Incoming::Event(Event::LineAdded { line, .. })) = rx.recv().await {
                if line.message.contains("bold-orange") {
                    raw = Some(line.message.clone());
                }
                if line.message.contains("marker-c") {
                    return;
                }
            }
        }
    };
    tokio::time::timeout(Duration::from_secs(5), fut).await.unwrap();
    let raw = raw.expect("colored line received");
    let spans = parse(&raw);
    let find = |t: &str| spans.iter().find(|s| s.text == t).unwrap_or_else(|| panic!("{t:?} not in {spans:?} (raw {raw:?})")).clone();
    let orange = find("bold-orange");
    assert_eq!((orange.fg.as_deref(), orange.attrs), (Some("214"), attr::BOLD), "raw {raw:?}");
    let itul = find("it-ul");
    assert_eq!((itul.fg.as_deref(), itul.bg.as_deref()), (Some("lightred"), Some("blue")), "raw {raw:?}");
    assert_eq!(itul.attrs, attr::ITALIC | attr::UNDERLINE);
    assert_eq!(find("nick").fg.as_deref(), Some("@chat_nick"), "raw {raw:?}");
    assert_eq!(find("keep").fg.as_deref(), Some("green"));
    assert!(!spans.iter().any(|s| s.text.contains('\u{19}') || s.text.contains('\u{1c}')));
}
