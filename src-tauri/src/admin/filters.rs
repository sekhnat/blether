//! WeeChat's filters (`/filter`): lines hidden in some buffers by their tags or text. WeeChat
//! has no option for them (they are a section of `weechat.conf`), so they are read from what
//! WeeChat gives clients: the names from the completion of `/filter del` (every filter) and
//! `/filter disable` (those enabled), the rest from `/filter list` in the core buffer.

use serde::{Deserialize, Serialize};

/// A filter of WeeChat.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Filter {
    pub name: String,
    pub enabled: bool,
    /// The buffers it applies to (`irc.libera.#rust`, `irc.*`, `*`; `!` excludes one).
    pub buffers: Vec<String>,
    /// The tags of the lines it hides (`irc_join,irc_part`; `+` joins tags that must all be
    /// there): `*` for any line.
    pub tags: String,
    /// The text of the lines it hides, a regular expression (`*`: any; `!` before it: lines
    /// that do not match; `\t` separates the prefix from the message).
    pub regex: String,
}

/// The filters of a WeeChat.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct Filters {
    /// Whether filtering is on (`/filter toggle`); `None` when WeeChat's words for it were not
    /// understood (another language).
    pub enabled: Option<bool>,
    pub filters: Vec<Filter>,
}

/// A filter's name as `/filter` takes it: one word, not one of `/filter`'s own (`@`, `-all`).
pub fn check_filter_name(name: &str) -> Result<(), String> {
    if name.is_empty() || name == "@" || name.starts_with('-') || name.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(format!("“{name}” cannot be the name of a filter: one word, without spaces"));
    }
    Ok(())
}

/// The command that adds a filter, or replaces the one of that name.
pub fn filter_add_command(f: &Filter) -> Result<String, String> {
    check_filter_name(&f.name)?;
    let buffers: Vec<&str> = f.buffers.iter().map(|b| b.trim()).filter(|b| !b.is_empty()).collect();
    if let Some(b) = buffers.iter().find(|b| b.chars().any(|c| c.is_whitespace() || c.is_control() || c == ',')) {
        return Err(format!("“{b}” is not a buffer name"));
    }
    let buffers = if buffers.is_empty() { "*".to_owned() } else { buffers.join(",") };
    let tags = f.tags.trim();
    if tags.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("tags are separated by commas, without spaces".into());
    }
    let tags = if tags.is_empty() { "*" } else { tags };
    let regex = f.regex.trim();
    if regex.chars().any(char::is_control) {
        return Err("the text cannot have line breaks".into());
    }
    if tags == "*" && (regex.is_empty() || regex == "*") {
        return Err("a filter needs tags or a text, else it hides every line".into());
    }
    let regex = if regex.is_empty() { "*" } else { regex };
    Ok(format!("/filter addreplace {} {buffers} {tags} {regex}", f.name))
}

/// The commands that save a filter edited (`old`: its name before, when it is renamed), keeping
/// it disabled if it was.
pub fn filter_save_commands(f: &Filter, old: Option<&str>) -> Result<Vec<String>, String> {
    let mut cmds = Vec::new();
    if let Some(old) = old.filter(|o| *o != f.name) {
        check_filter_name(old)?;
        check_filter_name(&f.name)?;
        cmds.push(format!("/filter rename {old} {}", f.name));
    }
    cmds.push(filter_add_command(f)?);
    if !f.enabled {
        cmds.push(format!("/filter disable {}", f.name));
    }
    cmds.push("/save weechat".into());
    Ok(cmds)
}

/// What can be done to a filter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FilterAction {
    Enable,
    Disable,
    Delete,
}

pub fn filter_action_commands(action: FilterAction, name: &str) -> Result<Vec<String>, String> {
    check_filter_name(name)?;
    let verb = match action {
        FilterAction::Enable => "enable",
        FilterAction::Disable => "disable",
        FilterAction::Delete => "del",
    };
    Ok(vec![format!("/filter {verb} {name}"), "/save weechat".into()])
}

/// The filters from `/filter list`'s lines (colours stripped) and the names completed: `all`
/// (`/filter del`) and `enabled` (`/filter disable`). A line is `  <name>: buffer: <buffers> /
/// tags: <tags> / regex: <regex>`; the words are WeeChat's (translated), so only their place
/// counts.
pub fn parse_filters(lines: &[String], all: &[String], enabled: &[String]) -> Filters {
    let mut names: Vec<&String> = all.iter().filter(|n| check_filter_name(n).is_ok()).collect();
    // A name that starts another (`a` and `ab`): the longer first.
    names.sort_by_key(|n| std::cmp::Reverse(n.len()));
    let mut filters = Vec::new();
    for line in lines {
        let Some(rest) = line.strip_prefix("  ") else { continue };
        let Some(name) = names.iter().find(|n| rest.starts_with(&format!("{n}: "))) else { continue };
        if filters.iter().any(|f: &Filter| &f.name == *name) {
            continue;
        }
        let rest = &rest[name.len() + 2..];
        let mut parts = rest.splitn(3, " / ");
        let value = |part: Option<&str>| part.and_then(|p| p.split_once(": ")).map(|(_, v)| v.to_owned());
        let (Some(buffers), Some(tags), Some(regex)) = (value(parts.next()), value(parts.next()), value(parts.next())) else { continue };
        filters.push(Filter {
            name: name.to_string(),
            enabled: enabled.contains(name),
            buffers: buffers.split(',').map(str::trim).filter(|b| !b.is_empty()).map(str::to_owned).collect(),
            tags,
            regex,
        });
    }
    // Those WeeChat named but the list did not show (a line not understood): still listed.
    for n in all.iter().filter(|n| check_filter_name(n).is_ok()) {
        if !filters.iter().any(|f| &f.name == n) {
            filters.push(Filter { name: n.clone(), enabled: enabled.contains(n), ..Default::default() });
        }
    }
    filters.sort_by_key(|f| f.name.to_lowercase());
    let state = lines.iter().map(|l| l.trim()).find(|l| !l.is_empty());
    let enabled = state.and_then(|l| {
        if l.ends_with(" disabled") {
            Some(false)
        } else if l.ends_with(" enabled") {
            Some(true)
        } else {
            None
        }
    });
    Filters { enabled, filters }
}

/// The first line of `/filter list`'s answer is there: WeeChat prints it all at once.
pub fn filters_complete(lines: &[String]) -> bool {
    lines.iter().any(|l| !l.trim().is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn filters_are_read_from_the_list_and_completions() {
        let lines = s(&[
            "",
            "Message filtering enabled",
            "Message filters:",
            "  nicks: buffer: irc.libera.#rust,irc.libera.#x / tags: nick_bot / regex: !^foo\\tbar / baz",
            "  joinquit: buffer: irc.* / tags: irc_join,irc_part,irc_quit / regex: *",
            "  odd line",
        ]);
        let f = parse_filters(&lines, &s(&["joinquit", "nicks", "lost"]), &s(&["nicks", "@"]));
        assert_eq!(f.enabled, Some(true));
        assert_eq!(f.filters.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["joinquit", "lost", "nicks"]);
        let n = &f.filters[2];
        assert!(n.enabled);
        assert_eq!(n.buffers, ["irc.libera.#rust", "irc.libera.#x"]);
        assert_eq!(n.tags, "nick_bot");
        assert_eq!(n.regex, "!^foo\\tbar / baz");
        assert!(!f.filters[0].enabled);
        assert_eq!(f.filters[0].tags, "irc_join,irc_part,irc_quit");
        assert!(f.filters[1].buffers.is_empty());
        let off = parse_filters(&s(&["Message filtering disabled", "No message filter defined"]), &[], &[]);
        assert_eq!(off, Filters { enabled: Some(false), filters: vec![] });
        assert_eq!(parse_filters(&s(&["Filtrage des messages activé"]), &[], &[]).enabled, None);
        assert!(filters_complete(&lines) && !filters_complete(&s(&["", " "])));
    }

    #[test]
    fn filter_commands() {
        let f = Filter { name: "smart".into(), enabled: true, buffers: s(&["irc.*", " "]), tags: "irc_smart_filter".into(), regex: "".into() };
        assert_eq!(filter_add_command(&f).unwrap(), "/filter addreplace smart irc.* irc_smart_filter *");
        let t = Filter { buffers: vec![], tags: "".into(), regex: "^<bot> hello world".into(), ..f.clone() };
        assert_eq!(filter_add_command(&t).unwrap(), "/filter addreplace smart * * ^<bot> hello world");
        assert!(filter_add_command(&Filter { tags: "*".into(), regex: "*".into(), ..f.clone() }).is_err());
        assert!(filter_add_command(&Filter { name: "a b".into(), ..f.clone() }).is_err());
        assert!(filter_add_command(&Filter { name: "-all".into(), ..f.clone() }).is_err());
        assert!(filter_add_command(&Filter { buffers: s(&["irc.a b"]), ..f.clone() }).is_err());
        assert!(filter_add_command(&Filter { tags: "a, b".into(), ..f.clone() }).is_err());
        assert!(filter_add_command(&Filter { regex: "a\nb".into(), ..f.clone() }).is_err());
        let off = Filter { enabled: false, ..f.clone() };
        assert_eq!(
            filter_save_commands(&off, Some("old")).unwrap(),
            ["/filter rename old smart", "/filter addreplace smart irc.* irc_smart_filter *", "/filter disable smart", "/save weechat"]
        );
        assert_eq!(filter_save_commands(&f, Some("smart")).unwrap().len(), 2);
        assert_eq!(filter_action_commands(FilterAction::Delete, "smart").unwrap()[0], "/filter del smart");
        assert!(filter_action_commands(FilterAction::Enable, "a;b c").is_err());
    }
}
