//! WeeChat's triggers (`/trigger`): commands run, or text changed, when something happens. Read
//! from their options (`trigger.trigger.<name>.<field>`); created with `/trigger addoff` and
//! filled in with `/set` (which quotes any text safely), then switched on.

use serde::{Deserialize, Serialize};

use super::{OptionKind, OptionValue, set_command};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Trigger {
    pub name: String,
    pub enabled: bool,
    /// `signal`, `print`, `command`, `timer`, `modifier`…
    pub hook: String,
    pub arguments: String,
    pub conditions: String,
    /// The text changed (`/regex/replace/var` …).
    pub regex: String,
    /// The commands run, separated by `;`.
    pub command: String,
    /// `ok`, `ok_eat` or `error`.
    pub return_code: String,
    /// `none`, `disable` or `delete`, after it ran.
    pub post_action: String,
}

/// The triggers of a WeeChat, and the names of its default ones (`/trigger restore`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct Triggers {
    pub triggers: Vec<Trigger>,
    pub defaults: Vec<String>,
}

pub const HOOKS: [&str; 12] =
    ["signal", "hsignal", "modifier", "line", "print", "command", "command_run", "timer", "config", "focus", "info", "info_hashtable"];
const RETURN_CODES: [&str; 3] = ["ok", "ok_eat", "error"];
const POST_ACTIONS: [&str; 3] = ["none", "disable", "delete"];
/// The fields set with `/set`, in that order (the hook last: it then hooks with the rest set).
const TEXT_FIELDS: [&str; 4] = ["arguments", "conditions", "regex", "command"];

/// The triggers from their options' names and values (`trigger.trigger.<name>.<field>`).
pub fn triggers(options: &[(String, Option<String>)]) -> Vec<Trigger> {
    let mut out: Vec<Trigger> = Vec::new();
    for (option, value) in options {
        let Some(rest) = option.strip_prefix("trigger.trigger.") else { continue };
        let Some((name, field)) = rest.rsplit_once('.') else { continue };
        let i = match out.iter().position(|t| t.name == name) {
            Some(i) => i,
            None => {
                out.push(Trigger { name: name.to_owned(), ..Default::default() });
                out.len() - 1
            }
        };
        let t = &mut out[i];
        let v = value.clone().unwrap_or_default();
        match field {
            "enabled" => t.enabled = v == "on",
            "hook" => t.hook = v,
            "arguments" => t.arguments = v,
            "conditions" => t.conditions = v,
            "regex" => t.regex = v,
            "command" => t.command = v,
            "return_code" => t.return_code = v,
            "post_action" => t.post_action = v,
            _ => {}
        }
    }
    out.sort_by_key(|t| t.name.to_lowercase());
    out
}

/// A trigger's name: one word, without `.` (its options are named after it).
pub fn check_trigger_name(name: &str) -> Result<(), String> {
    if name.is_empty() || name.starts_with('-') || name.chars().any(|c| c.is_whitespace() || c.is_control() || c == '.' || c == '"') {
        return Err(format!("“{name}” cannot be the name of a trigger: one word, without dots"));
    }
    Ok(())
}

/// The commands that save a trigger: created off (`new`) or renamed (`old`), its fields set,
/// then switched on if it is to be.
pub fn trigger_save_commands(t: &Trigger, old: Option<&str>, new: bool) -> Result<Vec<String>, String> {
    check_trigger_name(&t.name)?;
    if !HOOKS.contains(&t.hook.as_str()) {
        return Err(format!("“{}” is not a kind of trigger", t.hook));
    }
    let pick = |v: &str, all: &[&str], default: &str| -> Result<String, String> {
        let v = if v.is_empty() { default } else { v };
        if all.contains(&v) { Ok(v.to_owned()) } else { Err(format!("“{v}” is not one of {}", all.join(", "))) }
    };
    let return_code = pick(&t.return_code, &RETURN_CODES, "ok")?;
    let post_action = pick(&t.post_action, &POST_ACTIONS, "none")?;
    let mut cmds = Vec::new();
    if new {
        cmds.push(format!("/trigger addoff {} {}", t.name, t.hook));
    } else if let Some(old) = old.filter(|o| *o != t.name) {
        check_trigger_name(old)?;
        cmds.push(format!("/trigger rename {old} {}", t.name));
    }
    let option = |field: &str, kind: OptionKind, choices: &[&str]| OptionValue {
        name: format!("trigger.trigger.{}.{field}", t.name),
        value: None,
        kind,
        choices: choices.iter().map(|c| c.to_string()).collect(),
        nullable: false,
    };
    if !new {
        // Off while its fields change, so it never runs half changed.
        cmds.push(format!("/trigger disable {}", t.name));
    }
    for (field, value) in TEXT_FIELDS.iter().zip([&t.arguments, &t.conditions, &t.regex, &t.command]) {
        cmds.push(set_command(&option(field, OptionKind::String, &[]), value)?);
    }
    cmds.push(set_command(&option("return_code", OptionKind::Enum, &RETURN_CODES), &return_code)?);
    cmds.push(set_command(&option("post_action", OptionKind::Enum, &POST_ACTIONS), &post_action)?);
    cmds.push(set_command(&option("hook", OptionKind::Enum, &HOOKS), &t.hook)?);
    if t.enabled {
        cmds.push(format!("/trigger enable {}", t.name));
    }
    cmds.push("/save trigger".into());
    Ok(cmds)
}

/// What can be done to a trigger.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TriggerAction {
    Enable,
    Disable,
    /// Hooked again (a timer starts over).
    Restart,
    Delete,
    /// One of WeeChat's default triggers, added back as it was.
    Restore,
}

pub fn trigger_action_commands(action: TriggerAction, name: &str) -> Result<Vec<String>, String> {
    check_trigger_name(name)?;
    let verb = match action {
        TriggerAction::Enable => "enable",
        TriggerAction::Disable => "disable",
        TriggerAction::Restart => "restart",
        TriggerAction::Delete => "del",
        TriggerAction::Restore => "restore",
    };
    Ok(vec![format!("/trigger {verb} {name}"), "/save trigger".into()])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn o(name: &str, v: &str) -> (String, Option<String>) {
        (format!("trigger.trigger.{name}"), Some(v.to_owned()))
    }

    #[test]
    fn triggers_from_options() {
        let t = triggers(&[
            o("beep.enabled", "on"),
            o("beep.hook", "print"),
            o("beep.command", "/print -beep"),
            o("a.b.enabled", "off"),
            o("Away.hook", "timer"),
        ]);
        assert_eq!(t.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["a.b", "Away", "beep"]);
        assert!(t[2].enabled && t[2].hook == "print" && t[2].command == "/print -beep");
        assert!(!t[0].enabled);
    }

    #[test]
    fn trigger_commands() {
        let t = Trigger {
            name: "hi".into(),
            enabled: true,
            hook: "print".into(),
            arguments: "irc.*;irc_privmsg".into(),
            command: "/print said \"hi\"".into(),
            ..Default::default()
        };
        let cmds = trigger_save_commands(&t, None, true).unwrap();
        assert_eq!(cmds[0], "/trigger addoff hi print");
        assert!(cmds.contains(&"/set trigger.trigger.hi.arguments \"irc.*;irc_privmsg\"".to_owned()));
        assert!(cmds.contains(&"/set trigger.trigger.hi.command \"/print said \\\"hi\\\"\"".to_owned()));
        assert!(cmds.contains(&"/set trigger.trigger.hi.return_code ok".to_owned()));
        assert_eq!(&cmds[cmds.len() - 2..], ["/trigger enable hi", "/save trigger"]);
        let edited = trigger_save_commands(&Trigger { enabled: false, ..t.clone() }, Some("hey"), false).unwrap();
        assert_eq!(&edited[..2], ["/trigger rename hey hi", "/trigger disable hi"]);
        assert!(!edited.iter().any(|c| c == "/trigger enable hi"));
        assert!(trigger_save_commands(&Trigger { hook: "nope".into(), ..t.clone() }, None, true).is_err());
        assert!(trigger_save_commands(&Trigger { name: "a.b".into(), ..t.clone() }, None, true).is_err());
        assert!(trigger_save_commands(&Trigger { return_code: "maybe".into(), ..t.clone() }, None, true).is_err());
        assert!(trigger_save_commands(&Trigger { command: "a\nb".into(), ..t.clone() }, None, true).is_err());
        assert_eq!(trigger_action_commands(TriggerAction::Restore, "beep").unwrap()[0], "/trigger restore beep");
    }
}
