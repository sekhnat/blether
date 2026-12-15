//! WeeChat's plugins (`/plugin`): those loaded (the completion of `/plugin unload`), those it
//! can load (of `/plugin load`), and those it loads when it starts (`weechat.plugin.autoload`).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct Plugin {
    pub name: String,
    pub loaded: bool,
    /// WeeChat loads it when it starts.
    pub autoload: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct Plugins {
    pub plugins: Vec<Plugin>,
    /// `weechat.plugin.autoload` as it is (`*,!tcl`).
    pub autoload: String,
}

/// Whether a name matches a pattern of `autoload` (`*` for any text), case ignored.
fn glob(pattern: &str, name: &str) -> bool {
    let (p, n) = (pattern.to_lowercase(), name.to_lowercase());
    let parts: Vec<&str> = p.split('*').collect();
    if parts.len() == 1 {
        return p == n;
    }
    let mut rest = n.as_str();
    for (i, part) in parts.iter().enumerate() {
        if i == 0 {
            let Some(r) = rest.strip_prefix(part) else { return false };
            rest = r;
        } else if i == parts.len() - 1 {
            return rest.ends_with(part);
        } else {
            let Some(at) = rest.find(part) else { return false };
            rest = &rest[at + part.len()..];
        }
    }
    true
}

/// Whether WeeChat loads a plugin when it starts: a pattern of `autoload` matches it and none
/// of its `!` patterns does.
pub fn autoloads(autoload: &str, name: &str) -> bool {
    let patterns: Vec<&str> = autoload.split(',').map(str::trim).filter(|p| !p.is_empty()).collect();
    let excluded = patterns.iter().filter_map(|p| p.strip_prefix('!')).any(|p| glob(p, name));
    !excluded && patterns.iter().filter(|p| !p.starts_with('!')).any(|p| glob(p, name))
}

/// `autoload` changed so that a plugin is loaded when WeeChat starts, or not.
pub fn autoload_with(autoload: &str, name: &str, on: bool) -> String {
    let mut patterns: Vec<String> = autoload.split(',').map(str::trim).filter(|p| !p.is_empty()).map(str::to_owned).collect();
    if on {
        patterns.retain(|p| !p.strip_prefix('!').is_some_and(|p| glob(p, name)));
        if !autoloads(&patterns.join(","), name) {
            patterns.push(name.to_owned());
        }
    } else {
        patterns.retain(|p| !p.eq_ignore_ascii_case(name));
        if autoloads(&patterns.join(","), name) {
            patterns.push(format!("!{name}"));
        }
    }
    patterns.join(",")
}

pub fn plugins(loaded: &[String], available: &[String], autoload: &str) -> Plugins {
    let mut names: Vec<&String> = available.iter().chain(loaded).filter(|n| check_plugin_name(n).is_ok()).collect();
    names.sort_by_key(|n| n.to_lowercase());
    names.dedup();
    Plugins {
        plugins: names.into_iter().map(|n| Plugin { name: n.clone(), loaded: loaded.contains(n), autoload: autoloads(autoload, n) }).collect(),
        autoload: autoload.to_owned(),
    }
}

pub fn check_plugin_name(name: &str) -> Result<(), String> {
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || "_-.".contains(c)) {
        return Err(format!("“{name}” is not the name of a WeeChat plugin"));
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PluginAction {
    Load,
    Unload,
    Reload,
}

/// The command; unloading the relay, which Blether talks to WeeChat through, is refused.
pub fn plugin_command(action: PluginAction, name: &str) -> Result<String, String> {
    check_plugin_name(name)?;
    if action == PluginAction::Unload && name == "relay" {
        return Err("Blether talks to WeeChat through the relay plugin: unloaded, it would be cut off".into());
    }
    let verb = match action {
        PluginAction::Load => "load",
        PluginAction::Unload => "unload",
        PluginAction::Reload => "reload",
    };
    Ok(format!("/plugin {verb} {name}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn plugins_and_autoload() {
        assert!(autoloads("*", "irc") && !autoloads("*,!irc", "irc") && autoloads("irc,relay", "relay") && !autoloads("irc", "tcl"));
        assert!(autoloads("*", "python") && !autoloads("*,!py*", "python") && autoloads("p*n", "python") && !autoloads("p*x", "python"));
        assert_eq!(autoload_with("*", "tcl", false), "*,!tcl");
        assert_eq!(autoload_with("*,!tcl", "tcl", true), "*");
        assert_eq!(autoload_with("irc,relay", "tcl", true), "irc,relay,tcl");
        assert_eq!(autoload_with("irc,relay,tcl", "tcl", false), "irc,relay");
        assert_eq!(autoload_with("*,!py*", "python", true), "*");
        let p = plugins(&s(&["irc", "relay"]), &s(&["irc", "relay", "ruby", "bad name"]), "*,!ruby");
        assert_eq!(p.plugins.iter().map(|p| (p.name.as_str(), p.loaded, p.autoload)).collect::<Vec<_>>(), [
            ("irc", true, true),
            ("relay", true, true),
            ("ruby", false, false)
        ]);
        assert_eq!(plugin_command(PluginAction::Reload, "relay").unwrap(), "/plugin reload relay");
        assert!(plugin_command(PluginAction::Unload, "relay").is_err());
        assert!(plugin_command(PluginAction::Load, "a b").is_err());
    }
}
