//! The model's hot path: lines and nicks applied, and colour codes parsed.
//!
//!   cargo bench -p weechat-model

use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};
use weechat_api::{Buffer, Event, Line, Nick};
use weechat_model::search::{SearchLine, SearchQuery, search};
use weechat_model::{LineView, Model, color};

fn model() -> Model {
    let mut model = Model::new();
    let buffer = Buffer { id: 1, name: "irc.libera.#rust".into(), number: 1, lines: Some(vec![]), ..Buffer::default() };
    model.reset(None, &[buffer], &[], -300);
    model
}

fn line(id: i64) -> Line {
    Line {
        id,
        date: chrono::DateTime::from_timestamp(1_700_000_000 + id, 0).unwrap(),
        notify_level: 1,
        prefix: "\u{19}F05alice".into(),
        message: format!("message {id} with a link https://example.org/{id} and some \u{19}F04colour\u{1c} in it"),
        tags: vec!["irc_privmsg".into(), "notify_message".into(), "nick_alice".into(), "log1".into()],
        ..Line::default()
    }
}

fn apply(c: &mut Criterion) {
    let lines: Vec<Event> = (0..4000).map(|id| Event::LineAdded { buffer_id: 1, line: Box::new(line(id)) }).collect();
    c.bench_function("apply 4000 lines to one buffer", |b| {
        b.iter_batched(
            model,
            |mut m| {
                for ev in &lines {
                    black_box(m.apply(ev));
                }
            },
            criterion::BatchSize::LargeInput,
        )
    });
    let nicks: Vec<Event> = (0..5000)
        .map(|id| Event::NickAdded { buffer_id: 1, nick: Box::new(Nick { id, name: format!("nick{id}"), visible: true, ..Nick::default() }) })
        .collect();
    c.bench_function("apply 5000 nicks", |b| {
        b.iter_batched(
            model,
            |mut m| {
                for ev in &nicks {
                    black_box(m.apply(ev));
                }
            },
            criterion::BatchSize::LargeInput,
        )
    });
    // A free buffer (a /list, fset) of 2000 rows, 500 more printed between them.
    let free = || {
        let mut m = Model::new();
        let rows = (0..2000).map(|y| Line { id: y * 2, y: (y * 2) as i32, ..line(y * 2) }).collect();
        let buffer = Buffer { id: 1, name: "fset.fset".into(), kind: weechat_api::BufferType::Free, lines: Some(rows), ..Buffer::default() };
        m.reset(None, &[buffer], &[], -300);
        m
    };
    let between: Vec<Event> =
        (0..500).map(|i| 1001 + i * 2).map(|y| Event::LineAdded { buffer_id: 1, line: Box::new(Line { id: y, y: y as i32, ..line(y) }) }).collect();
    c.bench_function("print 500 rows between 2000 of a free buffer", |b| {
        b.iter_batched(
            free,
            |mut m| {
                for ev in &between {
                    black_box(m.apply(ev));
                }
            },
            criterion::BatchSize::LargeInput,
        )
    });
    // A netsplit: 2000 members, 1500 of them quitting.
    let joined: Vec<Event> = (0..2000)
        .map(|id| Event::NickAdded { buffer_id: 1, nick: Box::new(Nick { id, name: format!("nick{id}"), visible: true, ..Nick::default() }) })
        .collect();
    let split: Vec<Event> =
        (0..1500).map(|id| Event::NickRemoving { buffer_id: 1, nick: Box::new(Nick { id: id * 4 / 3, ..Nick::default() }) }).collect();
    c.bench_function("1500 of 2000 nicks quitting", |b| {
        b.iter_batched(
            || {
                let mut m = model();
                for ev in &joined {
                    m.apply(ev);
                }
                m
            },
            |mut m| {
                for ev in &split {
                    black_box(m.apply(ev));
                }
            },
            criterion::BatchSize::LargeInput,
        )
    });
}

fn colours(c: &mut Criterion) {
    // 200 characters of text with 20 colour codes.
    let text: String = (0..20).map(|i| format!("\u{19}F{:02}word{i:02} {}", i % 16, "x".repeat(4))).collect();
    c.bench_function("parse a line of 200 characters with 20 colour codes", |b| b.iter(|| color::parse(black_box(&text))));
    // A URL followed by closing parentheses (anyone in a channel can send one).
    let parens = format!("see http://x.org/a_(b){}", ")".repeat(2000));
    c.bench_function("find the URL of a line ending in 2000 closing parentheses", |b| b.iter(|| color::find_urls(black_box(&parens))));
    // 64 KB: 500 URLs and 500 channels, a colour change every few words.
    let crowded: String =
        (0..500).map(|i| format!("\u{19}F{:02}see https://example.org/{i} and #chan{i}, then words {} ", i % 16, "y".repeat(80))).collect();
    assert!(crowded.len() > 60_000);
    c.bench_function("parse a 64 KB line with 500 URLs and 500 channels", |b| b.iter(|| color::parse(black_box(&crowded))));
}

fn searching(c: &mut Criterion) {
    // 20,000 lines as fetched for a search (colours stripped by WeeChat).
    let fetched: Vec<Line> = (0..20_000)
        .map(|id| Line { message: format!("message {id} about Rust, https://example.org/{id} and #chan{id} in it"), ..line(id) })
        .collect();
    c.bench_function("make 20000 search lines from fetched lines", |b| b.iter(|| fetched.iter().map(SearchLine::from_line).collect::<Vec<_>>()));
    let lines: Vec<SearchLine> = fetched.iter().map(|l| SearchLine::from_view(&LineView::from_line(l))).collect();
    let q = |text: &str| SearchQuery { text: text.into(), ..SearchQuery::default() };
    c.bench_function("search 20000 lines for a word found nowhere", |b| b.iter(|| search(lines.iter(), black_box(&q("python")))));
    c.bench_function("search 20000 lines for a word in each (2000 hits)", |b| {
        b.iter(|| search(lines.iter(), black_box(&SearchQuery { limit: 2000, ..q("rust") })))
    });
    let nick = SearchQuery { nick: Some("ALICE".into()), limit: 2000, ..q("") };
    c.bench_function("search 20000 lines for a nick's (2000 hits)", |b| b.iter(|| search(lines.iter(), black_box(&nick))));
}

criterion_group!(benches, apply, colours, searching);
criterion_main!(benches);
