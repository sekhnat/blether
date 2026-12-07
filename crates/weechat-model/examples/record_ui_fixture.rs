//! Record the delta stream produced by the model while driving a real weechat-headless,
//! plus the model's final snapshot. The UI's TypeScript reducer is tested against it
//! (ui/src/lib/store.test.ts): applying the deltas must reproduce the Rust state.
//!
//! cargo run -p weechat-model --example record_ui_fixture -- ui/src/lib/fixtures/session.json

use std::time::Duration;

use serde_json::json;
use weechat_api::connection::Incoming;
use weechat_api::*;
use weechat_model::{Delta, Model};
use weechat_testkit as tk;

const LINES: i32 = -1000;

async fn drain(model: &mut Model, rx: &mut tokio::sync::mpsc::UnboundedReceiver<Incoming>, marker: &str, out: &mut Vec<Delta>) {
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
    wc.command("/print setup-done");
    let mut model = Model::new();
    let mut deltas = Vec::new();
    // Let the setup commands run before the initial sync.
    tokio::time::sleep(Duration::from_millis(300)).await;
    let buffers = conn.initial_sync(LINES, Colors::Weechat).await.unwrap();
    let version = conn.version().await.ok();
    deltas.push(model.reset(version, &buffers, &conn.hotlist().await.unwrap_or_default(), LINES));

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

    let fixture = json!({
        "deltas": deltas,
        "final": { "order": model.buffer_ids(), "buffers": model.snapshots() },
    });
    std::fs::write(&out_path, serde_json::to_string_pretty(&fixture).unwrap()).unwrap();
    eprintln!("wrote {} deltas to {out_path}", fixture["deltas"].as_array().unwrap().len());
}
