//! Message search over a buffer's lines (spec ergonomics-and-history G15). The relay has no
//! search: the lines are fetched (every line WeeChat holds) and matched here.

use serde::{Deserialize, Serialize};

use crate::LineView;
use weechat_api::LineId;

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
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Hit {
    pub line_id: LineId,
    pub date: i64,
    pub nick: Option<String>,
    /// The message text, cut around the first match (at most [`SNIPPET_CHARS`] characters,
    /// with `…` where cut).
    pub snippet: String,
    /// Matches in the snippet: start and end, in characters.
    pub ranges: Vec<(usize, usize)>,
    pub highlight: bool,
}

/// Longest snippet, in characters.
pub const SNIPPET_CHARS: usize = 160;
/// Characters kept before the first match when the text is cut.
const BEFORE: usize = 40;

/// Lines matching `q`, newest first. `lines` are oldest first, as a buffer holds them.
pub fn search(lines: &[LineView], q: &SearchQuery) -> Vec<Hit> {
    if q.is_empty() {
        return Vec::new();
    }
    let needle: Vec<char> = q.text.trim().chars().collect();
    let nick = q.nick.as_deref().map(str::trim).filter(|n| !n.is_empty()).map(str::to_lowercase);
    let mut hits = Vec::new();
    for l in lines.iter().rev() {
        if !l.displayed
            || (q.mentions_only && !l.highlight)
            || q.since_ms.is_some_and(|s| l.date < s)
            || nick.as_ref().is_some_and(|n| l.nick.as_deref().map(str::to_lowercase).as_ref() != Some(n))
        {
            continue;
        }
        let text: Vec<char> = l.plain_text().chars().collect();
        let found = find_all(&text, &needle, q.match_case);
        if !needle.is_empty() && found.is_empty() {
            continue;
        }
        let (snippet, ranges) = snippet(&text, &found);
        hits.push(Hit { line_id: l.id, date: l.date, nick: l.nick.clone(), snippet, ranges, highlight: l.highlight });
        if q.limit > 0 && hits.len() >= q.limit {
            break;
        }
    }
    hits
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
    let ranges = found
        .iter()
        .filter(|r| r.0 >= start && r.1 <= end)
        .map(|r| (r.0 - start + lead, r.1 - start + lead))
        .collect();
    (s, ranges)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::Span;

    fn line(id: LineId, date: i64, nick: &str, text: &str, highlight: bool) -> LineView {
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
        let lines = vec![
            line(1, 100, "alice", "Rust is nice", false),
            line(2, 200, "bob", "I prefer rust too", true),
            line(3, 300, "Alice", "nothing here", false),
            LineView { displayed: false, ..line(4, 400, "bob", "rust hidden", false) },
        ];
        assert_eq!(ids(&search(&lines, &q("rust"))), [2, 1]);
        assert_eq!(ids(&search(&lines, &SearchQuery { match_case: true, ..q("Rust") })), [1]);
        assert_eq!(ids(&search(&lines, &SearchQuery { nick: Some("ALICE".into()), ..q("") })), [3, 1]);
        assert_eq!(ids(&search(&lines, &SearchQuery { mentions_only: true, ..q("") })), [2]);
        assert_eq!(ids(&search(&lines, &SearchQuery { since_ms: Some(150), ..q("rust") })), [2]);
        assert_eq!(ids(&search(&lines, &SearchQuery { limit: 1, ..q("rust") })), [2]);
        assert!(search(&lines, &q("  ")).is_empty(), "nothing asked, nothing found");
        assert!(search(&lines, &q("python")).is_empty());
    }

    #[test]
    fn marks_every_match_in_characters() {
        let hits = search(&[line(1, 1, "a", "héé rust, RUST and rust", false)], &q("rust"));
        assert_eq!(hits[0].ranges, [(4, 8), (10, 14), (19, 23)]);
        let chars: Vec<char> = hits[0].snippet.chars().collect();
        assert_eq!(chars[4..8].iter().collect::<String>(), "rust");
    }

    #[test]
    fn cuts_long_text_around_the_first_match() {
        let long = format!("{}needle{}", "é".repeat(300), "x".repeat(300));
        let hit = &search(&[line(1, 1, "a", &long, false)], &q("NEEDLE"))[0];
        let chars: Vec<char> = hit.snippet.chars().collect();
        assert_eq!(chars.len(), SNIPPET_CHARS + 2, "with … at both ends");
        assert_eq!((chars[0], chars[chars.len() - 1]), ('…', '…'));
        let (a, b) = hit.ranges[0];
        assert_eq!(chars[a..b].iter().collect::<String>(), "needle");
        assert_eq!(a, BEFORE + 1);
        // A match near the end keeps the snippet full length.
        let end = format!("{}needle", "x".repeat(400));
        let hit = &search(&[line(1, 1, "a", &end, false)], &q("needle"))[0];
        let chars: Vec<char> = hit.snippet.chars().collect();
        assert_eq!((chars.len(), chars[0]), (SNIPPET_CHARS + 1, '…'));
        assert_eq!(hit.ranges, [(SNIPPET_CHARS + 1 - 6, SNIPPET_CHARS + 1)]);
    }
}
