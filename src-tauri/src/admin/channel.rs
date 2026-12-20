//! An IRC channel's settings: its topic, modes, key and limit, the lists of bans, exceptions and
//! invite exceptions, inviting someone, and whether the network joins it when it connects.
//! WeeChat's answers are read from the channel's buffer: the reply to `/mode` (numeric 324) and
//! to `/mode +b` (367, ended by 368), told apart by their tags.

use serde::{Deserialize, Serialize};

use super::{check_channel, check_network_name, one_word};

/// A channel as Blether shows it in its settings.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct ChannelInfo {
    pub server: String,
    pub channel: String,
    pub topic: String,
    /// The channel's mode letters (`ntk`), without `+`.
    pub modes: String,
    /// The key (`+k`), when the server told it.
    pub key: Option<String>,
    /// The most people (`+l`).
    pub limit: Option<u32>,
    /// The network joins it when it connects (it is in `irc.server.<name>.autojoin`).
    pub autojoin: bool,
}

/// The modes Blether changes with a switch, and those that take a value.
pub const SWITCH_MODES: &str = "imnpst";
/// Mode letters that take a parameter in the reply to `/mode` (RFC 2811 and common ones), when
/// the server's own (its `CHANMODES`) are not known.
pub const PARAM_MODES: &str = "klfjLFHJ";

/// The server's `CHANMODES` from one of its 005 lines (`… CHANMODES=eIbq,k,flj,CFLMnt …`).
pub fn chanmodes_of(message: &str) -> Option<&str> {
    message.split_whitespace().find_map(|w| w.strip_prefix("CHANMODES="))
}

/// The letters taking a parameter when set, from `CHANMODES` (`A,B,C,D`: those of B and C;
/// the lists of A are not in a `/mode` reply), or [`PARAM_MODES`].
pub fn param_modes(chanmodes: Option<&str>) -> String {
    let Some(groups) = chanmodes.map(|c| c.split(',').collect::<Vec<_>>()).filter(|g| g.len() >= 3) else {
        return PARAM_MODES.to_owned();
    };
    format!("{}{}", groups[1], groups[2])
}

/// The modes and their parameters from the reply to `/mode` (324, colours stripped):
/// `Mode #chan [+klCnt key 5]`; the part in brackets. `param_modes`: the letters taking a
/// parameter ([`param_modes`]).
pub fn parse_mode_reply(message: &str, param_modes: &str) -> Option<(String, Option<String>, Option<u32>)> {
    let inner = message.rsplit_once('[')?.1.strip_suffix(']')?;
    let mut words = inner.split_whitespace();
    let modes = words.next()?.trim_start_matches('+').to_owned();
    let args: Vec<&str> = words.collect();
    let (mut key, mut limit) = (None, None);
    for (letter, arg) in modes.chars().filter(|c| param_modes.contains(*c)).zip(args) {
        match letter {
            'k' => key = Some(arg.to_owned()),
            'l' => limit = arg.parse().ok(),
            _ => {}
        }
    }
    Some((modes, key, limit))
}

/// A list of a channel: bans (`+b`), exceptions (`+e`) or invite exceptions (`+I`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub enum ListMode {
    #[serde(rename = "b")]
    Bans,
    #[serde(rename = "e")]
    Exceptions,
    #[serde(rename = "I")]
    Invites,
}

impl ListMode {
    pub fn letter(self) -> char {
        match self {
            ListMode::Bans => 'b',
            ListMode::Exceptions => 'e',
            ListMode::Invites => 'I',
        }
    }
    /// The tags of an entry and of the end of the list (WeeChat's `irc_<numeric>`).
    pub fn tags(self) -> (&'static str, &'static str) {
        match self {
            ListMode::Bans => ("irc_367", "irc_368"),
            ListMode::Exceptions => ("irc_348", "irc_349"),
            ListMode::Invites => ("irc_346", "irc_347"),
        }
    }
}

/// An entry of a channel's list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct ListEntry {
    pub mask: String,
    /// What WeeChat says of it: who set it and when (`banned by ada (…) on Tue, 15 Dec…`).
    pub about: String,
}

/// An entry from its line (colours stripped): `[#chan] [1] bad!*@* banned by ada (~a@h) on …`,
/// `[#chan] [1] exception good!*@* by ada …`. WeeChat's words around the mask are translated and
/// differ by list: the mask is the first word that looks like one (`nick!user@host`, `*`, an
/// extended ban as `$a:name` or `~a:name`), else the first word.
pub fn parse_list_entry(message: &str) -> Option<ListEntry> {
    let rest = message.trim_start().strip_prefix('[')?.split_once("] ")?.1;
    // The entry's number, when WeeChat shows one.
    let rest = match rest.strip_prefix('[').and_then(|r| r.split_once("] ")) {
        Some((n, r)) if n.chars().all(|c| c.is_ascii_digit()) => r,
        _ => rest,
    };
    let words: Vec<&str> = rest.split_whitespace().collect();
    let at = words.iter().position(|w| w.contains(['!', '@', '*', '$', '~', ':'])).unwrap_or(0);
    let mask = *words.get(at)?;
    let about = words.iter().enumerate().filter(|(i, _)| *i != at).map(|(_, w)| *w).collect::<Vec<_>>().join(" ");
    Some(ListEntry { mask: mask.to_owned(), about })
}

/// A change to a channel, run in its buffer.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ChannelChange {
    /// Empty: the topic is removed.
    Topic {
        text: String,
    },
    /// A switch (`SWITCH_MODES`) on or off.
    Mode {
        letter: char,
        on: bool,
    },
    /// The key: `None` removes it.
    Key {
        key: Option<String>,
    },
    /// The most people: `None` removes the limit.
    Limit {
        limit: Option<u32>,
    },
    /// Add or remove an entry of a list.
    List {
        mode: ListMode,
        mask: String,
        add: bool,
    },
    Invite {
        nick: String,
    },
    /// Joined when the network connects, or not.
    Autojoin {
        on: bool,
    },
}

/// The commands of a change, for the channel's buffer (`key`: the channel's key now, which some
/// servers want to remove it).
pub fn channel_commands(server: &str, channel: &str, change: &ChannelChange, key: Option<&str>) -> Result<Vec<String>, String> {
    check_network_name(server)?;
    check_channel(channel)?;
    Ok(match change {
        ChannelChange::Topic { text } => {
            let text = text.trim();
            if text.chars().any(char::is_control) {
                return Err("a topic is one line".into());
            }
            if text.is_empty() { vec!["/topic -delete".into()] } else { vec![format!("/topic {text}")] }
        }
        ChannelChange::Mode { letter, on } => {
            if !SWITCH_MODES.contains(*letter) {
                return Err(format!("Blether does not change the mode {letter}"));
            }
            vec![format!("/mode {}{letter}", if *on { '+' } else { '-' })]
        }
        ChannelChange::Key { key: Some(k) } => {
            one_word("a key", k.trim())?;
            if k.contains(',') {
                return Err("a key cannot have commas".into());
            }
            vec![format!("/mode +k {}", k.trim())]
        }
        ChannelChange::Key { key: None } => vec![format!("/mode -k {}", key.unwrap_or("*"))],
        ChannelChange::Limit { limit: Some(0) } => return Err("a limit of at least 1".into()),
        ChannelChange::Limit { limit: Some(n) } => vec![format!("/mode +l {n}")],
        ChannelChange::Limit { limit: None } => vec!["/mode -l".into()],
        ChannelChange::List { mode, mask, add } => {
            one_word("a mask", mask.trim())?;
            vec![format!("/mode {}{} {}", if *add { '+' } else { '-' }, mode.letter(), mask.trim())]
        }
        ChannelChange::Invite { nick } => {
            one_word("a nick", nick.trim())?;
            vec![format!("/invite {}", nick.trim())]
        }
        ChannelChange::Autojoin { on: true } => vec!["/autojoin add".into(), "/save irc".into()],
        ChannelChange::Autojoin { on: false } => vec![format!("/autojoin del {channel}"), "/save irc".into()],
    })
}

/// Whether a network's `autojoin` (`#a,#b key1`: channels, then their keys) has a channel.
pub fn in_autojoin(autojoin: &str, channel: &str) -> bool {
    autojoin.split_whitespace().next().unwrap_or("").split(',').any(|c| c.eq_ignore_ascii_case(channel))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A server whose own modes take parameters (UnrealIRCd's `+f`, `+H`, here `+X`) is read by
    /// its CHANMODES: the key and limit after them are where they are.
    #[test]
    fn modes_are_read_by_the_servers_chanmodes() {
        let line = "CHANMODES=beI,kLX,l,imnpst NETWORK=Example are supported by this server";
        let params = param_modes(chanmodes_of(line));
        assert_eq!(params, "kLXl");
        let reply = "Mode #chan [+Xkl 5:10 key 20]";
        assert_eq!(parse_mode_reply(reply, &params), Some(("Xkl".into(), Some("key".into()), Some(20))));
        assert_eq!(parse_mode_reply(reply, PARAM_MODES), Some(("Xkl".into(), Some("5:10".into()), None)), "read wrong without them");
        assert_eq!(param_modes(None), PARAM_MODES);
        assert_eq!(param_modes(Some("b,k")), PARAM_MODES);
    }

    #[test]
    fn mode_replies_and_list_entries() {
        assert_eq!(parse_mode_reply("Mode #chan [+klCnt key 5]", PARAM_MODES), Some(("klCnt".into(), Some("key".into()), Some(5))));
        assert_eq!(parse_mode_reply("Mode #chan [+lk 5 key]", PARAM_MODES), Some(("lk".into(), Some("key".into()), Some(5))));
        assert_eq!(parse_mode_reply("Mode #a[b] [+nt]", PARAM_MODES), Some(("nt".into(), None, None)));
        assert_eq!(parse_mode_reply("Mode #chan", PARAM_MODES), None);
        assert_eq!(
            parse_list_entry("[#chan] [1] bad!*@* banned by adm (~u@h) on Tue, 15 Dec 2026 18:48:48"),
            Some(ListEntry { mask: "bad!*@*".into(), about: "banned by adm (~u@h) on Tue, 15 Dec 2026 18:48:48".into() })
        );
        assert_eq!(parse_list_entry("[#chan] inv!*@* invited by adm").unwrap().mask, "inv!*@*");
        let e = parse_list_entry("[#chan] [1] exception good!*@* by adm (~u@h) on Tue").unwrap();
        assert_eq!((e.mask.as_str(), e.about.as_str()), ("good!*@*", "exception by adm (~u@h) on Tue"));
        assert_eq!(parse_list_entry("nothing"), None);
    }

    #[test]
    fn changes_become_commands() {
        let c = |change| channel_commands("libera", "#rust", &change, Some("k3y"));
        assert_eq!(c(ChannelChange::Topic { text: " hello ".into() }).unwrap(), ["/topic hello"]);
        assert_eq!(c(ChannelChange::Topic { text: "".into() }).unwrap(), ["/topic -delete"]);
        assert!(c(ChannelChange::Topic { text: "a\nb".into() }).is_err());
        assert_eq!(c(ChannelChange::Mode { letter: 'm', on: true }).unwrap(), ["/mode +m"]);
        assert!(c(ChannelChange::Mode { letter: 'o', on: true }).is_err());
        assert_eq!(c(ChannelChange::Key { key: Some("s3cret".into()) }).unwrap(), ["/mode +k s3cret"]);
        assert!(c(ChannelChange::Key { key: Some("a b".into()) }).is_err());
        assert_eq!(c(ChannelChange::Key { key: None }).unwrap(), ["/mode -k k3y"]);
        assert_eq!(c(ChannelChange::Limit { limit: Some(20) }).unwrap(), ["/mode +l 20"]);
        assert_eq!(c(ChannelChange::Limit { limit: None }).unwrap(), ["/mode -l"]);
        assert_eq!(c(ChannelChange::List { mode: ListMode::Bans, mask: "*!*@spam".into(), add: false }).unwrap(), ["/mode -b *!*@spam"]);
        assert_eq!(c(ChannelChange::List { mode: ListMode::Invites, mask: "a!*@*".into(), add: true }).unwrap(), ["/mode +I a!*@*"]);
        assert!(c(ChannelChange::List { mode: ListMode::Bans, mask: "a b".into(), add: true }).is_err());
        assert_eq!(c(ChannelChange::Invite { nick: "ada".into() }).unwrap(), ["/invite ada"]);
        assert_eq!(c(ChannelChange::Autojoin { on: false }).unwrap(), ["/autojoin del #rust", "/save irc"]);
        assert!(channel_commands("lib era", "#rust", &ChannelChange::Invite { nick: "a".into() }, None).is_err());
        assert!(in_autojoin("#a,#Rust key", "#rust") && !in_autojoin("#a #rust", "#rust"));
    }
}
