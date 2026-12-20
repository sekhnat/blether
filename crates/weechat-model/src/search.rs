//! Message search over a buffer's lines (spec ergonomics-and-history G15). The relay has no
//! search: the lines are fetched (every line WeeChat holds) and matched here.

use std::borrow::Cow;

use serde::{Deserialize, Serialize};

use crate::{LineView, color};
use weechat_api::{Line, LineId};

/// What search reads of a line.
pub trait Searchable {
    fn id(&self) -> LineId;
    fn date(&self) -> i64;
    fn nick(&self) -> Option<&str>;
    fn displayed(&self) -> bool;
    fn highlight(&self) -> bool;
    /// The message without colours.
    fn text(&self) -> Cow<'_, str>;
}

impl Searchable for LineView {
    fn id(&self) -> LineId {
        self.id
    }
    fn date(&self) -> i64 {
        self.date
    }
    fn nick(&self) -> Option<&str> {
        self.nick.as_deref()
    }
    fn displayed(&self) -> bool {
        self.displayed
    }
    fn highlight(&self) -> bool {
        self.highlight
    }
    fn text(&self) -> Cow<'_, str> {
        Cow::Owned(self.plain_text())
    }
}

/// A line as search keeps it: what it reads, and the text without colours (a fraction of a
/// [`LineView`]'s size).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchLine {
    pub id: LineId,
    pub date: i64,
    pub nick: Option<String>,
    pub displayed: bool,
    pub highlight: bool,
    pub text: String,
}

impl SearchLine {
    pub fn from_view(l: &LineView) -> SearchLine {
        SearchLine { id: l.id, date: l.date, nick: l.nick.clone(), displayed: l.displayed, highlight: l.highlight, text: l.plain_text() }
    }

    /// A line as WeeChat sends it (or the history keeps it), without making a [`LineView`]:
    /// its colours (if any) stripped, its links not looked for.
    pub fn from_line(l: &Line) -> SearchLine {
        SearchLine {
            id: l.id,
            date: l.date.timestamp_millis(),
            nick: l.nick().map(str::to_owned),
            displayed: l.displayed,
            highlight: l.highlight,
            text: color::strip(&l.message),
        }
    }

    /// About the memory it takes.
    pub fn bytes(&self) -> usize {
        std::mem::size_of::<SearchLine>() + self.text.len() + self.nick.as_ref().map_or(0, String::len)
    }
}

impl Searchable for SearchLine {
    fn id(&self) -> LineId {
        self.id
    }
    fn date(&self) -> i64 {
        self.date
    }
    fn nick(&self) -> Option<&str> {
        self.nick.as_deref()
    }
    fn displayed(&self) -> bool {
        self.displayed
    }
    fn highlight(&self) -> bool {
        self.highlight
    }
    fn text(&self) -> Cow<'_, str> {
        Cow::Borrowed(&self.text)
    }
}

/// What to look for. An empty `text` matches every line the other conditions keep (a nick's
/// lines, or every mention); with no text and no condition there is nothing to find.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SearchQuery {
    pub text: String,
    pub match_case: bool,
    /// Only lines by this nick (case-insensitive).
    pub nick: Option<String>,
    /// Only lines that mentioned the user (highlights).
    pub mentions_only: bool,
    /// Only lines from this date on (ms since the epoch).
    pub since_ms: Option<i64>,
    /// At most this many hits (0 = no limit).
    pub limit: usize,
}

impl SearchQuery {
    fn is_empty(&self) -> bool {
        self.text.trim().is_empty() && self.nick.as_deref().is_none_or(|n| n.trim().is_empty()) && !self.mentions_only
    }
}

/// A matching line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct Hit {
    pub line_id: LineId,
    pub date: i64,
    pub nick: Option<String>,
    /// The message text, cut around the first match (at most [`SNIPPET_CHARS`] characters,
    /// with `…` where cut).
    pub snippet: String,
    /// Matches in the snippet: start and end, in characters (Unicode scalar values, as
    /// `Array.from` counts them in the page, not UTF-16 units).
    pub ranges: Vec<(usize, usize)>,
    pub highlight: bool,
}

/// Longest snippet, in characters.
pub const SNIPPET_CHARS: usize = 160;
/// Characters kept before the first match when the text is cut.
const BEFORE: usize = 40;

/// Lines matching `q`, newest first. `lines` are oldest first, as a buffer holds them.
pub fn search<'a, L: Searchable + 'a>(lines: impl DoubleEndedIterator<Item = &'a L>, q: &SearchQuery) -> Vec<Hit> {
    if q.is_empty() {
        return Vec::new();
    }
    let wanted = q.text.trim();
    let needle: Vec<char> = wanted.chars().collect();
    let nick = q.nick.as_deref().map(str::trim).filter(|n| !n.is_empty()).map(str::to_lowercase);
    let mut hits = Vec::new();
    for l in lines.rev() {
        if !l.displayed()
            || (q.mentions_only && !l.highlight())
            || q.since_ms.is_some_and(|s| l.date() < s)
            || nick.as_deref().is_some_and(|n| !l.nick().is_some_and(|by| same_nick(by, n)))
        {
            continue;
        }
        let text = l.text();
        // ASCII both (most of IRC): bytes are characters, compared as they are.
        let (snippet, ranges) = if wanted.is_ascii() && text.is_ascii() {
            let found = find_all_ascii(text.as_bytes(), wanted.as_bytes(), q.match_case);
            if !needle.is_empty() && found.is_empty() {
                continue;
            }
            snippet_ascii(&text, &found)
        } else {
            let text: Vec<char> = text.chars().collect();
            let found = find_all(&text, &needle, q.match_case);
            if !needle.is_empty() && found.is_empty() {
                continue;
            }
            snippet(&text, &found)
        };
        hits.push(Hit { line_id: l.id(), date: l.date(), nick: l.nick().map(str::to_owned), snippet, ranges, highlight: l.highlight() });
        if q.limit > 0 && hits.len() >= q.limit {
            break;
        }
    }
    hits
}

/// `nick` is the lowercase of what was asked for.
fn same_nick(by: &str, nick: &str) -> bool {
    if by.is_ascii() && nick.is_ascii() { by.eq_ignore_ascii_case(nick) } else { by.to_lowercase() == nick }
}

/// [`find_all`] for ASCII text and needle: the same matches, in bytes (which are characters).
fn find_all_ascii(hay: &[u8], needle: &[u8], match_case: bool) -> Vec<(usize, usize)> {
    let mut found = Vec::new();
    if needle.is_empty() || needle.len() > hay.len() {
        return found;
    }
    let mut i = 0;
    while i + needle.len() <= hay.len() {
        let here = &hay[i..i + needle.len()];
        if if match_case { here == needle } else { here.eq_ignore_ascii_case(needle) } {
            found.push((i, i + needle.len()));
            i += needle.len();
        } else {
            i += 1;
        }
    }
    found
}

/// [`snippet`] for ASCII text.
fn snippet_ascii(text: &str, found: &[(usize, usize)]) -> (String, Vec<(usize, usize)>) {
    if text.len() <= SNIPPET_CHARS {
        return (text.to_owned(), found.to_vec());
    }
    let first = found.first().map_or(0, |r| r.0);
    let start = first.saturating_sub(BEFORE).min(text.len() - SNIPPET_CHARS);
    let end = start + SNIPPET_CHARS;
    let lead = usize::from(start > 0);
    let mut s: String = if start > 0 { "…".into() } else { String::new() };
    s.push_str(&text[start..end]);
    if end < text.len() {
        s.push('…');
    }
    (s, cut(found, start, end, lead))
}

/// Matches seen in the window `start..end` of a text, moved past `lead` characters: one
/// longer than the window, or crossing its edge, is marked as far as it shows.
fn cut(found: &[(usize, usize)], start: usize, end: usize, lead: usize) -> Vec<(usize, usize)> {
    found
        .iter()
        .filter(|r| r.0 < end && r.1 > start)
        .map(|r| (r.0.max(start) - start + lead, r.1.min(end) - start + lead))
        .collect()
}

fn same(a: char, b: char, match_case: bool) -> bool {
    a == b || (!match_case && a.to_lowercase().eq(b.to_lowercase()))
}

/// Non-overlapping matches of `needle` in `hay`, in characters.
fn find_all(hay: &[char], needle: &[char], match_case: bool) -> Vec<(usize, usize)> {
    let mut found = Vec::new();
    if needle.is_empty() || needle.len() > hay.len() {
        return found;
    }
    let mut i = 0;
    while i + needle.len() <= hay.len() {
        if needle.iter().enumerate().all(|(k, &n)| same(hay[i + k], n, match_case)) {
            found.push((i, i + needle.len()));
            i += needle.len();
        } else {
            i += 1;
        }
    }
    found
}

/// The text cut around the first match, and the matches moved into it.
fn snippet(text: &[char], found: &[(usize, usize)]) -> (String, Vec<(usize, usize)>) {
    if text.len() <= SNIPPET_CHARS {
        return (text.iter().collect(), found.to_vec());
    }
    let first = found.first().map_or(0, |r| r.0);
    let start = first.saturating_sub(BEFORE).min(text.len() - SNIPPET_CHARS);
    let end = start + SNIPPET_CHARS;
    let lead = usize::from(start > 0);
    let mut s: String = if start > 0 { "…".into() } else { String::new() };
    s.extend(&text[start..end]);
    if end < text.len() {
        s.push('…');
    }
    (s, cut(found, start, end, lead))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::Span;

    /// A search longer than the snippet (a pasted sentence) is still marked in it, as far
    /// as it shows; so is a match crossing the snippet's end.
    #[test]
    fn a_match_longer_than_the_snippet_is_marked_as_far_as_it_shows() {
        let long = "word ".repeat(60);
        for text in [format!("start {long}end"), format!("stärt {long}end")] {
            let lines = [line(1, 0, "a", &text, false)];
            let hits = search(lines.iter(), &SearchQuery { text: long.trim().into(), limit: 10, ..SearchQuery::default() });
            assert_eq!(hits.len(), 1);
            let snippet: Vec<char> = hits[0].snippet.chars().collect();
            assert_eq!(hits[0].ranges.len(), 1, "{text}");
            let (a, b) = hits[0].ranges[0];
            assert!(b - a > 100 && b <= snippet.len(), "{:?} of {}", hits[0].ranges, snippet.len());
            assert!(snippet[a..b].iter().collect::<String>().starts_with("word word"));
        }
    }

    fn line(id: LineId, date: i64, nick: &str, text: &str, highlight: bool) -> SearchLine {
        SearchLine { id, date, nick: Some(nick.into()), displayed: true, highlight, text: text.into() }
    }

    fn view(id: LineId, date: i64, nick: &str, text: &str, highlight: bool) -> LineView {
        LineView {
            id,
            y: -1,
            date,
            displayed: true,
            highlight,
            notify_level: 1,
            prefix: vec![],
            message: vec![Span { text: text.into(), ..Span::default() }],
            tags: vec![],
            nick: Some(nick.into()),
            self_msg: false,
            event: false,
        }
    }

    fn q(text: &str) -> SearchQuery {
        SearchQuery { text: text.into(), ..SearchQuery::default() }
    }

    fn ids(hits: &[Hit]) -> Vec<LineId> {
        hits.iter().map(|h| h.line_id).collect()
    }

    #[test]
    fn matches_newest_first_with_conditions() {
        let lines = [
            line(1, 100, "alice", "Rust is nice", false),
            line(2, 200, "bob", "I prefer rust too", true),
            line(3, 300, "Alice", "nothing here", false),
            SearchLine { displayed: false, ..line(4, 400, "bob", "rust hidden", false) },
        ];
        assert_eq!(ids(&search(lines.iter(), &q("rust"))), [2, 1]);
        assert_eq!(ids(&search(lines.iter(), &SearchQuery { match_case: true, ..q("Rust") })), [1]);
        assert_eq!(ids(&search(lines.iter(), &SearchQuery { nick: Some("ALICE".into()), ..q("") })), [3, 1]);
        assert_eq!(ids(&search(lines.iter(), &SearchQuery { mentions_only: true, ..q("") })), [2]);
        assert_eq!(ids(&search(lines.iter(), &SearchQuery { since_ms: Some(150), ..q("rust") })), [2]);
        assert_eq!(ids(&search(lines.iter(), &SearchQuery { limit: 1, ..q("rust") })), [2]);
        assert!(search(lines.iter(), &q("  ")).is_empty(), "nothing asked, nothing found");
        assert!(search(lines.iter(), &q("python")).is_empty());
    }

    #[test]
    fn marks_every_match_in_characters() {
        let hits = search([line(1, 1, "a", "héé rust, RUST and rust", false)].iter(), &q("rust"));
        assert_eq!(hits[0].ranges, [(4, 8), (10, 14), (19, 23)]);
        let chars: Vec<char> = hits[0].snippet.chars().collect();
        assert_eq!(chars[4..8].iter().collect::<String>(), "rust");
    }

    #[test]
    fn cuts_long_text_around_the_first_match() {
        let long = format!("{}needle{}", "é".repeat(300), "x".repeat(300));
        let hit = &search([line(1, 1, "a", &long, false)].iter(), &q("NEEDLE"))[0];
        let chars: Vec<char> = hit.snippet.chars().collect();
        assert_eq!(chars.len(), SNIPPET_CHARS + 2, "with … at both ends");
        assert_eq!((chars[0], chars[chars.len() - 1]), ('…', '…'));
        let (a, b) = hit.ranges[0];
        assert_eq!(chars[a..b].iter().collect::<String>(), "needle");
        assert_eq!(a, BEFORE + 1);
        // A match near the end keeps the snippet full length.
        let end = format!("{}needle", "x".repeat(400));
        let hit = &search([line(1, 1, "a", &end, false)].iter(), &q("needle"))[0];
        let chars: Vec<char> = hit.snippet.chars().collect();
        assert_eq!((chars.len(), chars[0]), (SNIPPET_CHARS + 1, '…'));
        assert_eq!(hit.ranges, [(SNIPPET_CHARS + 1 - 6, SNIPPET_CHARS + 1)]);
    }

    #[test]
    fn a_line_view_and_its_search_line_are_found_alike() {
        let views = [view(1, 100, "alice", "Rust is \u{1F980} fun", false), view(2, 200, "bob", "me: rust!", true)];
        let lines: Vec<SearchLine> = views.iter().map(SearchLine::from_view).collect();
        for query in [q("rust"), SearchQuery { mentions_only: true, ..q("") }, SearchQuery { nick: Some("alice".into()), ..q("") }] {
            assert_eq!(search(views.iter(), &query), search(lines.iter(), &query));
        }
        assert!(lines[0].bytes() > lines[0].text.len());
    }

    #[test]
    fn ascii_text_is_matched_and_cut_as_any_other() {
        let words = ["Rust", "rust", "RUST", "ru", "st", " ", "rustrust", "a", "x".repeat(70).leak()];
        for seed in 0..3000usize {
            let mut r = seed.wrapping_mul(2_654_435_761) | 1;
            let mut next = || {
                r ^= r << 13;
                r ^= r >> 7;
                r ^= r << 17;
                r
            };
            let text: String = (0..next() % 14).map(|_| words[next() % words.len()]).collect();
            let needle = ["rust", "RuSt", "st", "x", "rr", "t r"][next() % 6];
            let case = next() % 2 == 0;
            let chars: Vec<char> = text.chars().collect();
            let n: Vec<char> = needle.chars().collect();
            let found = find_all_ascii(text.as_bytes(), needle.as_bytes(), case);
            assert_eq!(found, find_all(&chars, &n, case), "{text:?} {needle:?}");
            assert_eq!(snippet_ascii(&text, &found), snippet(&chars, &found), "{text:?}");
        }
    }

    #[test]
    fn a_line_is_searched_as_its_view_is() {
        let l = Line {
            id: 7,
            date: chrono::DateTime::from_timestamp(1_700_000_000, 0).unwrap(),
            displayed: true,
            highlight: true,
            message: "\u{19}F05see\u{1c} https://x.org #chan".into(),
            tags: vec!["nick_alice".into()],
            ..Line::default()
        };
        assert_eq!(SearchLine::from_line(&l), SearchLine::from_view(&LineView::from_line(&l)));
    }
}
