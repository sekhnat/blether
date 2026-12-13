//! `irc://` and `ircs://` links (spec ergonomics-and-history G9): what Blether is asked to
//! open when it is the desktop's handler for them.
//!
//! `irc[s]://host[:port]/#channel[,#other][,flags][?nick=…]`: the channel may be written in
//! the fragment (`/#chan`), percent-encoded (`/%23chan`) or bare (`/chan`). Flags from the
//! IRC URL drafts (`needkey`, `needpass`, `isserver`, …) are ignored; `isnick` names a person,
//! not a channel, so it opens no channel.

use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct IrcLink {
    /// `ircs://`.
    pub tls: bool,
    /// Lower-case host name, or an IPv6 address without brackets.
    pub host: String,
    pub port: Option<u16>,
    /// Channels to open (with their `#`), in order.
    pub channels: Vec<String>,
    /// `?nick=`.
    pub nick: Option<String>,
}

const FLAGS: &[&str] = &["isnick", "isserver", "ischannel", "needkey", "needpass", "isuser"];

/// Parse a link; `None` when it is not an IRC link Blether can use.
pub fn parse_irc_link(s: &str) -> Option<IrcLink> {
    let s = s.trim();
    let (scheme, rest) = s.split_once("://")?;
    let tls = match scheme.to_ascii_lowercase().as_str() {
        "irc" => false,
        "ircs" => true,
        _ => return None,
    };
    // Authority: up to the first `/`, `?` or `#`.
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, tail) = rest.split_at(end);
    let authority = authority.rsplit_once('@').map_or(authority, |(_, a)| a);
    let (host, port) = split_host_port(authority)?;

    // Target (channels and flags), then the query.
    let tail = tail.strip_prefix('/').unwrap_or(tail);
    let (target, query) = match tail.split_once('?') {
        Some((t, q)) => (t, Some(q)),
        None => (tail, None),
    };
    let parts: Vec<String> = target.split(',').map(percent_decode).filter(|p| !p.is_empty()).collect();
    let is_nick = parts.iter().any(|p| p.eq_ignore_ascii_case("isnick"));
    let channels = if is_nick {
        vec![]
    } else {
        parts
            .into_iter()
            .filter(|p| !FLAGS.iter().any(|f| p.eq_ignore_ascii_case(f)))
            .map(|p| if p.starts_with(['#', '&', '+', '!']) { p } else { format!("#{p}") })
            .filter(|c| valid_channel(c))
            .collect()
    };
    let nick = query
        .into_iter()
        .flat_map(|q| q.split('&'))
        .find_map(|kv| kv.split_once('=').filter(|(k, _)| k.eq_ignore_ascii_case("nick")).map(|(_, v)| percent_decode(v)))
        .filter(|n| !n.is_empty() && n.len() <= 64 && n.chars().all(|c| !c.is_whitespace() && !c.is_control() && c != ','));
    Some(IrcLink { tls, host, port, channels, nick })
}

fn split_host_port(authority: &str) -> Option<(String, Option<u16>)> {
    let (host, port) = if let Some(rest) = authority.strip_prefix('[') {
        let (h, after) = rest.split_once(']')?;
        if h.is_empty() || !h.chars().all(|c| c.is_ascii_hexdigit() || c == ':' || c == '.') {
            return None;
        }
        (h, after.strip_prefix(':'))
    } else {
        match authority.rsplit_once(':') {
            Some((h, p)) => (h, Some(p)),
            None => (authority, None),
        }
    };
    let host_ok = !host.is_empty() && host.len() <= 253 && host.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ':'));
    if !host_ok {
        return None;
    }
    let port = match port {
        None | Some("") => None,
        Some(p) => Some(p.parse::<u16>().ok().filter(|p| *p != 0)?),
    };
    Some((host.to_ascii_lowercase(), port))
}

fn valid_channel(c: &str) -> bool {
    c.len() > 1 && c.len() <= 200 && !c.chars().any(|ch| ch.is_whitespace() || ch.is_control() || ch == ',' || ch == '\u{7}')
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && let Some(v) = s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())
        {
            out.push(v);
            i += 3;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The first IRC link among command-line arguments.
pub fn link_in_args<I: IntoIterator<Item = S>, S: AsRef<str>>(args: I) -> Option<IrcLink> {
    args.into_iter().find_map(|a| parse_irc_link(a.as_ref()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link(tls: bool, host: &str, port: Option<u16>, channels: &[&str], nick: Option<&str>) -> IrcLink {
        IrcLink {
            tls,
            host: host.into(),
            port,
            channels: channels.iter().map(|c| (*c).to_owned()).collect(),
            nick: nick.map(str::to_owned),
        }
    }

    #[test]
    fn parses_links() {
        assert_eq!(parse_irc_link("irc://irc.libera.chat/#weechat"), Some(link(false, "irc.libera.chat", None, &["#weechat"], None)));
        assert_eq!(parse_irc_link("ircs://Irc.Libera.Chat:6697/#a,#b"), Some(link(true, "irc.libera.chat", Some(6697), &["#a", "#b"], None)));
        assert_eq!(parse_irc_link("IRC://[::1]:6667/%23chan"), Some(link(false, "::1", Some(6667), &["#chan"], None)));
        assert_eq!(parse_irc_link("irc://host/chan?nick=bob"), Some(link(false, "host", None, &["#chan"], Some("bob"))));
        assert_eq!(parse_irc_link("irc://host/#a,needkey"), Some(link(false, "host", None, &["#a"], None)));
        assert_eq!(parse_irc_link("irc://host/alice,isnick"), Some(link(false, "host", None, &[], None)));
        assert_eq!(parse_irc_link("irc://host"), Some(link(false, "host", None, &[], None)));
        assert_eq!(parse_irc_link("irc://user@host:7000/"), Some(link(false, "host", Some(7000), &[], None)));
        assert_eq!(parse_irc_link("ircs://h/&local"), Some(link(true, "h", None, &["&local"], None)));
    }

    #[test]
    fn rejects_junk() {
        for bad in ["http://example.org/#x", "irc://", "irc:///#x", "irc://ho st/#x", "irc://host:99999/#x", "irc://[zz]/#x", "irc://host:0/", "mailto:x"] {
            assert_eq!(parse_irc_link(bad), None, "{bad}");
        }
        // Junk channels and nicks are dropped, the rest kept.
        assert_eq!(parse_irc_link("irc://h/#ok,%23bad%20name,%07?nick=a%20b"), Some(link(false, "h", None, &["#ok"], None)));
    }

    #[test]
    fn finds_the_link_among_arguments() {
        assert_eq!(link_in_args(["/usr/bin/blether", "--no-custom-css", "ircs://h/#x"]).map(|l| l.channels), Some(vec!["#x".to_owned()]));
        assert_eq!(link_in_args(["/usr/bin/blether"]), None);
    }
}
