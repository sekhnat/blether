//! Frames read from the relay: a full sync's answer, and line events.
//!
//!   cargo bench -p weechat-api --bench frames

use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};
use weechat_api::connection::decode;
use weechat_api::event::Event;
use weechat_api::{Buffer, Line};

fn line(id: i64) -> Line {
    Line {
        id,
        date: chrono::DateTime::from_timestamp(1_700_000_000 + id, 0).unwrap(),
        date_printed: chrono::DateTime::from_timestamp(1_700_000_000 + id, 0).unwrap(),
        displayed: true,
        notify_level: 1,
        prefix: "\u{19}F05alice".into(),
        message: format!("message {id} with a link https://example.org/{id} and some \u{19}F04colour\u{1c} in it"),
        tags: vec!["irc_privmsg".into(), "notify_message".into(), "nick_alice".into(), "log1".into()],
        ..Line::default()
    }
}

/// The answer to `GET /api/buffers?lines=-100`: 200 buffers of 100 lines (about 5 MB).
fn sync_answer() -> String {
    let buffers: Vec<Buffer> = (0..200)
        .map(|b| Buffer {
            id: 1_000 + b,
            name: format!("irc.libera.#chan{b}"),
            short_name: format!("#chan{b}"),
            number: b as i32 + 1,
            title: "A channel about things".into(),
            lines: Some((0..100).map(|i| line(b * 1000 + i)).collect()),
            ..Buffer::default()
        })
        .collect();
    let body = serde_json::to_string(&buffers).unwrap();
    format!(r#"{{"code":200,"message":"OK","request":"GET /api/buffers","request_id":"7","body_type":"buffers","body":{body}}}"#)
}

fn frames(c: &mut Criterion) {
    let answer = sync_answer();
    assert!(answer.len() > 4_000_000, "{}", answer.len());
    c.bench_function("read a 5 MB sync answer into buffers", |b| {
        b.iter(|| {
            let frame = decode(black_box(&answer)).pop().unwrap();
            let buffers: Vec<Buffer> = frame.body().unwrap();
            buffers
        })
    });
    let event = format!(
        r#"{{"code":0,"message":"","event_name":"buffer_line_added","buffer_id":1000,"body_type":"line","body":{}}}"#,
        serde_json::to_string(&line(1)).unwrap()
    );
    c.bench_function("read a line event", |b| b.iter(|| Event::from_frame(decode(black_box(&event)).pop().unwrap()).unwrap()));
}

criterion_group!(benches, frames);
criterion_main!(benches);
