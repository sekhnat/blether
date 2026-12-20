//! WeeChat's aliases (`/alias`): commands of the user's own, read from their options
//! (`alias.cmd.<name>`, `alias.completion.<name>`) and changed with `/alias`.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Alias {
    /// Without `/` (`j` runs as `/j`).
    pub name: String,
    /// What it runs (`/join`, or several separated by `;`; `$1`, `$*`… are its arguments).
    pub command: String,
    /// How its arguments are completed (`%(nicks)`), when not as the command's.
    pub completion: Option<String>,
}

/// The aliases from their options' names and values.
pub fn aliases(commands: &[(String, Option<String>)], completions: &[(String, Option<String>)]) -> Vec<Alias> {
    let mut out: Vec<Alias> = commands
        .iter()
        .filter_map(|(option, value)| {
            let name = option.strip_prefix("alias.cmd.")?;
            let completion = completions.iter().find(|(o, _)| o.strip_prefix("alias.completion.") == Some(name)).and_then(|(_, v)| v.clone());
            Some(Alias { name: name.to_owned(), command: value.clone().unwrap_or_default(), completion: completion.filter(|c| !c.is_empty()) })
        })
        .collect();
    out.sort_by_key(|a| a.name.to_lowercase());
    out
}

/// An alias's name as `/alias` takes it: one word, no `/` first.
pub fn check_alias_name(name: &str) -> Result<(), String> {
    if name.is_empty() || name.starts_with('/') || name.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(format!("“{name}” cannot be an alias: one word, without / first"));
    }
    Ok(())
}

/// The commands that save an alias (`old`: its name before, when renamed).
pub fn alias_save_commands(a: &Alias, old: Option<&str>) -> Result<Vec<String>, String> {
    check_alias_name(&a.name)?;
    let command = a.command.trim();
    if command.is_empty() {
        return Err("what the alias runs".into());
    }
    if command.chars().any(char::is_control) {
        return Err("the command is one line (several are separated by ;)".into());
    }
    let mut cmds = Vec::new();
    if let Some(old) = old.filter(|o| *o != a.name) {
        check_alias_name(old)?;
        cmds.push(format!("/alias rename {old} {}", a.name));
    }
    match a.completion.as_deref().map(str::trim).filter(|c| !c.is_empty()) {
        Some(c) if c.chars().any(|ch| ch.is_whitespace() || ch.is_control()) => return Err("a completion is one word (%(nicks), %%join…)".into()),
        Some(c) => cmds.push(format!("/alias addreplacecompletion {c} {} {command}", a.name)),
        None => {
            cmds.push(format!("/alias addreplace {} {command}", a.name));
            // A completion it had is dropped.
            cmds.push(format!("/unset alias.completion.{}", a.name));
        }
    }
    cmds.push("/save alias".into());
    Ok(cmds)
}

pub fn alias_delete_commands(name: &str) -> Result<Vec<String>, String> {
    check_alias_name(name)?;
    Ok(vec![format!("/alias del {name}"), "/save alias".into()])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn o(name: &str, v: Option<&str>) -> (String, Option<String>) {
        (name.to_owned(), v.map(str::to_owned))
    }

    #[test]
    fn aliases_from_options_and_commands() {
        let a = aliases(
            &[o("alias.cmd.j", Some("join")), o("alias.cmd.Bye", Some("quit")), o("other.x", Some("y"))],
            &[o("alias.completion.j", Some("%(irc_channels)"))],
        );
        assert_eq!(a.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(), ["Bye", "j"]);
        assert_eq!(a[1].completion.as_deref(), Some("%(irc_channels)"));
        assert_eq!(a[0].completion, None);
        let al = |name: &str, command: &str, completion: Option<&str>| Alias {
            name: name.into(),
            command: command.into(),
            completion: completion.map(Into::into),
        };
        assert_eq!(
            alias_save_commands(&al("hi", " /say hello $1;/away ", None), Some("hey")).unwrap(),
            ["/alias rename hey hi", "/alias addreplace hi /say hello $1;/away", "/unset alias.completion.hi", "/save alias"]
        );
        assert_eq!(
            alias_save_commands(&al("k", "/kick $*", Some("%(nicks)")), Some("k")).unwrap()[0],
            "/alias addreplacecompletion %(nicks) k /kick $*"
        );
        assert!(alias_save_commands(&al("/k", "x", None), None).is_err());
        assert!(alias_save_commands(&al("a b", "x", None), None).is_err());
        assert!(alias_save_commands(&al("k", " ", None), None).is_err());
        assert!(alias_save_commands(&al("k", "a\nb", None), None).is_err());
        assert!(alias_save_commands(&al("k", "x", Some("a b")), None).is_err());
        assert_eq!(alias_delete_commands("k").unwrap()[0], "/alias del k");
    }
}
