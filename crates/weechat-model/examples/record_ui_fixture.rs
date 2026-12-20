//! Record the delta stream produced by the model while driving a real weechat-headless,
//! plus the model's final snapshot. The UI's TypeScript reducer is tested against it
//! (ui/src/lib/store.test.ts): applying the deltas must reproduce the Rust state.
//!
//! cargo run -p weechat-model --example record_ui_fixture -- ui/src/lib/fixtures/session.json

use std::time::Duration;

use serde_json::json;
use weechat_api::connection::Incoming;
use weechat_api::*;
use weechat_model::{Away, Delta, Model};
use weechat_testkit as tk;

const LINES: i32 = -1000;
/// Lines kept per buffer while recording (instead of `MAX_LINES`), for a trim to happen.
const MAX_LINES: usize = 40;

async fn drain(model: &mut Model, rx: &mut tokio::sync::mpsc::Receiver<Incoming>, marker: &str, out: &mut Vec<Delta>) {
    let fut = async {
        loop {
            match rx.recv().await {
                Some(Incoming::Event(e)) => {
                    let done = matches!(&e, Event::LineAdded { line, .. } if line.message.contains(marker));
                    out.extend(model.apply(&e));
                    if done {
                        return;
                    }
                }
                other => panic!("connection ended: {other:?}"),
            }
        }
    };
    tokio::time::timeout(Duration::from_secs(10), fut).await.expect("marker not seen");
}

#[tokio::main]
async fn main() {
    let out_path = std::env::args().nth(1).expect("usage: record_ui_fixture <out.json>");
    let wc = tk::Builder::default().script("lines.py").script("nicklist.py").start().expect("weechat-headless not available");
    let ep = Endpoint::parse(&wc.url()).unwrap();
    let params = http::handshake(&ep, &HashAlgo::ALL).await.unwrap();
    let (conn, mut rx) = Connection::connect(&ep, &params, &Credentials::new(tk::PASSWORD)).await.unwrap();

    wc.command("/buffer add #rust");
    wc.command("/buffer add bob");
    // A buffer left out of the sync's lines, loaded later (and its older lines after that).
    wc.command("/buffer add later");
    for i in 0..30 {
        wc.command(&format!("/tk_print core.later notify_message,nick_alice,irc_privmsg,log1 alice earlier {i}"));
    }
    wc.command("/print setup-done");
    let mut model = Model::with_max_lines(MAX_LINES);
    let mut deltas = Vec::new();
    // Let the setup commands run before the initial sync.
    tokio::time::sleep(Duration::from_millis(300)).await;
    let eager = Eager { first: 0, names: ["core.weechat", "core.#rust", "core.bob"].map(String::from).to_vec(), ..Eager::default() };
    let (buffers, hotlist) = conn.sync(LINES, Colors::Weechat, Some(&eager)).await.unwrap();
    let version = conn.version().await.ok();
    deltas.push(model.reset(version, &buffers, &hotlist, LINES));

    let steps: &[&str] = &[
        "/buffer set title Welcome to \x02#rust\x02 — https://www.rust-lang.org",
        "/tk_print core.#rust irc_join,nick_alice,log4 - alice has joined",
        "/tk_print core.#rust irc_join,nick_bob,log4 - bob has joined",
        "/tk_print core.#rust irc_quit,nick_dave,log4 - dave has quit",
        "/tk_print core.#rust notify_message,nick_alice,irc_privmsg,log1 alice hi \x0304red\x03 and \x02bold\x02",
        "/tk_print core.#rust notify_message,nick_alice,irc_privmsg,log1 alice second line",
        "/tk_print core.#rust notify_highlight,nick_bob,irc_privmsg,log1 bob ping me https://weechat.org/doc",
        "/tk_print core.#rust notify_message,nick_me,irc_privmsg,self_msg,no_highlight,log1 me answer",
        "/tk_print core.#rust irc_action,notify_message,nick_alice,log1 * alice waves",
        "/tk_print core.bob notify_private,nick_bob,irc_privmsg,log1 bob psst",
        "/tk_nick #rust group 000|o",
        "/tk_nick #rust group 001|v",
        "/tk_nick #rust add alice 000|o",
        "/tk_nick #rust add bob 001|v",
        "/tk_nick #rust add carol",
        "/tk_nick #rust add dave",
        "/tk_nick #rust prefix bob +",
        "/tk_nick #rust remove dave",
    ];
    for s in steps {
        if s.starts_with("/buffer set") {
            wc.input("core.#rust", s);
        } else {
            wc.command(s);
        }
    }
    wc.command("/print marker-1");
    drain(&mut model, &mut rx, "marker-1", &mut deltas).await;
    wc.command("/buffer add scratch");
    wc.command("/print marker-1b");
    drain(&mut model, &mut rx, "marker-1b", &mut deltas).await;
    wc.input("core.scratch", "/buffer move 1");
    wc.command("/print marker-2");
    drain(&mut model, &mut rx, "marker-2", &mut deltas).await;
    wc.input("core.scratch", "/buffer close");
    wc.command("/print marker-3");
    drain(&mut model, &mut rx, "marker-3", &mut deltas).await;
    wc.command("/print marker-4");
    drain(&mut model, &mut rx, "marker-4", &mut deltas).await;

    // More lines than kept: the oldest are trimmed. Then the buffer is cleared.
    wc.command("/buffer add busy");
    for i in 0..MAX_LINES + 5 {
        wc.command(&format!("/tk_print core.busy notify_message,nick_bob,irc_privmsg,log1 bob busy {i}"));
    }
    wc.command("/print marker-5");
    drain(&mut model, &mut rx, "marker-5", &mut deltas).await;
    wc.input("core.busy", "/buffer clear");
    // A nick group goes, with its nicks (not in #rust: the UI's tests read its nicklist).
    wc.command("/tk_nick busy group 002|x");
    wc.command("/tk_nick busy add erin 002|x");
    wc.command("/tk_nick busy ungroup 002|x");
    wc.command("/print marker-6");
    drain(&mut model, &mut rx, "marker-6", &mut deltas).await;

    // What the app does besides applying events: a line's `displayed` fetched again after a
    // /filter, a buffer's lines loaded when it is shown, older lines, and the gap marked
    // after a time away.
    let bob = model.find_by_name("core.bob").expect("bob");
    let mut fetched = conn.lines(bob, -3, Colors::Weechat).await.unwrap();
    fetched.last_mut().expect("a line").displayed = false;
    deltas.extend(model.refresh_displayed(bob, &fetched));
    let later = model.find_by_name("core.later").expect("later");
    let full = conn.buffer(later, -10, true, Colors::Weechat).await.unwrap();
    deltas.extend(model.load_buffer(&full, -10));
    let older = conn.lines(later, -30, Colors::Weechat).await.unwrap();
    deltas.extend(model.prepend_lines(later, &older, 30));
    let after = older.get(20).map_or(0, |l| l.date.timestamp_millis());
    deltas.extend(model.set_away(later, Away { after, complete: true }));

    let fixture = json!({
        "deltas": deltas,
        "final": { "order": model.buffer_ids(), "buffers": model.snapshots() },
    });
    std::fs::write(&out_path, serde_json::to_string_pretty(&fixture).unwrap()).unwrap();
    eprintln!("wrote {} deltas to {out_path}", fixture["deltas"].as_array().unwrap().len());
}
