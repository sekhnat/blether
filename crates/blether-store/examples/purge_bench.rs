//! How long the history takes to trim, and to read a page while it does: one million lines
//! over 200 buffers and 60 days, of which the oldest 30 days are removed.
//!
//!   cargo run --release -p blether-store --example purge_bench

use std::time::{Duration, Instant};

use blether_store::Store;
use chrono::{DateTime, Utc};
use weechat_api::{Buffer, Line};

const LINES: i64 = 1_000_000;
const BUFFERS: i64 = 200;
const DAYS: i64 = 60;

fn main() {
    let dir = tempfile::tempdir().unwrap();
    let store = std::sync::Arc::new(Store::open(&dir.path().join("history.db")).unwrap());
    let now = DateTime::<Utc>::from_timestamp(1_800_000_000, 0).unwrap();
    let start = now - chrono::Duration::days(DAYS);
    let step = DAYS * 86_400_000_000 / LINES;
    let filled = Instant::now();
    for b in 0..BUFFERS {
        let name = format!("irc.libera.#chan{b}");
        store.write_buffer("p", &Buffer { id: b, name: name.clone(), ..Buffer::default() }, now.timestamp_millis());
        let per = LINES / BUFFERS;
        let lines: Vec<Line> = (0..per)
            .map(|i| {
                let n = i * BUFFERS + b;
                Line {
                    id: n,
                    date: start + chrono::Duration::microseconds(n * step),
                    date_printed: start + chrono::Duration::microseconds(n * step),
                    displayed: true,
                    notify_level: 1,
                    prefix: "\u{19}F05alice".into(),
                    message: format!("message {n} about things, with https://example.org/{n}"),
                    tags: vec!["irc_privmsg".into(), "nick_alice".into(), "log1".into()],
                    ..Line::default()
                }
            })
            .collect();
        for chunk in lines.chunks(1000) {
            store.write_lines("p", &name, chunk);
        }
        store.flush().unwrap();
    }
    println!("{} lines written in {:?}", store.count("p").unwrap(), filled.elapsed());

    // Reading a page of a buffer, as the page does, while the purge runs.
    let reader = {
        let store = store.clone();
        std::thread::spawn(move || {
            let mut worst = Duration::ZERO;
            let mut reads = 0;
            let until = Instant::now() + Duration::from_secs(120);
            while Instant::now() < until {
                let t = Instant::now();
                store.before("p", "irc.libera.#chan7", blether_store::Before::End, 100).unwrap();
                worst = worst.max(t.elapsed());
                reads += 1;
                if STOP.load(std::sync::atomic::Ordering::Relaxed) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            (reads, worst)
        })
    };
    std::thread::sleep(Duration::from_millis(50));
    let t = Instant::now();
    let removed = store.purge(30, now).unwrap();
    let took = t.elapsed();
    STOP.store(true, std::sync::atomic::Ordering::Relaxed);
    let (reads, worst) = reader.join().unwrap();
    println!("purge of 30 days: {removed} lines in {took:?}; {reads} page reads meanwhile, the slowest {worst:?}");
}

static STOP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
