//! A network account with NickServ (identify, register, take back the nick), and how the
//! network's own sign-in went: SASL's numerics when it reconnects.

use serde::{Deserialize, Serialize};

/// What to ask NickServ.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AccountAction {
    /// Sign in to an account (`account`: when it is not the nick used now).
    Identify { account: Option<String>, password: String },
    /// Register the nick used now as an account.
    Register { password: String, email: Option<String> },
    /// Disconnect whoever uses the account's nick (`GHOST`).
    Ghost { nick: String },
}

fn word(what: &str, w: &str) -> Result<(), String> {
    if w.is_empty() || w.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(format!("{what} is one word, without spaces"));
    }
    Ok(())
}

/// The command for the network's server buffer. WeeChat hides the password where it shows the
/// message (`irc.look.nicks_hide_password`, NickServ by default).
pub fn account_command(action: &AccountAction) -> Result<String, String> {
    Ok(match action {
        AccountAction::Identify { account, password } => {
            word("a password", password)?;
            match account.as_deref().map(str::trim).filter(|a| !a.is_empty()) {
                Some(a) => {
                    word("an account", a)?;
                    format!("/msg NickServ IDENTIFY {a} {password}")
                }
                None => format!("/msg NickServ IDENTIFY {password}"),
            }
        }
        AccountAction::Register { password, email } => {
            word("a password", password)?;
            match email.as_deref().map(str::trim).filter(|e| !e.is_empty()) {
                Some(e) if !e.contains('@') => return Err(format!("“{e}” is not an email address")),
                Some(e) => {
                    word("an email address", e)?;
                    format!("/msg NickServ REGISTER {password} {e}")
                }
                None => format!("/msg NickServ REGISTER {password}"),
            }
        }
        AccountAction::Ghost { nick } => {
            word("a nick", nick.trim())?;
            format!("/msg NickServ GHOST {}", nick.trim())
        }
    })
}

/// How a sign-in went.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct SignInResult {
    /// `None`: the server said nothing that tells (no SASL, or no answer in time).
    pub ok: Option<bool>,
    /// What the server or NickServ said (colours stripped), last lines first.
    pub messages: Vec<String>,
}

/// SASL's numerics (as WeeChat's `irc_<numeric>` tags): success, then failures.
pub const SASL_OK: [&str; 2] = ["irc_903", "irc_900"];
pub const SASL_FAILED: [&str; 5] = ["irc_904", "irc_905", "irc_906", "irc_902", "irc_908"];

/// The result from the tags and messages of the lines a reconnection printed.
pub fn sasl_result(lines: &[(Vec<String>, String)]) -> SignInResult {
    let has = |tags: &Vec<String>, set: &[&str]| tags.iter().any(|t| set.contains(&t.as_str()));
    let ok = if lines.iter().any(|(t, _)| has(t, &SASL_FAILED)) {
        Some(false)
    } else if lines.iter().any(|(t, _)| has(t, &SASL_OK)) {
        Some(true)
    } else {
        None
    };
    let messages =
        lines.iter().filter(|(t, _)| has(t, &SASL_OK) || has(t, &SASL_FAILED)).map(|(_, m)| m.clone()).collect();
    SignInResult { ok, messages }
}

/// Whether the reconnection is over: SASL answered, or the server welcomed the user (001).
pub fn sign_in_over(lines: &[(Vec<String>, String)]) -> bool {
    lines.iter().any(|(t, _)| t.iter().any(|t| t == "irc_903" || t == "irc_001" || SASL_FAILED.contains(&t.as_str())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nickserv_commands() {
        let id = |account: Option<&str>, password: &str| {
            account_command(&AccountAction::Identify { account: account.map(Into::into), password: password.into() })
        };
        assert_eq!(id(None, "hunter2").unwrap(), "/msg NickServ IDENTIFY hunter2");
        assert_eq!(id(Some("ada"), "hunter2").unwrap(), "/msg NickServ IDENTIFY ada hunter2");
        assert_eq!(id(Some(" "), "hunter2").unwrap(), "/msg NickServ IDENTIFY hunter2");
        assert!(id(None, "a b").is_err() && id(None, "").is_err() && id(Some("a b"), "x").is_err());
        let reg = |email: Option<&str>| account_command(&AccountAction::Register { password: "pw".into(), email: email.map(Into::into) });
        assert_eq!(reg(Some("a@b.org")).unwrap(), "/msg NickServ REGISTER pw a@b.org");
        assert_eq!(reg(None).unwrap(), "/msg NickServ REGISTER pw");
        assert!(reg(Some("nope")).is_err());
        assert_eq!(account_command(&AccountAction::Ghost { nick: "ada".into() }).unwrap(), "/msg NickServ GHOST ada");
    }

    #[test]
    fn sasl_results() {
        let l = |tag: &str, m: &str| (vec![tag.to_owned(), "irc_numeric".to_owned()], m.to_owned());
        let ok = sasl_result(&[l("irc_900", "You are now logged in as ada"), l("irc_903", "SASL authentication successful")]);
        assert_eq!(ok.ok, Some(true));
        assert_eq!(ok.messages.len(), 2);
        assert_eq!(sasl_result(&[l("irc_904", "SASL authentication failed")]).ok, Some(false));
        assert_eq!(sasl_result(&[l("irc_001", "Welcome")]).ok, None);
        assert!(sign_in_over(&[l("irc_001", "Welcome")]) && !sign_in_over(&[l("irc_900", "")]));
    }
}
