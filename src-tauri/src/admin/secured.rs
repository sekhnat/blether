//! WeeChat's secured data (`/secure`): passwords and other secrets kept encrypted in
//! `sec.conf`, used in options as `${sec.data.<name>}`. Their names come from the completion of
//! `/secure del`; their values are never read. Whether a passphrase is set is read from
//! WeeChat's `/secure` buffer.

use serde::Serialize;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct SecuredData {
    pub names: Vec<String>,
    /// A passphrase encrypts them on disk; `None` when WeeChat's words were not understood.
    pub passphrase: Option<bool>,
    /// `sec.crypt.passphrase_command`: a command WeeChat runs when it starts to get the
    /// passphrase.
    pub passphrase_command: String,
}

/// A name for secured data: letters, digits, `_`, `-` and `.`.
pub fn check_secured_name(name: &str) -> Result<(), String> {
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || "_-.".contains(c)) {
        return Err(format!("“{name}” cannot be a name for secured data: letters, digits, _, - and . only"));
    }
    Ok(())
}

pub fn secured_set_command(name: &str, value: &str) -> Result<String, String> {
    check_secured_name(name)?;
    if value.is_empty() || value.chars().any(char::is_control) {
        return Err("a value, on one line".into());
    }
    Ok(format!("/secure set {name} {value}"))
}

/// `/secure passphrase`: a new one, or none (`-delete`: the data is then kept unencrypted).
pub fn passphrase_command(passphrase: Option<&str>) -> Result<String, String> {
    match passphrase {
        None => Ok("/secure passphrase -delete".into()),
        Some(p) if p.is_empty() || p.chars().any(char::is_control) => Err("a passphrase, on one line".into()),
        Some(p) if p.trim() == "-delete" => Err("that is WeeChat's word for removing the passphrase".into()),
        Some(p) => Ok(format!("/secure passphrase {p}")),
    }
}

/// Whether a passphrase is set, from the lines of WeeChat's `/secure` buffer (its third line
/// says "Passphrase is set" or "Passphrase is not set").
pub fn parse_passphrase_state(lines: &[String]) -> Option<bool> {
    let line = lines.iter().map(|l| l.trim()).find(|l| l.starts_with("Passphrase is "))?;
    match line {
        "Passphrase is set" => Some(true),
        "Passphrase is not set" => Some(false),
        _ => None,
    }
}

/// The options whose value uses a secured data (`${sec.data.<name>}`).
pub fn options_using(name: &str, options: &[(String, Option<String>)]) -> Vec<String> {
    let needle = format!("${{sec.data.{name}}}");
    options.iter().filter(|(_, v)| v.as_deref().is_some_and(|v| v.contains(&needle))).map(|(n, _)| n.clone()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secured_data_commands_and_reading() {
        assert_eq!(secured_set_command("libera_pw", "a b \"c\"").unwrap(), "/secure set libera_pw a b \"c\"");
        assert!(secured_set_command("a b", "x").is_err() && secured_set_command("a", "").is_err() && secured_set_command("a", "x\ny").is_err());
        assert_eq!(passphrase_command(Some("long pass phrase")).unwrap(), "/secure passphrase long pass phrase");
        assert_eq!(passphrase_command(None).unwrap(), "/secure passphrase -delete");
        assert!(passphrase_command(Some("-delete")).is_err() && passphrase_command(Some("")).is_err());
        let lines = |l: &str| vec!["Hash algo: sha256".to_owned(), String::new(), l.to_owned()];
        assert_eq!(parse_passphrase_state(&lines("Passphrase is set")), Some(true));
        assert_eq!(parse_passphrase_state(&lines("Passphrase is not set")), Some(false));
        assert_eq!(parse_passphrase_state(&lines("Phrase secrète définie")), None);
        let opts = vec![
            ("irc.server.libera.sasl_password".to_owned(), Some("${sec.data.libera}".to_owned())),
            ("irc.server.oftc.password".to_owned(), Some("${sec.data.libera2}".to_owned())),
            ("relay.network.password".to_owned(), None),
        ];
        assert_eq!(options_using("libera", &opts), ["irc.server.libera.sasl_password"]);
    }
}
