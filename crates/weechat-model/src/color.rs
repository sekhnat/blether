//! Parser for WeeChat internal color codes (`colors=weechat`) into styled spans.
//!
//! Grammar mirrors `gui_color_code_size()` in WeeChat's `src/gui/gui-color.c` (v4.10.5):
//!
//! * `0x19 F [@] attrs* NN|NNNNN` — foreground (2-digit WeeChat color, or `@` + 5-digit
//!   terminal color); `0x19 B …` background (no attrs); `0x19 * fg (,|~) bg` both;
//!   `0x19 @NNNNN` extended fg; `0x19 E` emphasis; `0x19 b X` bar code (ignored);
//!   `0x19 0x1C` reset colors; `0x19 NN` color of option NN (see [`OPTION_COLORS`]).
//! * `0x1A X` set attribute, `0x1B X` remove attribute (X = 0x01 bold, 0x02 reverse,
//!   0x03 italic, 0x04 underline, 0x05 blink, 0x06 dim).
//! * `0x1C` reset everything.
//!
//! Raw mIRC codes (`0x02`, `0x03`, `0x0F`, `0x16`, `0x1D`, `0x1E`, `0x1F`) are also
//! handled because scripts can print them unconverted.
//!
//! Colors are emitted as tokens the UI maps to CSS: a WeeChat color name
//! (`lightgreen`), a terminal color number (`"214"`), or an option role (`"@chat_nick"`).

use serde::Serialize;

/// WeeChat basic colors, indexed by the 2-digit code after `F`/`B` (verified live:
/// `F06` = lightgreen, `F13` = cyan).
pub const BASIC_COLORS: [&str; 17] = [
    "default", "black", "darkgray", "red", "lightred", "green", "lightgreen", "brown", "yellow", "blue", "lightblue",
    "magenta", "lightmagenta", "cyan", "lightcyan", "gray", "white",
];

/// Option colors (`enum t_gui_color_enum` in gui-color.h), indexed by `0x19 NN`.
/// Obsolete nick colors 17–26 map to `chat_nick`.
pub const OPTION_COLORS: [&str; 47] = [
    "separator",
    "chat",
    "chat_time",
    "chat_time_delimiters",
    "chat_prefix_error",
    "chat_prefix_network",
    "chat_prefix_action",
    "chat_prefix_join",
    "chat_prefix_quit",
    "chat_prefix_more",
    "chat_prefix_suffix",
    "chat_buffer",
    "chat_server",
    "chat_channel",
    "chat_nick",
    "chat_nick_self",
    "chat_nick_other",
    "chat_nick",
    "chat_nick",
    "chat_nick",
    "chat_nick",
    "chat_nick",
    "chat_nick",
    "chat_nick",
    "chat_nick",
    "chat_nick",
    "chat_nick",
    "chat_host",
    "chat_delimiters",
    "chat_highlight",
    "chat_read_marker",
    "chat_text_found",
    "chat_value",
    "chat_prefix_buffer",
    "chat_tags",
    "chat_inactive_window",
    "chat_inactive_buffer",
    "chat_prefix_buffer_inactive_buffer",
    "chat_nick_offline",
    "chat_nick_offline_highlight",
    "chat_nick_prefix",
    "chat_nick_suffix",
    "emphasis",
    "chat_day_change",
    "chat_value_null",
    "chat_status_disabled",
    "chat_status_enabled",
];

/// mIRC colors 0–15 mapped to WeeChat color names (from the WeeChat user guide).
const MIRC_COLORS: [&str; 16] = [
    "white", "black", "blue", "green", "lightred", "red", "magenta", "brown", "yellow", "lightgreen", "cyan",
    "lightcyan", "lightblue", "lightmagenta", "darkgray", "gray",
];

pub mod attr {
    pub const BOLD: u8 = 1;
    pub const REVERSE: u8 = 2;
    pub const ITALIC: u8 = 4;
    pub const UNDERLINE: u8 = 8;
    pub const BLINK: u8 = 16;
    pub const DIM: u8 = 32;
    pub const EMPHASIS: u8 = 64;
    pub const STRIKE: u8 = 128;
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Style {
    fg: Option<String>,
    bg: Option<String>,
    attrs: u8,
}

/// A run of text with one style. Serialized compactly for the UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Default, schemars::JsonSchema)]
pub struct Span {
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fg: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bg: Option<String>,
    /// Bit set of [`attr`] flags.
    #[serde(skip_serializing_if = "is_zero")]
    pub attrs: u8,
    /// Target URL when this span is a link.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub href: Option<String>,
    /// IRC channel name when this span is a `#channel` / `&channel` token (see
    /// [`find_channels`]). Set in every buffer; the UI decides where it is a link.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub channel: Option<String>,
}

fn is_zero(v: &u8) -> bool {
    *v == 0
}

fn attr_flag(c: u8) -> Option<u8> {
    // Prefix chars used inside color codes (gui_color_attr_get_flag); '|' = keep attributes.
    Some(match c {
        b'%' => attr::BLINK,
        b'.' => attr::DIM,
        b'*' => attr::BOLD,
        b'!' => attr::REVERSE,
        b'/' => attr::ITALIC,
        b'_' => attr::UNDERLINE,
        b'|' => 0,
        _ => return None,
    })
}

fn attr_char(c: u8) -> Option<u8> {
    Some(match c {
        0x01 => attr::BOLD,
        0x02 => attr::REVERSE,
        0x03 => attr::ITALIC,
        0x04 => attr::UNDERLINE,
        0x05 => attr::BLINK,
        0x06 => attr::DIM,
        _ => return None,
    })
}

struct Parser<'a> {
    s: &'a [u8],
    i: usize,
}

/// A color number parsed from a code.
struct ColorNum {
    token: Option<String>,
    attrs: u8,
    keep_attrs: bool,
    complete: bool,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<u8> {
        self.s.get(self.i).copied()
    }

    /// Mirrors `gui_color_code_size_number`: optional `@`, attrs (if allowed), digits.
    fn number(&mut self, with_attr: bool) -> ColorNum {
        let mut max = 2;
        let extended = self.peek() == Some(b'@');
        if extended {
            max = 5;
            self.i += 1;
        }
        let mut attrs = 0;
        let mut keep_attrs = false;
        if with_attr {
            while let Some(f) = self.peek().and_then(attr_flag) {
                if self.peek() == Some(b'|') {
                    keep_attrs = true;
                }
                attrs |= f;
                self.i += 1;
            }
        }
        let start = self.i;
        while self.i - start < max && self.peek().is_some_and(|c| c.is_ascii_digit()) {
            self.i += 1;
        }
        let digits = &self.s[start..self.i];
        let complete = digits.len() == max;
        let token = if complete {
            let n: usize = std::str::from_utf8(digits).ok().and_then(|d| d.parse().ok()).unwrap_or(0);
            if extended {
                Some(n.min(255).to_string())
            } else {
                Some(BASIC_COLORS.get(n).copied().unwrap_or("default").to_owned())
            }
        } else {
            None
        };
        ColorNum { token, attrs, keep_attrs, complete }
    }
}

fn apply_fg(style: &mut Style, c: ColorNum) {
    if let Some(t) = c.token {
        style.fg = (t != "default").then_some(t);
        if !c.keep_attrs {
            style.attrs &= attr::EMPHASIS;
        }
        style.attrs |= c.attrs;
    }
}

fn apply_bg(style: &mut Style, c: ColorNum) {
    if let Some(t) = c.token {
        style.bg = (t != "default").then_some(t);
    }
}

/// Parse a string with WeeChat (and mIRC) color codes into spans.
pub fn parse(input: &str) -> Vec<Span> {
    linkify(styled(input))
}

/// [`parse`] without looking for links.
fn styled(input: &str) -> Vec<Span> {
    let mut spans: Vec<Span> = Vec::new();
    let mut style = Style::default();
    let mut text = String::new();
    let mut p = Parser { s: input.as_bytes(), i: 0 };

    let flush = |spans: &mut Vec<Span>, text: &mut String, style: &Style| {
        if text.is_empty() {
            return;
        }
        if let Some(last) = spans.last_mut()
            && last.fg == style.fg
            && last.bg == style.bg
            && last.attrs == style.attrs
        {
            last.text.push_str(text);
            text.clear();
            return;
        }
        spans.push(Span {
            text: std::mem::take(text),
            fg: style.fg.clone(),
            bg: style.bg.clone(),
            attrs: style.attrs,
            href: None,
            channel: None,
        });
    };

    while let Some(c) = p.peek() {
        match c {
            0x19 => {
                flush(&mut spans, &mut text, &style);
                p.i += 1;
                match p.peek() {
                    Some(b'F') => {
                        p.i += 1;
                        let n = p.number(true);
                        apply_fg(&mut style, n);
                    }
                    Some(b'B') => {
                        p.i += 1;
                        let n = p.number(false);
                        apply_bg(&mut style, n);
                    }
                    Some(b'*') => {
                        p.i += 1;
                        let fg = p.number(true);
                        let complete = fg.complete;
                        apply_fg(&mut style, fg);
                        if complete && matches!(p.peek(), Some(b',' | b'~')) {
                            p.i += 1;
                            let bg = p.number(false);
                            apply_bg(&mut style, bg);
                        }
                    }
                    Some(b'@') => {
                        let n = p.number(false);
                        if let Some(t) = n.token {
                            style.fg = Some(t);
                        }
                    }
                    Some(b'E') => {
                        p.i += 1;
                        style.attrs ^= attr::EMPHASIS;
                    }
                    Some(b'b') => {
                        p.i += 1;
                        if matches!(p.peek(), Some(b'F' | b'B' | b'D' | b'_' | b'-' | b'#' | b'i' | b'l' | b's')) {
                            p.i += 1;
                        }
                    }
                    Some(0x1C) => {
                        p.i += 1;
                        style.fg = None;
                        style.bg = None;
                    }
                    _ => {
                        let start = p.i;
                        while p.i - start < 2 && p.peek().is_some_and(|c| c.is_ascii_digit()) {
                            p.i += 1;
                        }
                        if p.i - start == 2 {
                            let n: usize = input[start..p.i].parse().unwrap_or(0);
                            // Option colors carry their own attributes: reset ours.
                            style.attrs &= attr::EMPHASIS;
                            style.bg = None;
                            style.fg = match OPTION_COLORS.get(n) {
                                Some(&"chat") | None => None,
                                Some(name) => Some(format!("@{name}")),
                            };
                        }
                    }
                }
            }
            0x1A | 0x1B => {
                flush(&mut spans, &mut text, &style);
                p.i += 1;
                if let Some(f) = p.peek().and_then(attr_char) {
                    p.i += 1;
                    if c == 0x1A {
                        style.attrs |= f;
                    } else {
                        style.attrs &= !f;
                    }
                }
            }
            0x1C | 0x0F => {
                flush(&mut spans, &mut text, &style);
                p.i += 1;
                style = Style::default();
            }
            // mIRC fallbacks
            0x02 | 0x1D | 0x1F | 0x16 | 0x1E => {
                flush(&mut spans, &mut text, &style);
                p.i += 1;
                style.attrs ^= match c {
                    0x02 => attr::BOLD,
                    0x1D => attr::ITALIC,
                    0x1F => attr::UNDERLINE,
                    0x16 => attr::REVERSE,
                    _ => attr::STRIKE,
                };
            }
            0x03 => {
                flush(&mut spans, &mut text, &style);
                p.i += 1;
                let mirc = |p: &mut Parser| -> Option<usize> {
                    let start = p.i;
                    while p.i - start < 2 && p.peek().is_some_and(|c| c.is_ascii_digit()) {
                        p.i += 1;
                    }
                    (p.i > start).then(|| input[start..p.i].parse().unwrap_or(99))
                };
                match mirc(&mut p) {
                    None => {
                        style.fg = None;
                        style.bg = None;
                    }
                    Some(fg) => {
                        style.fg = MIRC_COLORS.get(fg).map(|s| (*s).to_owned());
                        if p.peek() == Some(b',') && p.s.get(p.i + 1).is_some_and(|c| c.is_ascii_digit()) {
                            p.i += 1;
                            if let Some(bg) = mirc(&mut p) {
                                style.bg = MIRC_COLORS.get(bg).map(|s| (*s).to_owned());
                            }
                        }
                    }
                }
            }
            _ => {
                // Copy one UTF-8 character.
                let ch_len = input[p.i..].chars().next().map_or(1, char::len_utf8);
                text.push_str(&input[p.i..p.i + ch_len]);
                p.i += ch_len;
            }
        }
    }
    flush(&mut spans, &mut text, &style);
    spans
}

/// Text without any color codes.
pub fn strip(input: &str) -> String {
    // Nothing to strip (most of a line as WeeChat sends it stripped): as it is.
    if !input.bytes().any(|b| matches!(b, 0x02 | 0x03 | 0x0F | 0x16 | 0x19..=0x1F)) {
        return input.to_owned();
    }
    styled(input).into_iter().map(|s| s.text).collect()
}

const SCHEMES: [&str; 7] = ["https://", "http://", "ftp://", "ircs://", "irc://", "gemini://", "mailto:"];

/// Byte ranges of URLs in `text`.
pub fn find_urls(text: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let lower = text.to_ascii_lowercase();
    // Where each scheme next occurs at or after `i` (`None`: nowhere): searched again only
    // once passed, so a line of many URLs is not searched to its end for each.
    let mut next_at: [Option<usize>; SCHEMES.len()] = SCHEMES.map(|s| lower.find(s));
    let mut i = 0;
    while i < text.len() {
        for (at, scheme) in next_at.iter_mut().zip(SCHEMES) {
            if at.is_some_and(|p| p < i) {
                *at = lower[i..].find(scheme).map(|p| i + p);
            }
        }
        let next = next_at.iter().zip(SCHEMES).filter_map(|(at, s)| at.map(|p| (p, s.len()))).min_by_key(|(p, _)| *p);
        let Some((start, scheme_len)) = next else { break };
        // Must start at a word boundary.
        let boundary = start == 0 || !text[..start].chars().next_back().is_some_and(|c| c.is_alphanumeric());
        let rest = start + scheme_len;
        let end_of = text[rest..]
            .char_indices()
            .find(|(_, ch)| ch.is_whitespace() || ch.is_control() || matches!(ch, '<' | '>' | '"' | '`'))
            .map_or(text.len(), |(off, _)| rest + off);
        let mut end = end_of;
        // Trim trailing punctuation; keep balanced closing parentheses. Counted once: a URL
        // followed by thousands of `)` must not be counted again for each.
        let opens = text[start..end].bytes().filter(|&b| b == b'(').count();
        let mut closes = text[start..end].bytes().filter(|&b| b == b')').count();
        while end > start + scheme_len {
            let last = text[..end].chars().next_back().unwrap();
            let trim = match last {
                '.' | ',' | ';' | ':' | '!' | '?' | '\'' | ']' | '}' => true,
                ')' => opens < closes,
                _ => false,
            };
            if !trim {
                break;
            }
            if last == ')' {
                closes -= 1;
            }
            end -= last.len_utf8();
        }
        if boundary && end > start + scheme_len {
            out.push((start, end));
        }
        i = end.max(start + scheme_len);
    }
    out
}

/// Byte ranges of IRC channel names (`#chan`, `&chan`) in `text`, outside the given URL
/// ranges. A name starts at the beginning, after whitespace or after `(`; it runs to
/// whitespace or `,` (not allowed in channel names) and loses trailing punctuation.
/// Channel prefixes are fixed to `#&`: the server's `CHANTYPES` is not available through
/// the api relay.
///
/// `urls` are in order and do not overlap, as [`find_urls`] gives them.
pub fn find_channels(text: &str, urls: &[(usize, usize)]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut prev: Option<char> = None;
    let mut iter = text.char_indices().peekable();
    // The first URL not yet ended: the only one a name starting here could be in or run into.
    let mut u = 0;
    while let Some((i, c)) = iter.next() {
        let starts = matches!(c, '#' | '&') && prev.is_none_or(|p| p.is_whitespace() || p == '(');
        prev = Some(c);
        if !starts {
            continue;
        }
        while urls.get(u).is_some_and(|&(_, b)| b <= i) {
            u += 1;
        }
        let next_url = urls.get(u).copied();
        if next_url.is_some_and(|(a, _)| a <= i) {
            continue;
        }
        let rest = &text[i + 1..];
        let len = rest.find(|ch: char| ch.is_whitespace() || ch.is_control() || ch == ',').unwrap_or(rest.len());
        let mut end = i + 1 + len;
        while end > i + 1 {
            let last = text[..end].chars().next_back().unwrap();
            if !matches!(last, '.' | ',' | ':' | ';' | '!' | '?' | ')' | ']' | '\'' | '"') {
                break;
            }
            end -= last.len_utf8();
        }
        // At least one name character, and not inside a URL.
        if end > i + 1 && !next_url.is_some_and(|(a, _)| end > a) {
            out.push((i, end));
            // Skip the name.
            while iter.peek().is_some_and(|&(j, _)| j < end) {
                prev = iter.next().map(|(_, ch)| ch);
            }
        }
    }
    out
}

/// Split spans at URL and channel boundaries and set `href` / `channel`.
fn linkify(spans: Vec<Span>) -> Vec<Span> {
    let full: String = spans.iter().map(|s| s.text.as_str()).collect();
    let urls = find_urls(&full);
    let channels = find_channels(&full, &urls);
    if urls.is_empty() && channels.is_empty() {
        return spans;
    }
    // Both in order, and apart (no channel is inside a URL): merged, in order.
    let mut links: Vec<(usize, usize, bool)> = Vec::with_capacity(urls.len() + channels.len());
    let (mut ui, mut ci) = (0, 0);
    while ui < urls.len() || ci < channels.len() {
        if ci == channels.len() || (ui < urls.len() && urls[ui].0 < channels[ci].0) {
            links.push((urls[ui].0, urls[ui].1, true));
            ui += 1;
        } else {
            links.push((channels[ci].0, channels[ci].1, false));
            ci += 1;
        }
    }
    let mut out = Vec::with_capacity(spans.len() + links.len() * 2);
    let mut offset = 0;
    // The first link not yet ended.
    let mut k = 0;
    for span in spans {
        let (s_start, s_end) = (offset, offset + span.text.len());
        offset = s_end;
        // The span in pieces, cut where a link starts or ends.
        let mut pos = s_start;
        while pos < s_end {
            while links.get(k).is_some_and(|l| l.1 <= pos) {
                k += 1;
            }
            let (end, link) = match links.get(k) {
                Some(&(a, b, is_url)) if a <= pos => (b.min(s_end), Some((&full[a..b], is_url))),
                Some(&(a, _, _)) => (a.min(s_end), None),
                None => (s_end, None),
            };
            let href = link.filter(|l| l.1).map(|l| l.0.to_owned());
            let channel = link.filter(|l| !l.1).map(|l| l.0.to_owned());
            out.push(Span { text: full[pos..end].to_owned(), href, channel, ..span.clone() });
            pos = end;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(text: &str) -> Span {
        Span { text: text.into(), ..Default::default() }
    }
    fn fg(text: &str, c: &str) -> Span {
        Span { text: text.into(), fg: Some(c.into()), ..Default::default() }
    }

    /// Anyone in a channel can send a URL followed by thousands of `)`: trimming them must
    /// not count the parentheses again for each one (it took seconds and froze the page).
    #[test]
    fn a_url_with_many_closing_parentheses_is_trimmed_at_once() {
        let text = format!("see http://x.org/a_(b) {}", ")".repeat(64 * 1024));
        let glued = format!("see http://x.org/a_(b){}", ")".repeat(64 * 1024));
        let started = std::time::Instant::now();
        assert_eq!(find_urls(&text), vec![(4, 22)]);
        assert_eq!(find_urls(&glued), vec![(4, 22)], "the balanced one kept, the rest trimmed");
        let took = started.elapsed();
        assert!(took < std::time::Duration::from_millis(if cfg!(debug_assertions) { 50 } else { 10 }), "took {took:?}");
        assert_eq!(find_urls("(http://x.org/wiki/A_(b))."), vec![(1, 24)]);
        assert_eq!(find_urls("http://x.org/((a)"), vec![(0, 17)]);
    }

    // Strings below were recorded from a live WeeChat 4.10.5 relay (colors=weechat).
    #[test]
    fn nick_color_codes() {
        assert_eq!(parse("\u{19}F06"), vec![]);
        assert_eq!(parse("\u{19}F06alice"), vec![fg("alice", "lightgreen")]);
        assert_eq!(parse("\u{19}F13dave"), vec![fg("dave", "cyan")]);
    }

    #[test]
    fn option_colors_from_live_relay() {
        let spans = parse("Option changed: weechat.look.buffer_time_format\u{19}28 = \u{19}28\"\u{19}32%H:%M\u{19}28\"\u{19}28  (\u{19}01default: \u{19}28\"\u{19}32%H:%M:%S\u{19}28\"\u{19}28)");
        assert_eq!(spans[0], s("Option changed: weechat.look.buffer_time_format"));
        assert_eq!(spans[1], fg(" = \"", "@chat_delimiters"));
        assert_eq!(spans[2], fg("%H:%M", "@chat_value"));
        assert!(spans.iter().any(|x| x.text == "default: " && x.fg.is_none()), "{spans:?}");
        assert_eq!(strip("\u{19}04=!="), "=!=");
        assert_eq!(parse("\u{19}04=!=")[0].fg.as_deref(), Some("@chat_prefix_error"));
    }

    #[test]
    fn relay_client_message() {
        let spans = parse("relay: authentication failed with client \u{19}F131/api/127.0.0.1\u{19}01");
        assert_eq!(spans, vec![s("relay: authentication failed with client "), fg("1/api/127.0.0.1", "cyan")]);
    }

    #[test]
    fn attributes_and_extended_colors() {
        let spans = parse("\u{19}F@*00214bold orange\u{1C} plain");
        assert_eq!(spans[0].fg.as_deref(), Some("214"));
        assert_eq!(spans[0].attrs, attr::BOLD);
        assert_eq!(spans[1], s(" plain"));

        let spans = parse("a\u{1A}\u{01}b\u{1B}\u{01}c\u{1A}\u{03}\u{1A}\u{04}d");
        assert_eq!(spans.iter().map(|x| (x.text.as_str(), x.attrs)).collect::<Vec<_>>(), vec![
            ("a", 0),
            ("b", attr::BOLD),
            ("c", 0),
            ("d", attr::ITALIC | attr::UNDERLINE)
        ]);
    }

    #[test]
    fn fg_bg_with_both_separators() {
        for sep in [',', '~'] {
            let spans = parse(&format!("\u{19}*05{sep}01x"));
            assert_eq!((spans[0].fg.as_deref(), spans[0].bg.as_deref()), (Some("green"), Some("black")));
        }
        let spans = parse("\u{19}B@00017x");
        assert_eq!(spans[0].bg.as_deref(), Some("17"));
    }

    #[test]
    fn keep_attributes_flag() {
        let spans = parse("\u{1A}\u{01}x\u{19}F|05y\u{19}F05z");
        assert_eq!(spans.iter().map(|x| x.attrs).collect::<Vec<_>>(), vec![attr::BOLD, attr::BOLD, 0]);
    }

    #[test]
    fn incomplete_codes_keep_following_text() {
        assert_eq!(strip("\u{19}F0x"), "x");
        assert_eq!(strip("\u{19}Fx"), "x");
        assert_eq!(strip("end\u{19}"), "end");
        assert_eq!(strip("\u{19}bFbar"), "bar");
    }

    #[test]
    fn mirc_fallback_from_script_line() {
        // Recorded: a script printed raw mIRC codes, relay passed them through.
        let spans = parse("\u{2}bold\u{2} \u{3}04red\u{3} http://example.org");
        assert_eq!(spans[0], Span { text: "bold".into(), attrs: attr::BOLD, ..Default::default() });
        assert_eq!(spans[2], fg("red", "lightred"));
        let link = spans.iter().find(|x| x.href.is_some()).unwrap();
        assert_eq!(link.text, "http://example.org");
    }

    #[test]
    fn utf8_text() {
        assert_eq!(strip("\u{19}F06héllo ✓ 日本"), "héllo ✓ 日本");
    }

    #[test]
    fn urls() {
        let t = "see https://en.wikipedia.org/wiki/Rust_(programming_language), and (http://x.org/a).";
        let found: Vec<&str> = find_urls(t).into_iter().map(|(a, b)| &t[a..b]).collect();
        assert_eq!(found, vec!["https://en.wikipedia.org/wiki/Rust_(programming_language)", "http://x.org/a"]);
        assert!(find_urls("nohttp://x").is_empty());
    }

    #[test]
    fn link_split_across_color_boundary() {
        let spans = parse("go \u{19}F06https://a.org/x\u{19}F05y end");
        let links: Vec<_> = spans.iter().filter(|s| s.href.is_some()).collect();
        assert_eq!(links.len(), 2, "{spans:?}");
        assert!(links.iter().all(|s| s.href.as_deref() == Some("https://a.org/xy")));
    }

    fn channels_of(t: &str) -> Vec<&str> {
        find_channels(t, &find_urls(t)).into_iter().map(|(a, b)| &t[a..b]).collect()
    }

    #[test]
    fn channel_names() {
        assert_eq!(channels_of("join #weechat."), ["#weechat"]);
        assert_eq!(channels_of("#rust, &local and #c++!"), ["#rust", "&local", "#c++"]);
        assert_eq!(channels_of("(see #ergo-dev) or \"#x\"?"), ["#ergo-dev"]);
        assert_eq!(channels_of("'#quoted'"), Vec::<&str>::new(), "only after whitespace or (");
        assert_eq!(channels_of("a#b c&d # & #"), Vec::<&str>::new());
        assert_eq!(channels_of("#a,#b"), ["#a"], "a comma ends the name; #b does not follow whitespace");
        assert_eq!(channels_of("#日本 ok"), ["#日本"]);
        // Inside URLs: no channel.
        assert_eq!(channels_of("https://x.org/#frag and #real"), ["#real"]);
        assert_eq!(channels_of("irc://irc.libera.chat/#weechat"), Vec::<&str>::new());
    }

    #[test]
    fn channel_spans_across_colors_and_next_to_links() {
        let spans = parse("go to \u{19}F06#wee\u{19}F05chat, see https://a.org/#x");
        let ch: Vec<_> = spans.iter().filter(|s| s.channel.is_some()).collect();
        assert_eq!(ch.len(), 2, "{spans:?}");
        assert!(ch.iter().all(|s| s.channel.as_deref() == Some("#weechat") && s.href.is_none()));
        assert_eq!(ch.iter().map(|s| s.text.as_str()).collect::<String>(), "#weechat");
        let link = spans.iter().find(|s| s.href.is_some()).unwrap();
        assert_eq!((link.text.as_str(), link.channel.as_deref()), ("https://a.org/#x", None));
        assert_eq!(strip("go to \u{19}F06#wee\u{19}F05chat"), "go to #weechat");
        // Every code the parser reads is noticed (the bytes it starts with), so text with none
        // is given back as it is, and text with one as parsed.
        for byte in 0u8..0x80 {
            let text = format!("a{}b\tc\n", byte as char);
            assert_eq!(strip(&text), styled(&text).into_iter().map(|s| s.text).collect::<String>(), "{byte:#x}");
        }
        assert_eq!(strip("plain\ttext\n"), "plain\ttext\n");
        // Serialized only when set.
        assert!(!serde_json::to_string(&parse("plain")).unwrap().contains("channel"));
    }

    /// The pieces as cut before the links were walked in order: every link searched for
    /// each piece of each span.
    fn linkify_as_before(spans: Vec<Span>) -> Vec<Span> {
        let full: String = spans.iter().map(|s| s.text.as_str()).collect();
        let urls = find_urls(&full);
        let channels = find_channels(&full, &urls);
        let mut out = Vec::new();
        let mut offset = 0;
        for span in spans {
            let (s_start, s_end) = (offset, offset + span.text.len());
            offset = s_end;
            let mut cuts = vec![s_start, s_end];
            for &(u0, u1) in urls.iter().chain(&channels) {
                cuts.extend([u0, u1].into_iter().filter(|&c| c > s_start && c < s_end));
            }
            cuts.sort_unstable();
            cuts.dedup();
            for w in cuts.windows(2) {
                let within = |r: &&(usize, usize)| w[0] >= r.0 && w[1] <= r.1;
                let href = urls.iter().find(within).map(|r| full[r.0..r.1].to_owned());
                let channel = channels.iter().find(within).map(|r| full[r.0..r.1].to_owned());
                out.push(Span { text: full[w[0]..w[1]].to_owned(), href, channel, ..span.clone() });
            }
        }
        out
    }

    #[test]
    fn links_cut_as_before() {
        let words = ["see", "https://x.org/a", "#chan", "&local", "(#paren)", "http://y.org/(b))", "mailto:a@b.c", "é", "#", "ftp://f", "#c,#d", ""];
        // Spans of a few words each, cut anywhere (inside a word, a URL or a name too).
        for seed in 0..2000usize {
            let mut r = seed.wrapping_mul(2_654_435_761) | 1;
            let mut next = || {
                r ^= r << 13;
                r ^= r >> 7;
                r ^= r << 17;
                r
            };
            let text: String = (0..10).map(|_| format!("{} ", words[next() % words.len()])).collect();
            let mut spans = Vec::new();
            let mut at = 0;
            while at < text.len() {
                let mut end = (at + 1 + next() % 12).min(text.len());
                while !text.is_char_boundary(end) {
                    end += 1;
                }
                spans.push(Span { text: text[at..end].to_owned(), fg: Some(format!("{}", next() % 4)), ..Span::default() });
                at = end;
            }
            assert_eq!(linkify(spans.clone()), linkify_as_before(spans), "{text:?}");
        }
    }
}
