//! IRC ignores (`/ignore`): what some nicks or hosts say, hidden. WeeChat keeps them in a
//! section of `irc.conf` with no options, so they are read from `/ignore list` in the core
//! buffer.

use serde::{Deserialize, Serialize};

/// An ignore of WeeChat, as `/ignore list` shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Ignore {
    /// Its number in the list (`/ignore del <number>`), which changes when one before it goes.
    pub number: u32,
    /// The regular expression WeeChat matches nicks and hosts against (`^spam.*$` for `spam*`).
    pub mask: String,
    /// `*`: every network.
    pub server: String,
    /// `*`: every channel.
    pub channel: String,
}

/// The ignores from `/ignore list`'s lines (colours stripped): `  [1] mask: ^x$ / server: * /
/// channel: *`. The words are WeeChat's (translated), so only their place counts: the server
/// and channel are the last two parts (they have no ` / `), the mask what is before.
pub fn parse_ignores(lines: &[String]) -> Vec<Ignore> {
    let mut out = Vec::new();
    for line in lines {
        let line = line.trim_start();
        let Some(rest) = line.strip_prefix('[') else { continue };
        let Some((number, rest)) = rest.split_once("] ") else { continue };
        let Ok(number) = number.parse() else { continue };
        let mut parts = rest.rsplitn(3, " / ");
        let value = |part: Option<&str>| part.and_then(|p| p.split_once(": ")).map(|(_, v)| v.to_owned());
        let (Some(channel), Some(server), Some(mask)) = (value(parts.next()), value(parts.next()), value(parts.next())) else { continue };
        if out.iter().any(|i: &Ignore| i.number == number) {
            continue;
        }
        out.push(Ignore { number, mask, server, channel });
    }
    out
}

/// `/ignore list`'s answer is there (WeeChat prints it at once).
pub fn ignores_complete(lines: &[String]) -> bool {
    lines.iter().any(|l| !l.trim().is_empty())
}

fn word(what: &str, w: &str) -> Result<(), String> {
    if w.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(format!("{what} cannot have spaces"));
    }
    Ok(())
}

/// The command that adds an ignore: `mask` a nick or `nick!user@host` with `*` wildcards, or
/// `re:` and a regular expression; on a network (`server`) and a channel of it, or everywhere.
pub fn ignore_add_command(mask: &str, server: Option<&str>, channel: Option<&str>) -> Result<String, String> {
    let mask = mask.trim();
    if mask.is_empty() || mask == "re:" {
        return Err("what to ignore: a nick, a host or a mask".into());
    }
    word("a mask", mask)?;
    let server = server.map(str::trim).filter(|s| !s.is_empty() && *s != "*");
    let channel = channel.map(str::trim).filter(|c| !c.is_empty() && *c != "*");
    let mut cmd = format!("/ignore addreplace {mask}");
    match (server, channel) {
        (Some(s), c) => {
            super::check_network_name(s)?;
            cmd.push(' ');
            cmd.push_str(s);
            if let Some(c) = c {
                super::check_channel(c)?;
                cmd.push(' ');
                cmd.push_str(c);
            }
        }
        (None, Some(_)) => return Err("a channel needs its network".into()),
        (None, None) => {}
    }
    Ok(cmd)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn ignores_are_read_from_the_list() {
        let lines = s(&[
            "",
            "irc: ignore list:",
            "  [1] mask: ^spam.*$ / server: * / channel: *",
            "  [2] mask: ^a / b$ / server: libera / channel: #rust",
            "  [x] mask: nope / server: * / channel: *",
        ]);
        let i = parse_ignores(&lines);
        assert_eq!(i.len(), 2);
        assert_eq!(i[0], Ignore { number: 1, mask: "^spam.*$".into(), server: "*".into(), channel: "*".into() });
        assert_eq!((i[1].mask.as_str(), i[1].server.as_str(), i[1].channel.as_str()), ("^a / b$", "libera", "#rust"));
        assert!(parse_ignores(&s(&["irc: no ignore defined"])).is_empty());
        assert!(ignores_complete(&lines));
    }

    #[test]
    fn ignore_commands() {
        assert_eq!(ignore_add_command(" spam* ", None, None).unwrap(), "/ignore addreplace spam*");
        assert_eq!(ignore_add_command("b@host", Some("libera"), Some("#rust")).unwrap(), "/ignore addreplace b@host libera #rust");
        assert_eq!(ignore_add_command("re:^bot", Some("*"), Some("")).unwrap(), "/ignore addreplace re:^bot");
        assert!(ignore_add_command("a b", None, None).is_err());
        assert!(ignore_add_command("", None, None).is_err());
        assert!(ignore_add_command("x", None, Some("#rust")).is_err());
        assert!(ignore_add_command("x", Some("lib era"), None).is_err());
        assert!(ignore_add_command("x", Some("libera"), Some("#a b")).is_err());
    }
}
