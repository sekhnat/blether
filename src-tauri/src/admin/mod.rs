//! Managing a WeeChat from Blether, through the relay: its IRC networks, the channels of a
//! network, its options and its scripts. The relay api has no call that reads options or
//! lists channels, so this reads what WeeChat already gives clients: the completion of `/set`
//! (option names, then an option's value and the values it can take), the help of an option
//! (`/help <option>`, printed in the core buffer), the list buffer of `/list` and the list of
//! scripts WeeChat downloads (`script.scripts.url`). What is changed goes through WeeChat's
//! own commands; nothing a user types reaches a command line unchecked.

use serde::{Deserialize, Serialize};

mod account;
mod aliases;
mod channel;
mod filters;
mod ignores;
mod logs;
mod plugins;
mod proxies;
mod relay;
mod secured;
mod triggers;
pub use account::*;
pub use aliases::*;
pub use channel::*;
pub use filters::*;
pub use ignores::*;
pub use logs::*;
pub use plugins::*;
pub use proxies::*;
pub use relay::*;
pub use secured::*;
pub use triggers::*;

/// The kind of an option, told from the values `/set <option> ` completes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum OptionKind {
    Boolean,
    Integer,
    /// One of a few words (`choices`).
    Enum,
    Color,
    String,
}

/// An option as WeeChat has it now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct OptionValue {
    pub name: String,
    /// `None`: undefined (null), the option follows another one (a server's options follow
    /// `irc.server_default`).
    pub value: Option<String>,
    pub kind: OptionKind,
    /// The words an enum can be (empty for other kinds).
    pub choices: Vec<String>,
    /// Can be undefined (null): reset makes it follow its default option again.
    pub nullable: bool,
}

const COLORS: [&str; 17] = [
    "default",
    "black",
    "darkgray",
    "red",
    "lightred",
    "green",
    "lightgreen",
    "brown",
    "yellow",
    "blue",
    "lightblue",
    "magenta",
    "lightmagenta",
    "cyan",
    "lightcyan",
    "gray",
    "white",
];

/// An option read from the completion of `/set <name> `: WeeChat completes the current value
/// first (quoted for strings, `null` when undefined), then the other values it can take
/// (`on`, `off`, `toggle`; an enum's words; colours; `++1` and `--1` for numbers). `None` when
/// the completion is not one of an option's (`context` other than `command_arg`: no such
/// option).
pub fn parse_option(name: &str, context: Option<&str>, list: &[String]) -> Option<OptionValue> {
    if context != Some("command_arg") || list.is_empty() {
        return None;
    }
    let nullable = list.iter().any(|v| v == "null");
    let first = &list[0];
    let value = (first != "null").then(|| first.clone());
    let others: Vec<&String> = list.iter().filter(|v| *v != "null").collect();
    let kind = if others.iter().any(|v| *v == "toggle") {
        OptionKind::Boolean
    } else if others.iter().any(|v| v.starts_with('"')) {
        OptionKind::String
    } else if others.iter().any(|v| COLORS.contains(&v.as_str())) && others.iter().any(|v| v.parse::<i64>().is_ok()) {
        OptionKind::Color
    } else if others.iter().any(|v| !v.starts_with("++") && !v.starts_with("--") && v.parse::<i64>().is_err()) {
        OptionKind::Enum
    } else if others.is_empty() {
        // Undefined, with nothing else completed: a string or a number (the help tells).
        OptionKind::String
    } else {
        OptionKind::Integer
    };
    let choices = if kind == OptionKind::Enum {
        let mut c: Vec<String> = others.iter().filter(|v| !v.starts_with("++") && !v.starts_with("--")).map(|v| v.to_string()).collect();
        c.dedup();
        c
    } else {
        Vec::new()
    };
    let value = match (kind, value) {
        (OptionKind::String, Some(v)) => Some(unquote(&v)),
        (_, v) => v,
    };
    Some(OptionValue { name: name.to_owned(), value, kind, choices, nullable })
}

/// A string option's value as `/set` completes it: `"value"`, with `\"` and `\\` escaped.
pub fn unquote(value: &str) -> String {
    let inner = value.strip_prefix('"').and_then(|v| v.strip_suffix('"')).unwrap_or(value);
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars().peekable();
    while let Some(c) = chars.next() {
        match (c, chars.peek()) {
            ('\\', Some(&next @ ('"' | '\\'))) => {
                out.push(next);
                chars.next();
            }
            _ => out.push(c),
        }
    }
    out
}

/// A name WeeChat could have for an option (`file.section.name`, letters, digits and
/// `_-.#&+!@`): anything else is refused before it reaches a command.
pub fn check_option_name(name: &str) -> Result<(), String> {
    let ok = name.split('.').count() >= 3
        && !name.split('.').any(str::is_empty)
        && name.chars().all(|c| c.is_ascii_alphanumeric() || "_-.#&+!@[]{}|^`".contains(c));
    if ok { Ok(()) } else { Err(format!("“{name}” is not the name of a WeeChat option")) }
}

/// The command that gives an option a value: strings quoted (WeeChat unescapes `\"` and
/// `\\`), other kinds as they are, without spaces or line breaks.
/// A value given in a command, which must be one word: not empty, no spaces or line breaks.
fn one_word(what: &str, w: &str) -> Result<(), String> {
    if w.is_empty() || w.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(format!("{what} is one word, without spaces"));
    }
    Ok(())
}

/// [`set_command`] for an option known by name, kind and choices (one of an enum's).
fn set_field(name: String, kind: OptionKind, choices: &[&str], value: &str) -> Result<String, String> {
    let option = OptionValue { name, value: None, kind, choices: choices.iter().map(|c| c.to_string()).collect(), nullable: false };
    set_command(&option, value)
}

pub fn set_command(option: &OptionValue, value: &str) -> Result<String, String> {
    check_option_name(&option.name)?;
    if value.chars().any(char::is_control) {
        return Err("a value cannot have line breaks".into());
    }
    let v = match option.kind {
        OptionKind::String => format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\"")),
        OptionKind::Boolean if value == "on" || value == "off" => value.to_owned(),
        OptionKind::Boolean => return Err("on or off".into()),
        OptionKind::Enum if option.choices.iter().any(|c| c == value) => value.to_owned(),
        OptionKind::Enum => return Err(format!("one of {}", option.choices.join(", "))),
        OptionKind::Integer if value.trim().parse::<i64>().is_ok() => value.trim().to_owned(),
        OptionKind::Integer => return Err("a whole number".into()),
        OptionKind::Color if !value.trim().is_empty() && value.trim().chars().all(|c| c.is_ascii_alphanumeric() || "_*!/|:,".contains(c)) => {
            value.trim().to_owned()
        }
        OptionKind::Color => return Err("a colour name or number (\"lightblue\", 214)".into()),
    };
    Ok(format!("/set {} {v}", option.name))
}

/// The command that sets an option back: undefined again for one that can be (it follows its
/// default option), its default value for the others.
pub fn reset_command(option: &OptionValue) -> Result<String, String> {
    check_option_name(&option.name)?;
    Ok(if option.nullable { format!("/unset {}", option.name) } else { format!("/reset {}", option.name) })
}

/// What `/help <option>` says of an option.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct OptionHelp {
    pub description: String,
    /// WeeChat's name of the type (`boolean`, `integer`, `string`, `color`, `enum`).
    pub kind: String,
    /// The values it takes, in WeeChat's words ("on, off", "0 .. 100", "any string").
    pub values: String,
    /// `None`: undefined by default (follows another option).
    pub default: Option<String>,
}

/// The help of `option` in lines of the core buffer (those after the `/help` was sent): the
/// block that starts with `Option "<option>":`.
pub fn parse_help(option: &str, lines: &[String]) -> Option<OptionHelp> {
    let head = format!("Option \"{option}\":");
    let start = lines.iter().position(|l| l.trim() == head)?;
    let mut help = OptionHelp::default();
    for line in lines[start + 1..].iter().map(|l| l.trim()) {
        if line.is_empty() || line.starts_with("Option \"") {
            break;
        }
        if let Some((key, value)) = line.split_once(": ") {
            match key {
                "description" => help.description = value.to_owned(),
                "type" => help.kind = value.to_owned(),
                "values" => help.values = value.to_owned(),
                "default value" => help.default = (value != "(undefined)").then(|| value.to_owned()),
                _ => {}
            }
        }
    }
    (!help.kind.is_empty()).then_some(help)
}

/// Whether the help block of `option` is complete in these lines (its "current value" line or
/// what follows it).
pub fn help_complete(option: &str, lines: &[String]) -> bool {
    let head = format!("Option \"{option}\":");
    lines.iter().skip_while(|l| l.trim() != head).any(|l| l.trim().starts_with("current value"))
}

// ---- networks ----

/// An IRC network of WeeChat (`irc.server.<name>`), as its options have it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct Network {
    pub name: String,
    /// `host/port` entries, the first one tried first.
    pub addresses: Vec<String>,
    pub tls: bool,
    pub nicks: Vec<String>,
    pub channels: Vec<String>,
    pub autoconnect: bool,
    /// How it signs in: `none`, `nick_serv` (a server password) or `sasl`.
    pub sign_in: String,
    pub sasl_username: String,
    /// Channel logs kept by WeeChat (`logger.level.irc.<name>` not 0).
    pub logs: bool,
}

/// The options of a network Blether reads, after `irc.server.<name>.`.
pub const NETWORK_OPTIONS: [&str; 9] =
    ["addresses", "tls", "nicks", "autojoin", "autoconnect", "password", "sasl_mechanism", "sasl_username", "sasl_password"];

/// The networks named in a list of option names (`irc.server.<name>.addresses`).
pub fn server_names(options: &[String]) -> Vec<String> {
    let mut names: Vec<String> =
        options.iter().filter_map(|o| o.strip_prefix("irc.server.")?.strip_suffix(".addresses")).map(str::to_owned).collect();
    names.sort_by_key(|n| n.to_lowercase());
    names.dedup();
    names
}

/// A network from its options' values, each `None` when undefined (the `irc.server_default`
/// value then applies, given in `defaults`). `logs`: `logger.level.irc.<name>` is not 0.
pub fn network(name: &str, value: impl Fn(&str) -> Option<String>, default: impl Fn(&str) -> Option<String>, logs: bool) -> Network {
    let get = |o: &str| value(o).or_else(|| default(o)).unwrap_or_default();
    let list = |o: &str| get(o).split(',').map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned).collect::<Vec<_>>();
    let on = |o: &str| get(o) == "on";
    let sasl = !get("sasl_password").is_empty() && !get("sasl_username").is_empty();
    let sign_in = if sasl {
        "sasl"
    } else if !get("password").is_empty() {
        "nick_serv"
    } else {
        "none"
    };
    Network {
        name: name.to_owned(),
        addresses: list("addresses"),
        tls: on("tls"),
        nicks: list("nicks"),
        channels: list("autojoin"),
        autoconnect: on("autoconnect"),
        sign_in: sign_in.into(),
        sasl_username: get("sasl_username"),
        logs,
    }
}

/// A network name Blether can put in a command.
pub fn check_network_name(name: &str) -> Result<(), String> {
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c)) {
        return Err(format!("“{name}” is not the name of an IRC network in WeeChat"));
    }
    Ok(())
}

/// Remove a network: disconnected first (WeeChat refuses to delete a connected server), with
/// the passwords Blether put in WeeChat's secured data for it (`secrets`), then saved.
pub fn remove_network_commands(name: &str, secrets: &[String]) -> Result<Vec<String>, String> {
    check_network_name(name)?;
    let mut cmds = vec![format!("/disconnect {name}"), format!("/server del {name}")];
    for s in secrets {
        if s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') && !s.is_empty() {
            cmds.push(format!("/secure del {s}"));
        }
    }
    cmds.push("/save".into());
    Ok(cmds)
}

// ---- channels ----

/// Whether a text is a channel name IRC takes (`#rust`), without what would end a command.
pub fn check_channel(channel: &str) -> Result<(), String> {
    if !channel.starts_with(['#', '&', '+', '!']) || channel.len() < 2 {
        return Err(format!("“{channel}” is not a channel name (they start with #)"));
    }
    if channel.chars().any(|c| c.is_whitespace() || c.is_control() || c == ',' || c == '\u{7}') {
        return Err(format!("“{channel}” cannot be a channel name: no spaces or commas"));
    }
    Ok(())
}

/// The command that joins a channel (with its key, if it has one), for the network's server
/// buffer (WeeChat refuses `/join -server` from the core buffer).
pub fn join_command(server: &str, channel: &str, key: Option<&str>) -> Result<String, String> {
    check_network_name(server)?;
    let channel = channel.trim();
    let channel = if channel.starts_with(['#', '&', '+', '!']) { channel.to_owned() } else { format!("#{channel}") };
    check_channel(&channel)?;
    match key.map(str::trim).filter(|k| !k.is_empty()) {
        Some(k) if k.chars().any(|c| c.is_whitespace() || c.is_control() || c == ',') => Err("a channel key cannot have spaces or commas".into()),
        Some(k) => Ok(format!("/join {channel} {k}")),
        None => Ok(format!("/join {channel}")),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct Channel {
    pub name: String,
    pub users: u32,
    pub topic: String,
}

/// The channels of a network, from its `/list` buffer.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct ChannelList {
    /// The channels the filter keeps (WeeChat's count).
    pub shown: u32,
    /// Every channel the server listed.
    pub total: u32,
    /// The first of them, by users (at most [`CHANNELS_SHOWN`]).
    pub channels: Vec<Channel>,
    /// The server has not answered yet.
    pub loading: bool,
}

/// How many channels of a list are sent to the page.
pub const CHANNELS_SHOWN: usize = 300;

/// `shown` and `total` from the list buffer's title: `12 channels (total: 340) | Filter: …`.
pub fn parse_list_title(title: &str) -> Option<(u32, u32)> {
    let (shown, rest) = title.split_once(" channels (total: ")?;
    let total = rest.split(')').next()?;
    Some((shown.trim().parse().ok()?, total.trim().parse().ok()?))
}

/// A line of the list buffer (colours stripped): `#rust   120  Rust talk`.
pub fn parse_list_line(line: &str) -> Option<Channel> {
    let line = line.trim_start();
    let (name, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
    if !name.starts_with(['#', '&', '+', '!']) {
        return None;
    }
    let rest = rest.trim_start();
    let (users, topic) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
    Some(Channel { name: name.to_owned(), users: users.parse().ok()?, topic: topic.trim().to_owned() })
}

/// The filter typed in a list buffer: words in the name or topic. `*` shows every channel;
/// what would run as a command (`/…`) or set the sort (`s:`) is kept out.
pub fn list_filter(filter: &str) -> String {
    let f: String = filter.chars().filter(|c| !c.is_control()).collect();
    let f = f.trim().trim_start_matches('/');
    if f.is_empty() || f.starts_with("s:") || f == "$" || f == "q" { "*".into() } else { f.to_owned() }
}

// ---- scripts ----

/// A script of the repository WeeChat installs from (`script.scripts.url`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct RepoScript {
    /// With its extension, as WeeChat's `/script` names it (`go.py`).
    pub name: String,
    pub version: String,
    pub language: String,
    pub description: String,
    pub tags: Vec<String>,
    pub author: String,
    pub popularity: u32,
    /// Last update, `YYYY-MM-DD`.
    pub updated: String,
}

fn extension(language: &str) -> Option<&'static str> {
    Some(match language {
        "python" => "py",
        "perl" => "pl",
        "ruby" => "rb",
        "lua" => "lua",
        "tcl" => "tcl",
        "guile" => "scm",
        "javascript" => "js",
        "php" => "php",
        _ => return None,
    })
}

fn unescape_xml(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let Some(end) = rest.find(';').filter(|e| *e <= 10) else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let entity = &rest[1..end];
        let c = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            e if e.starts_with("#x") => u32::from_str_radix(&e[2..], 16).ok().and_then(char::from_u32),
            e if e.starts_with('#') => e[1..].parse().ok().and_then(char::from_u32),
            _ => None,
        };
        match c {
            Some(c) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn element<'a>(block: &'a str, tag: &str) -> Option<&'a str> {
    let open = format!("<{tag}>");
    let start = block.find(&open)? + open.len();
    let end = block[start..].find(&format!("</{tag}>"))? + start;
    Some(&block[start..end])
}

/// The scripts of WeeChat's `plugins.xml`, popular first then by name. Disabled scripts and
/// those for languages WeeChat has no plugin for are left out.
pub fn parse_plugins_xml(xml: &str) -> Vec<RepoScript> {
    let mut scripts = Vec::new();
    for block in xml.split("<plugin ").skip(1) {
        let block = block.split("</plugin>").next().unwrap_or(block);
        let text = |tag: &str| element(block, tag).map(|v| unescape_xml(v.trim())).unwrap_or_default();
        if !text("disabled").is_empty() {
            continue;
        }
        let language = text("language");
        let (Some(ext), name) = (extension(&language), text("name")) else { continue };
        if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || "_-".contains(c)) {
            continue;
        }
        scripts.push(RepoScript {
            name: format!("{name}.{ext}"),
            version: text("version"),
            description: text("desc_en"),
            tags: text("tags").split(',').map(str::trim).filter(|t| !t.is_empty()).map(str::to_owned).collect(),
            author: text("author"),
            popularity: text("popularity").parse().unwrap_or(0),
            updated: text("updated").chars().take(10).collect(),
            language,
        });
    }
    scripts.sort_by(|a, b| b.popularity.cmp(&a.popularity).then_with(|| a.name.cmp(&b.name)));
    scripts
}

/// What can be done to a script (`/script <action> <name>`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ScriptAction {
    Install,
    Remove,
    Load,
    Unload,
    Reload,
}

/// A script's name as WeeChat's `/script` takes it: `name.ext`.
pub fn check_script_name(name: &str) -> Result<(), String> {
    let ok = name.split_once('.').is_some_and(|(n, ext)| {
        !n.is_empty()
            && n.chars().all(|c| c.is_ascii_alphanumeric() || "_-".contains(c))
            && ["py", "pl", "rb", "lua", "tcl", "scm", "js", "php"].contains(&ext)
    });
    if ok { Ok(()) } else { Err(format!("“{name}” is not the name of a WeeChat script")) }
}

pub fn script_command(action: ScriptAction, name: &str) -> Result<String, String> {
    check_script_name(name)?;
    let verb = match action {
        ScriptAction::Install => "install",
        ScriptAction::Remove => "remove",
        ScriptAction::Load => "load",
        ScriptAction::Unload => "unload",
        ScriptAction::Reload => "reload",
    };
    Ok(format!("/script {verb} {name}"))
}

/// The scripts of a WeeChat.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct Scripts {
    /// Running now.
    pub loaded: Vec<weechat_api::Script>,
    /// Installed by `/script` (`name.ext`), loaded or not.
    pub installed: Vec<String>,
    /// WeeChat may download scripts (`script.scripts.download_enabled`, off until `/script
    /// enable`).
    pub downloads: bool,
}

/// The scripts `/script remove ` completes (those installed): `None` when the completion is
/// not `/script`'s (WeeChat completes nicks instead when none is installed).
pub fn installed_scripts(context: Option<&str>, list: &[String]) -> Vec<String> {
    if context != Some("command_arg") {
        return Vec::new();
    }
    list.iter().filter(|n| check_script_name(n).is_ok()).cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn options_are_told_apart_by_their_completion() {
        let o = |name, list: &[&str]| parse_option(name, Some("command_arg"), &s(list)).unwrap();
        let b = o("irc.server.x.tls", &["off", "on", "toggle", "null"]);
        assert_eq!((b.kind, b.value.as_deref(), b.nullable), (OptionKind::Boolean, Some("off"), true));
        let b = o("irc.server.x.autoconnect", &["null", "off", "on", "toggle"]);
        assert_eq!((b.kind, b.value, b.nullable), (OptionKind::Boolean, None, true));
        let e = o("weechat.look.align_end_of_lines", &["message", "buffer", "prefix", "suffix", "time", "++1", "--1"]);
        assert_eq!((e.kind, e.value.as_deref()), (OptionKind::Enum, Some("message")));
        assert_eq!(e.choices, ["message", "buffer", "prefix", "suffix", "time"]);
        let i = o("weechat.look.prefix_align_max", &["0", "++1"]);
        assert_eq!((i.kind, i.value.as_deref(), i.nullable), (OptionKind::Integer, Some("0"), false));
        let c = o("weechat.color.chat_nick", &["lightcyan", "black", "blue", "default", "0", "1", "2"]);
        assert_eq!((c.kind, c.value.as_deref()), (OptionKind::Color, Some("lightcyan")));
        let st = o("weechat.look.highlight", &["\"a \\\"b\\\" c\\\\d\"", "\"\""]);
        assert_eq!((st.kind, st.value.as_deref()), (OptionKind::String, Some("a \"b\" c\\d")));
        let st = o("irc.server.x.password", &["null", "\"\""]);
        assert_eq!((st.kind, st.value, st.nullable), (OptionKind::String, None, true));
        let null_int = o("irc.server.x.anti_flood", &["null"]);
        assert_eq!((null_int.value, null_int.nullable), (None, true));
        assert!(parse_option("no.such.option", Some("auto"), &s(&["#blether"])).is_none());
    }

    #[test]
    fn set_and_reset_commands() {
        let opt = |kind, choices: &[&str], nullable| OptionValue { name: "a.b.c".into(), value: None, kind, choices: s(choices), nullable };
        assert_eq!(set_command(&opt(OptionKind::String, &[], false), "say \"hi\" \\o/").unwrap(), r#"/set a.b.c "say \"hi\" \\o/""#);
        assert_eq!(set_command(&opt(OptionKind::Boolean, &[], false), "on").unwrap(), "/set a.b.c on");
        assert!(set_command(&opt(OptionKind::Boolean, &[], false), "on;/quit").is_err());
        assert_eq!(set_command(&opt(OptionKind::Enum, &["x", "y"], false), "y").unwrap(), "/set a.b.c y");
        assert!(set_command(&opt(OptionKind::Enum, &["x", "y"], false), "z").is_err());
        assert_eq!(set_command(&opt(OptionKind::Integer, &[], false), " 42 ").unwrap(), "/set a.b.c 42");
        assert!(set_command(&opt(OptionKind::Integer, &[], false), "4 2").is_err());
        assert_eq!(set_command(&opt(OptionKind::Color, &[], false), "*lightred").unwrap(), "/set a.b.c *lightred");
        assert!(set_command(&opt(OptionKind::Color, &[], false), "red;/quit").is_err());
        assert!(set_command(&opt(OptionKind::String, &[], false), "a\nb").is_err());
        assert_eq!(reset_command(&opt(OptionKind::String, &[], true)).unwrap(), "/unset a.b.c");
        assert_eq!(reset_command(&opt(OptionKind::String, &[], false)).unwrap(), "/reset a.b.c");
        let bad = OptionValue { name: "a.b.c d".into(), ..opt(OptionKind::String, &[], false) };
        assert!(set_command(&bad, "x").is_err() && reset_command(&bad).is_err());
        assert!(check_option_name("irc.server.libera.tls").is_ok());
        assert!(check_option_name("weechat.notify.irc.libera.#rust").is_ok());
        assert!(check_option_name("tls").is_err());
        assert!(check_option_name("a..b").is_err());
    }

    #[test]
    fn help_is_read_from_the_core_buffer() {
        let lines = s(&[
            "something before",
            "Option \"weechat.look.align_end_of_lines\":",
            "  description: alignment for end of lines",
            "  type: enum",
            "  values: \"time\", \"buffer\", \"prefix\", \"suffix\", \"message\"",
            "  default value: \"message\"",
            "  current value: \"message\"",
            "",
            "Option \"other\":",
        ]);
        assert!(help_complete("weechat.look.align_end_of_lines", &lines));
        let h = parse_help("weechat.look.align_end_of_lines", &lines).unwrap();
        assert_eq!(h.description, "alignment for end of lines");
        assert_eq!(h.kind, "enum");
        assert_eq!(h.default.as_deref(), Some("\"message\""));
        let undefined = s(&["Option \"irc.server.x.tls\":", "  description: use TLS", "  type: boolean", "  default value: (undefined)"]);
        assert!(!help_complete("irc.server.x.tls", &undefined));
        assert_eq!(parse_help("irc.server.x.tls", &undefined).unwrap().default, None);
        assert!(parse_help("nope", &lines).is_none());
    }

    #[test]
    fn networks_from_their_options() {
        let names = s(&["irc.server.libera.addresses", "irc.server.libera.tls", "irc.server.OFTC.addresses", "irc.server_default.addresses"]);
        assert_eq!(server_names(&names), ["libera", "OFTC"]);
        let values = |o: &str| match o {
            "addresses" => Some("irc.libera.chat/6697, alt.libera.chat/6697".into()),
            "nicks" => Some("ada,ada_".into()),
            "autojoin" => Some("#rust,#weechat".into()),
            "sasl_username" => Some("ada".into()),
            "sasl_password" => Some("${sec.data.blether_libera_sasl}".into()),
            _ => None,
        };
        let defaults = |o: &str| match o {
            "tls" => Some("on".into()),
            "autoconnect" => Some("off".into()),
            _ => None,
        };
        let n = network("libera", values, defaults, true);
        assert_eq!(n.addresses, ["irc.libera.chat/6697", "alt.libera.chat/6697"]);
        assert!(n.tls && !n.autoconnect && n.logs);
        assert_eq!(n.nicks, ["ada", "ada_"]);
        assert_eq!(n.channels, ["#rust", "#weechat"]);
        assert_eq!((n.sign_in.as_str(), n.sasl_username.as_str()), ("sasl", "ada"));
        assert_eq!(
            remove_network_commands("libera", &s(&["blether_libera_sasl"])).unwrap(),
            ["/disconnect libera", "/server del libera", "/secure del blether_libera_sasl", "/save"]
        );
        assert!(remove_network_commands("lib era", &[]).is_err());
    }

    #[test]
    fn joining_and_listing_channels() {
        assert_eq!(join_command("libera", "#rust", None).unwrap(), "/join #rust");
        assert_eq!(join_command("libera", " rust ", Some("")).unwrap(), "/join #rust");
        assert_eq!(join_command("libera", "#secret", Some("k3y")).unwrap(), "/join #secret k3y");
        assert!(join_command("libera", "#a,#b", None).is_err());
        assert!(join_command("libera", "#a b", None).is_err());
        assert!(join_command("libera", "#a", Some("k y")).is_err());
        assert!(join_command("lib era", "#a", None).is_err());
        assert_eq!(parse_list_title("12 channels (total: 340) | Filter: rust | Sort: ~name2"), Some((12, 340)));
        assert_eq!(parse_list_title("Empty"), None);
        assert_eq!(
            parse_list_line("#weechat       3  WeeChat: the extensible chat client"),
            Some(Channel { name: "#weechat".into(), users: 3, topic: "WeeChat: the extensible chat client".into() })
        );
        assert_eq!(parse_list_line("#blether       3  "), Some(Channel { name: "#blether".into(), users: 3, topic: String::new() }));
        assert_eq!(parse_list_line("Empty list of channels, try \"$\" to refresh list"), None);
        assert_eq!(list_filter(" rust "), "rust");
        assert_eq!(list_filter(""), "*");
        assert_eq!(list_filter("/quit"), "quit");
        assert_eq!(list_filter("s:-users"), "*");
        assert_eq!(list_filter("q"), "*");
    }

    #[test]
    fn scripts_from_the_repository() {
        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<plugins>
  <plugin id="1"><popularity>0</popularity><name>weetris</name><version>1.1</version><language>python</language>
    <tags>game,py3</tags><desc_en>Tetris-like game &amp; more.</desc_en><disabled></disabled><author>FlashCode</author>
    <updated>2025-10-04 13:45:57+00:00</updated></plugin>
  <plugin id="2"><popularity>1</popularity><name>go</name><version>3.1.1</version><language>python</language>
    <tags>buffer</tags><desc_en>Quick jump to buffers.</desc_en><disabled></disabled><author>a</author><updated>2024-01-01</updated></plugin>
  <plugin id="3"><popularity>1</popularity><name>old</name><version>1</version><language>perl</language>
    <desc_en>x</desc_en><disabled>broken</disabled></plugin>
  <plugin id="4"><popularity>1</popularity><name>bad name</name><version>1</version><language>perl</language><disabled></disabled></plugin>
</plugins>"#;
        let scripts = parse_plugins_xml(xml);
        assert_eq!(scripts.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["go.py", "weetris.py"]);
        assert_eq!(scripts[1].description, "Tetris-like game & more.");
        assert_eq!(scripts[1].tags, ["game", "py3"]);
        assert_eq!(scripts[1].updated, "2025-10-04");
        assert_eq!(script_command(ScriptAction::Install, "go.py").unwrap(), "/script install go.py");
        assert!(script_command(ScriptAction::Install, "go.exe").is_err());
        assert!(script_command(ScriptAction::Remove, "go.py;/quit").is_err());
        assert_eq!(installed_scripts(Some("command_arg"), &s(&["go.py", "highmon.pl"])), ["go.py", "highmon.pl"]);
        assert!(installed_scripts(Some("auto"), &s(&["#blether"])).is_empty());
        assert_eq!(unescape_xml("a &lt;b&gt; &#233; &#xE9; & c"), "a <b> é é & c");
    }
}
