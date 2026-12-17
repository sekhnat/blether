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

/// The state Blether built from events must be what WeeChat reports now: a model rebuilt from
/// a fresh sync (`lines` per buffer) has the same buffers, in the same order, with the same
/// metadata, lines and nicks. Returns the incremental model's snapshots.
async fn assert_matches_fresh_sync(model: &Model, conn: &Connection, lines: i32) -> Vec<weechat_model::BufferSnapshot> {
    let fresh_buffers = conn.initial_sync(lines, Colors::Weechat).await.unwrap();
    let mut fresh = Model::new();
    fresh.reset(None, &fresh_buffers, &[], lines);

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
    a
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

    let a = assert_matches_fresh_sync(&model, &conn, LINES).await;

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

/// Read-state sync off: reading in Blether clears local counts and moves the local read
/// marker only. WeeChat's hotlist, reconciled into the model, must not bring the read counts
/// back, but lines arriving afterwards count again. Turning sync back on restores WeeChat's
/// marker and counts.
#[tokio::test(flavor = "multi_thread")]
async fn local_read_state_survives_reconciliation() {
    let Some(wc) = tk::Builder::default().script("lines.py").command("/buffer add r1").command("/buffer add r2").start() else {
        return;
    };
    let (conn, mut rx) = connect(&wc).await;
    let mut model = Model::new();
    assert!(model.set_local_read(true).is_empty());
    let buffers = conn.initial_sync(-50, Colors::Weechat).await.unwrap();
    model.reset(None, &buffers, &conn.hotlist().await.unwrap(), -50);
    let (r1, r2) = (model.find_by_name("core.r1").unwrap(), model.find_by_name("core.r2").unwrap());
    let weechat_marker = model.meta(r1).unwrap().last_read_line_id;

    for b in ["r1", "r2"] {
        wc.command(&format!("/tk_print core.{b} notify_message,nick_x x one"));
        wc.command(&format!("/tk_print core.{b} notify_highlight,nick_x x two"));
    }
    wc.command("/print marker-a");
    drain_until_marker(&mut model, &mut rx, "marker-a").await;
    assert_eq!(model.hotlist(r1).counts, [0, 1, 0, 1]);

    let deltas = model.mark_read_local(r1);
    assert!(deltas.iter().any(|d| matches!(d, Delta::Hotlist { buffer_id, hotlist } if *buffer_id == r1 && hotlist.is_empty())));
    let read_line = model.meta(r1).unwrap().last_read_line_id;
    assert!(read_line > weechat_marker, "local marker moves to the last line");

    // WeeChat still lists both buffers; reconciling keeps r1 read and r2 unread.
    let server = conn.hotlist().await.unwrap();
    assert!(server.iter().any(|h| h.buffer_id == r1 && h.count == [0, 1, 0, 1]), "WeeChat's hotlist is untouched");
    for _ in 0..2 {
        model.set_hotlist(&server);
        assert!(model.hotlist(r1).is_empty());
        assert_eq!(model.hotlist(r2).counts, [0, 1, 0, 1]);
    }

    // A metadata change rebuilds the buffer from WeeChat's snapshot: the local marker stays.
    wc.input("core.r1", "/buffer set title changed");
    wc.command("/tk_print core.r1 notify_message,nick_x x three");
    wc.command("/print marker-b");
    drain_until_marker(&mut model, &mut rx, "marker-b").await;
    assert_eq!(model.meta(r1).unwrap().last_read_line_id, read_line);
    model.set_hotlist(&conn.hotlist().await.unwrap());
    assert_eq!(model.hotlist(r1).counts, [0, 1, 0, 0], "a new line counts again");

    // Mark all read, locally: every buffer is cleared and stays cleared.
    model.clear_all_hotlists();
    model.set_hotlist(&conn.hotlist().await.unwrap());
    assert!(model.total_unread().is_empty());

    // Sync back on: WeeChat's view returns.
    let deltas = model.set_local_read(false);
    assert!(deltas.iter().any(|d| matches!(d, Delta::BufferUpdated { meta } if meta.id == r1 && meta.last_read_line_id == weechat_marker)));
    model.set_hotlist(&conn.hotlist().await.unwrap());
    assert_eq!(model.hotlist(r1).counts, [0, 2, 0, 1]);
}

/// The initial sync fetches lines after subscribing, so lines printed meanwhile arrive both
/// in a fetched buffer and as queued events: each must be in the model once.
#[tokio::test(flavor = "multi_thread")]
async fn lines_arriving_during_the_initial_sync_are_kept_once() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    let Some(wc) = tk::Builder::default().command("/buffer add busy").start() else { return };
    for i in 0..30 {
        wc.command(&format!("/buffer add quiet{i}"));
    }
    let wc = Arc::new(wc);
    let stop = Arc::new(AtomicBool::new(false));
    let printer = {
        let (wc, stop) = (wc.clone(), stop.clone());
        std::thread::spawn(move || {
            let mut n = 0;
            while !stop.load(Ordering::Relaxed) {
                wc.command(&format!("/print -buffer core.busy line {n}"));
                n += 1;
            }
            n
        })
    };
    std::thread::sleep(Duration::from_millis(100));
    let (conn, mut rx) = connect(&wc).await;
    let mut model = Model::new();
    let buffers = conn.initial_sync(LINES, Colors::Weechat).await.unwrap();
    model.reset(None, &buffers, &[], LINES);
    tokio::time::sleep(Duration::from_millis(200)).await;
    stop.store(true, Ordering::Relaxed);
    let printed = tokio::task::spawn_blocking(move || printer.join().unwrap()).await.unwrap();
    wc.command("/print marker-sync");
    drain_until_marker(&mut model, &mut rx, "marker-sync").await;

    let id = model.find_by_name("core.busy").unwrap();
    let server = conn.lines(id, LINES, Colors::Weechat).await.unwrap();
    assert_eq!(server.len(), printed, "every printed line is in WeeChat");
    assert_eq!(model.line_count(id), printed, "each line once in the model ({printed} printed)");
}

#[tokio::test(flavor = "multi_thread")]
async fn buffers_synced_without_lines_load_later_like_a_full_sync() {
    let mut b = tk::Builder::default().script("lines.py").script("nicklist.py");
    for n in 1..=4 {
        b = b.command(format!("/buffer add l{n}"));
    }
    let Some(wc) = b.start() else { return };
    for n in 1..=4 {
        wc.command(&format!("/tk_print core.l{n} notify_message,nick_bob bob old line in l{n}"));
    }
    wc.command("/tk_nick l3 add alice");
    wc.command("/tk_print core.l4 notify_private,nick_carol carol a private word");
    wc.command("/print marker-0");
    for i in 0.. {
        if wc.get("/api/buffers/core.weechat/lines?lines=-1").to_string().contains("marker-0") {
            break;
        }
        assert!(i < 200, "marker not printed");
        std::thread::sleep(Duration::from_millis(20));
    }

    let (conn, mut rx) = connect(&wc).await;
    let eager = Eager { first: 1, names: vec!["core.l2".into()] };
    let (buffers, hotlist) = conn.sync(-50, Colors::Weechat, Some(&eager)).await.unwrap();
    let mut model = Model::new();
    let Delta::Reset { buffers: snaps, .. } = model.reset(None, &buffers, &hotlist, -50) else { panic!() };
    let loaded = |name: &str| snaps.iter().find(|s| s.meta.name == name).unwrap().loaded;
    assert!(loaded("core.weechat"), "first by number");
    assert!(loaded("core.l2"), "named");
    assert!(loaded("core.l4"), "a private message in the hotlist");
    assert!(!loaded("core.l1") && !loaded("core.l3"));
    let l3 = model.find_by_name("core.l3").unwrap();
    assert_eq!(model.line_count(l3), 0);
    assert!(model.snapshot(l3).unwrap().nicklist.nicks.is_empty());

    // Lines and nick changes while not loaded: lines are kept, nick events wait for the load.
    wc.command("/tk_print core.l3 notify_message,nick_bob bob new line in l3");
    wc.command("/tk_nick l3 add dave");
    wc.command("/print marker-1");
    drain_until_marker(&mut model, &mut rx, "marker-1").await;
    assert_eq!(model.line_count(l3), 1);

    let full = conn.buffer(l3, -50, true, Colors::Weechat).await.unwrap();
    let Some(Delta::BufferLoaded { buffer }) = model.load_buffer(&full, -50) else { panic!("loads") };
    assert!(buffer.loaded);
    assert!(model.load_buffer(&full, -50).is_none(), "loaded once");

    let fresh_buffers = conn.initial_sync(-50, Colors::Weechat).await.unwrap();
    let mut fresh = Model::new();
    fresh.reset(None, &fresh_buffers, &[], -50);
    let (a, b) = (model.snapshot(l3).unwrap(), fresh.snapshot(l3).unwrap());
    assert_eq!(a.lines, b.lines);
    assert_eq!(a.has_more, b.has_more);
    let names = |s: &weechat_model::BufferSnapshot| {
        let mut v: Vec<String> = s.nicklist.nicks.iter().map(|n| n.name.clone()).collect();
        v.sort();
        v
    };
    assert_eq!(names(&a), vec!["alice", "dave"]);
    assert_eq!(names(&a), names(&b));
}

/// A filter added in WeeChat reaches lines already held once they are fetched again: only the
/// lines whose `displayed` changed give a delta, and nothing is added or dropped.
#[tokio::test(flavor = "multi_thread")]
async fn refetched_lines_take_new_filters() {
    let Some(wc) = tk::Builder::default().script("lines.py").command("/buffer add fl").start() else { return };
    let (conn, mut rx) = connect(&wc).await;
    let mut model = Model::new();
    let buffers = conn.initial_sync(LINES, Colors::Weechat).await.unwrap();
    model.reset(None, &buffers, &[], LINES);
    wc.command("/tk_print core.fl irc_join,nick_bob --> bob has joined");
    wc.command("/tk_print core.fl irc_privmsg,nick_bob bob hello");
    wc.command("/print fl-marker-1");
    drain_until_marker(&mut model, &mut rx, "fl-marker-1").await;
    let id = model.find_by_name("core.fl").unwrap();
    let before = model.lines(id);
    assert!(before.iter().all(|l| l.displayed));

    wc.command("/filter add fljoins core.fl irc_join *");
    wc.command("/print fl-marker-2");
    drain_until_marker(&mut model, &mut rx, "fl-marker-2").await;
    assert!(model.lines(id).iter().all(|l| l.displayed), "no event changed them");

    let count = model.weechat_line_count(id);
    let fetched = conn.lines(id, -(count as i32), Colors::Weechat).await.unwrap();
    let deltas = model.refresh_displayed(id, &fetched);
    assert_eq!(deltas.len(), 1, "{deltas:?}");
    let Delta::LineUpdated { line, .. } = &deltas[0] else { panic!("{deltas:?}") };
    assert!(line.tags.iter().any(|t| t == "irc_join") && !line.displayed);
    let after = model.lines(id);
    assert_eq!(after.len(), before.len());
    assert!(model.refresh_displayed(id, &fetched).is_empty(), "nothing changes twice");
}

/// Plain text of a buffer's lines in the model.
fn texts(model: &Model, id: weechat_api::BufferId) -> Vec<String> {
    model.lines(id).iter().map(|l| l.plain_text()).collect()
}

/// A line dated in year 10000 or later (an IRC server's `@time`, a script) is written as
/// `10000-…`: it must not fail the sync, nor be lost as an event.
#[tokio::test(flavor = "multi_thread")]
async fn lines_dated_after_year_9999_are_kept() {
    let Some(wc) = tk::Builder::default().command("/buffer add far").start() else { return };
    wc.command("/print -buffer core.far -date 253402300800 far before");
    let (conn, mut rx) = connect(&wc).await;
    let mut model = Model::new();
    let buffers = conn.initial_sync(LINES, Colors::Weechat).await.expect("the sync does not fail");
    model.reset(None, &buffers, &[], LINES);
    let far = model.find_by_name("core.far").unwrap();
    wc.command("/print -buffer core.far -date 253402300800 far after");
    wc.command("/print marker-far");
    drain_until_marker(&mut model, &mut rx, "marker-far").await;
    assert_eq!(texts(&model, far), ["far before", "far after"]);
    let max = chrono::DateTime::parse_from_rfc3339("9999-12-31T23:59:59Z").unwrap().timestamp_millis();
    assert!(model.lines(far).iter().all(|l| l.date == max), "dates kept at the latest a client can show");
}

/// Free buffers come with every line unless `lines_free` says otherwise: the sync must give
/// them the same window as formatted buffers.
#[tokio::test(flavor = "multi_thread")]
async fn free_buffers_sync_with_the_requested_line_count() {
    let Some(wc) = tk::Builder::default().command("/print -newbuffer big -free -y 0 row 0").start() else { return };
    wc.command("/repeat 9999 /print -buffer core.big -y ${repeat_index} row ${repeat_index}");
    for i in 0.. {
        if wc.get("/api/buffers/core.big/lines?lines=-1&colors=strip").to_string().contains("row 9999") {
            break;
        }
        assert!(i < 500, "lines not printed");
        std::thread::sleep(Duration::from_millis(20));
    }
    let (conn, _rx) = connect(&wc).await;
    let mut model = Model::new();
    let started = std::time::Instant::now();
    model.reset(None, &conn.initial_sync(-300, Colors::Weechat).await.unwrap(), &[], -300);
    let took = started.elapsed();
    let big = model.find_by_name("core.big").unwrap();
    assert_eq!(model.line_count(big), 300, "synced in {took:?}");
    assert!(model.snapshot(big).unwrap().has_more);
    assert_eq!(texts(&model, big).last().map(String::as_str), Some("row 9999"));
}

/// The relay plugin's own buffers (relay.list, the raw buffer, /remote buffers) are listed by
/// WeeChat, but no event about them is ever sent: Blether leaves them out.
#[tokio::test(flavor = "multi_thread")]
async fn relay_plugin_buffers_are_left_out() {
    let Some(wc) = tk::Builder::default().command("/relay").command("/relay raw").start() else { return };
    let (conn, _rx) = connect(&wc).await;
    let names: Vec<String> = wc.get("/api/buffers?lines=0").as_array().unwrap().iter().map(|b| b["name"].as_str().unwrap().to_owned()).collect();
    assert!(names.iter().any(|n| n == "relay.relay.list") && names.iter().any(|n| n == "relay.relay_raw"), "{names:?}");
    let mut model = Model::new();
    model.reset(None, &conn.initial_sync(LINES, Colors::Weechat).await.unwrap(), &conn.hotlist().await.unwrap(), LINES);
    let kept: Vec<String> = model.snapshots().iter().map(|s| s.meta.name.clone()).collect();
    assert!(!kept.iter().any(|n| n.starts_with("relay.")), "{kept:?}");
    assert!(model.total_unread().is_empty(), "relay.list's own hotlist entry is not counted: {:?}", model.total_unread());
}

/// A free buffer's line printed again at the same `y` (as /list, fset and /script redraw a
/// row) keeps its id: WeeChat sends `buffer_line_added` with that id again, and the new text
/// must replace the old.
#[tokio::test(flavor = "multi_thread")]
async fn free_buffer_lines_redrawn_in_place_are_shown() {
    let Some(wc) = tk::Builder::default().command("/print -newbuffer fb -free -y 0 zero").start() else { return };
    wc.command("/print -buffer core.fb -y 1 one");
    wc.command("/print -buffer core.fb -y 2 two");
    let (conn, mut rx) = connect(&wc).await;
    let mut model = Model::new();
    model.reset(None, &conn.initial_sync(LINES, Colors::Weechat).await.unwrap(), &[], LINES);
    let fb = model.find_by_name("core.fb").unwrap();
    assert_eq!(texts(&model, fb), ["zero", "one", "two"]);

    wc.command("/print -buffer core.fb -y 1 replaced");
    wc.command("/print -buffer core.fb -y 4 four");
    wc.command("/print -buffer core.fb -y 3 three");
    wc.command("/print marker-fb");
    let deltas = drain_until_marker(&mut model, &mut rx, "marker-fb").await;
    assert_eq!(texts(&model, fb), ["zero", "replaced", "two", "three", "four"]);
    assert!(deltas.iter().any(|d| matches!(d, Delta::LineUpdated { line, .. } if line.plain_text() == "replaced")));
    let ids: Vec<_> = model.lines(fb).iter().map(|l| l.id).collect();
    assert!(ids.windows(2).all(|w| w[0] < w[1]), "ids unique and in order: {ids:?}");
    assert_matches_fresh_sync(&model, &conn, LINES).await;
}

/// `buffer_type_changed` frees every line of the buffer in WeeChat; the lines printed after it
/// start again from id 0.
#[tokio::test(flavor = "multi_thread")]
async fn a_buffer_turned_free_drops_its_old_lines() {
    let Some(wc) = tk::Builder::default().command("/buffer add tb").start() else { return };
    wc.command("/print -buffer core.tb formatted one");
    wc.command("/print -buffer core.tb formatted two");
    let (conn, mut rx) = connect(&wc).await;
    let mut model = Model::new();
    model.reset(None, &conn.initial_sync(LINES, Colors::Weechat).await.unwrap(), &[], LINES);
    let tb = model.find_by_name("core.tb").unwrap();
    assert_eq!(model.line_count(tb), 2);

    wc.input("core.tb", "/buffer set type free");
    wc.command("/print -buffer core.tb -y 0 free zero");
    wc.command("/print marker-tb");
    drain_until_marker(&mut model, &mut rx, "marker-tb").await;
    assert_eq!(texts(&model, tb), ["free zero"]);
    assert!(model.meta(tb).unwrap().free);
    assert_matches_fresh_sync(&model, &conn, LINES).await;
}
