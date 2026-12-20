//! Properties of `Model::apply` over generated event sequences: lines, ids out of order at
//! times, repeated events, line changes, nicks and cleared buffers. The page's reducer is
//! checked against sequences generated here (`write_sessions_for_the_page`, which writes
//! ui/src/lib/fixtures/random-sessions.json for ui/src/lib/store.test.ts).

use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, RngAlgorithm, TestRng, TestRunner};
use serde_json::json;
use weechat_api::event::BufferChange;
use weechat_api::{Buffer, BufferId, Event, Line, LineId, Nick};
use weechat_model::{Delta, Model};

/// Lines kept per buffer here, to trim often.
const MAX: usize = 25;
const BUFFERS: [BufferId; 2] = [10, 20];

#[derive(Debug, Clone)]
enum Op {
    /// A line, its id this far from the next one (below 1: an id already used).
    Line {
        buffer: usize,
        step: i64,
        highlight: bool,
        level: i8,
    },
    /// The last line sent again.
    Repeat,
    /// A line's data changed (shown or hidden), by how far back it is.
    Change {
        buffer: usize,
        back: i64,
        displayed: bool,
    },
    NickAdded {
        buffer: usize,
        nick: i64,
    },
    NickRemoved {
        buffer: usize,
        nick: i64,
    },
    Cleared {
        buffer: usize,
    },
}

fn op() -> impl Strategy<Value = Op> {
    let buffer = 0..BUFFERS.len();
    prop_oneof![
        8 => (buffer.clone(), prop_oneof![9 => Just(1i64), 1 => -4i64..=0, 1 => 2i64..5], any::<bool>(), -1i8..4)
            .prop_map(|(buffer, step, highlight, level)| Op::Line { buffer, step, highlight, level }),
        1 => Just(Op::Repeat),
        1 => (buffer.clone(), 0i64..6, any::<bool>()).prop_map(|(buffer, back, displayed)| Op::Change { buffer, back, displayed }),
        2 => (buffer.clone(), 1i64..6).prop_map(|(buffer, nick)| Op::NickAdded { buffer, nick }),
        1 => (buffer.clone(), 1i64..6).prop_map(|(buffer, nick)| Op::NickRemoved { buffer, nick }),
        1 => buffer.prop_map(|buffer| Op::Cleared { buffer }),
    ]
}

fn new_buffer(id: BufferId) -> Buffer {
    Buffer { id, name: format!("core.b{id}"), short_name: format!("b{id}"), number: id as i32, lines: Some(vec![]), ..Buffer::default() }
}

fn line(id: LineId, highlight: bool, level: i8, displayed: bool) -> Line {
    Line {
        id,
        date: chrono::DateTime::from_timestamp(1_700_000_000 + id, 0).unwrap(),
        displayed,
        highlight,
        notify_level: level,
        prefix: "alice".into(),
        message: format!("line {id}"),
        tags: vec!["irc_privmsg".into(), "nick_alice".into()],
        ..Line::default()
    }
}

fn nick(id: i64) -> Nick {
    Nick { id, name: format!("nick{id}"), visible: true, ..Nick::default() }
}

/// The events of a sequence of operations.
fn events(ops: &[Op]) -> Vec<Event> {
    let mut next = [1i64; BUFFERS.len()];
    let mut last: Option<Event> = None;
    let mut out = Vec::new();
    for op in ops {
        let ev = match op {
            Op::Line { buffer, step, highlight, level } => {
                let id = (next[*buffer] + step - 1).max(0);
                next[*buffer] = next[*buffer].max(id + 1);
                let ev = Event::LineAdded { buffer_id: BUFFERS[*buffer], line: Box::new(line(id, *highlight, *level, true)) };
                last = Some(ev.clone());
                ev
            }
            Op::Repeat => match &last {
                Some(ev) => ev.clone(),
                None => continue,
            },
            Op::Change { buffer, back, displayed } => {
                let id = (next[*buffer] - 1 - back).max(0);
                Event::LineDataChanged { buffer_id: BUFFERS[*buffer], line: Box::new(line(id, false, 1, *displayed)) }
            }
            Op::NickAdded { buffer, nick: n } => Event::NickAdded { buffer_id: BUFFERS[*buffer], nick: Box::new(nick(*n)) },
            Op::NickRemoved { buffer, nick: n } => Event::NickRemoving { buffer_id: BUFFERS[*buffer], nick: Box::new(nick(*n)) },
            Op::Cleared { buffer } => {
                Event::BufferChanged { change: BufferChange::Cleared, buffer: Box::new(Buffer { lines: None, ..new_buffer(BUFFERS[*buffer]) }) }
            }
        };
        out.push(ev);
    }
    out
}

fn start() -> (Model, Delta) {
    let mut model = Model::with_max_lines(MAX);
    let buffers: Vec<Buffer> = BUFFERS.iter().map(|id| new_buffer(*id)).collect();
    let reset = model.reset(None, &buffers, &[], -300);
    (model, reset)
}

proptest! {
    #![proptest_config(Config { cases: 512, ..Config::default() })]

    #[test]
    fn lines_stay_in_order_and_bounded_and_repeats_change_nothing(ops in prop::collection::vec(op(), 0..120)) {
        let (mut model, _) = start();
        for ev in events(&ops) {
            let before = model.snapshots();
            let deltas = model.apply(&ev);
            for b in model.snapshots() {
                let ids: Vec<LineId> = b.lines.iter().map(|l| l.id).collect();
                prop_assert!(ids.windows(2).all(|w| w[0] < w[1]), "lines out of order or repeated in {}: {ids:?}", b.meta.name);
                prop_assert!(b.lines.len() <= MAX, "{} lines kept", b.lines.len());
            }
            // A line already held: nothing changes.
            if let Event::LineAdded { buffer_id, line } = &ev
                && before.iter().any(|b| b.meta.id == *buffer_id && b.lines.iter().any(|l| l.id == line.id))
            {
                prop_assert!(deltas.is_empty(), "{deltas:?}");
                prop_assert_eq!(&model.snapshots(), &before);
            }
        }
    }
}

/// Sequences for the page's reducer: their deltas, and the model's buffers after them. Run
/// after a change to the model or to the generator, and commit the file:
///
///   cargo test -p weechat-model --test apply_props -- --ignored
#[test]
#[ignore]
fn write_sessions_for_the_page() {
    let mut runner = TestRunner::new_with_rng(Config::default(), TestRng::deterministic_rng(RngAlgorithm::ChaCha));
    let sessions: Vec<_> = (0..10)
        .map(|_| {
            let ops = prop::collection::vec(op(), 30..60).new_tree(&mut runner).unwrap().current();
            let (mut model, reset) = start();
            let mut deltas = vec![reset];
            for ev in events(&ops) {
                deltas.extend(model.apply(&ev));
            }
            json!({ "deltas": deltas, "final": { "order": model.buffer_ids(), "buffers": model.snapshots() } })
        })
        .collect();
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../ui/src/lib/fixtures/random-sessions.json");
    std::fs::write(path, serde_json::to_string(&sessions).unwrap() + "\n").unwrap();
}
