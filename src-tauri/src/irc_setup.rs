//! "Set up your IRC" for the WeeChat Blether runs on this computer (spec
//! ergonomics-and-history G18): the WeeChat commands that add (or update) a network, run on
//! the core buffer. Passwords go to WeeChat's secure data (`/secure set`) and the options
//! only refer to them (`${sec.data.…}`); Blether never stores or logs them.

use serde::Deserialize;

/// A network offered in the form. Hosts and TLS ports from each network's own pages
/// (checked 2026-12-10): libera.chat/guides/connect, oftc.net, hackint.org/connect,
/// snoonet.org/irc-servers; Rizon from third-party guides (6697 is its TLS port).
pub struct Preset {
    pub key: &'static str,
    pub label: &'static str,
    pub host: &'static str,
    pub port: u16,
}

pub const PRESETS: [Preset; 5] = [
    Preset { key: "libera", label: "Libera Chat", host: "irc.libera.chat", port: 6697 },
    Preset { key: "oftc", label: "OFTC", host: "irc.oftc.net", port: 6697 },
    Preset { key: "hackint", label: "hackint", host: "irc.hackint.org", port: 6697 },
    Preset { key: "snoonet", label: "Snoonet", host: "irc.snoonet.org", port: 6697 },
    Preset { key: "rizon", label: "Rizon", host: "irc.rizon.net", port: 6697 },
];

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SignIn {
    None,
    /// The server password, which IRC networks pass to NickServ.
    NickServ {
        password: String,
    },
    Sasl {
        username: String,
        password: String,
    },
    /// Editing a network: leave its sign-in as it is.
    Keep,
}

/// The form, as the UI sends it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct IrcSetup {
    /// WeeChat's name for the network (`irc.server.<name>`).
    pub name: String,
    pub host: String,
    pub port: u16,
    pub tls: bool,
    pub nick: String,
    pub sign_in: SignIn,
    pub channels: Vec<String>,
    /// Connect when WeeChat starts.
    pub autoconnect: bool,
    /// Keep channel logs in WeeChat (its logger plugin).
    pub logs: bool,
}

/// A name WeeChat accepts for a network, from its host ("irc.libera.chat" → "libera").
pub fn network_name(host: &str) -> String {
    let host = host.trim().to_ascii_lowercase();
    let host = host.strip_prefix("irc.").unwrap_or(&host);
    let first = host.split('.').next().unwrap_or_default();
    let name: String = first.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').collect();
    if name.is_empty() || name.starts_with(|c: char| c.is_ascii_digit()) { format!("net{name}") } else { name }
}

fn plain(what: &str, value: &str) -> Result<(), String> {
    if value.is_empty() || value.chars().any(|c| c.is_whitespace() || c.is_control() || c == '"' || c == ';' || c == ',') {
        return Err(format!("{what} cannot be empty or contain spaces, quotes, commas or semicolons"));
    }
    Ok(())
}

fn secret(what: &str, value: &str) -> Result<(), String> {
    if value.is_empty() || value.chars().any(char::is_control) {
        return Err(format!("{what} cannot be empty or contain line breaks"));
    }
    Ok(())
}

/// The commands, in order, all for the core buffer. `existing`: WeeChat already has a network
/// by that name, which is then updated rather than added again.
pub fn setup_commands(f: &IrcSetup, existing: bool) -> Result<Vec<String>, String> {
    if f.name.is_empty() || !f.name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return Err("the network name can only have letters, digits, - and _".into());
    }
    plain("The server", &f.host)?;
    plain("The nick", &f.nick)?;
    if f.port == 0 {
        return Err("the port must be a number from 1 to 65535".into());
    }
    for c in &f.channels {
        plain("A channel", c)?;
        if !c.starts_with(['#', '&', '+', '!']) {
            return Err(format!("{c} is not a channel name (they start with #)"));
        }
    }
    let n = &f.name;
    let opt = |o: &str| format!("irc.server.{n}.{o}");
    let tls = if f.tls { "on" } else { "off" };
    let mut cmds = Vec::new();
    if existing {
        cmds.push(format!("/set {} \"{}/{}\"", opt("addresses"), f.host, f.port));
        cmds.push(format!("/set {} {tls}", opt("tls")));
    } else {
        cmds.push(format!("/server add {n} {}/{} {}", f.host, f.port, if f.tls { "-tls" } else { "-notls" }));
    }
    cmds.push(format!("/set {} \"{}\"", opt("nicks"), f.nick));
    let pass_key = format!("blether_{n}_pass");
    let sasl_key = format!("blether_{n}_sasl");
    match &f.sign_in {
        SignIn::Keep => {}
        SignIn::NickServ { password } => {
            secret("The password", password)?;
            cmds.push(format!("/secure set {pass_key} {password}"));
            cmds.push(format!("/set {} \"${{sec.data.{pass_key}}}\"", opt("password")));
        }
        _ => cmds.push(format!("/unset {}", opt("password"))),
    }
    match &f.sign_in {
        SignIn::Sasl { username, password } => {
            plain("The account name", username)?;
            secret("The password", password)?;
            cmds.push(format!("/secure set {sasl_key} {password}"));
            cmds.push(format!("/set {} plain", opt("sasl_mechanism")));
            cmds.push(format!("/set {} \"{username}\"", opt("sasl_username")));
            cmds.push(format!("/set {} \"${{sec.data.{sasl_key}}}\"", opt("sasl_password")));
        }
        SignIn::Keep => {}
        _ => {
            cmds.push(format!("/unset {}", opt("sasl_username")));
            cmds.push(format!("/unset {}", opt("sasl_password")));
        }
    }
    cmds.push(format!("/set {} \"{}\"", opt("autojoin"), f.channels.join(",")));
    cmds.push(format!("/set {} {}", opt("autoconnect"), if f.autoconnect { "on" } else { "off" }));
    if f.logs {
        cmds.push(format!("/unset logger.level.irc.{n}"));
    } else {
        cmds.push(format!("/set logger.level.irc.{n} 0"));
    }
    if existing {
        cmds.push(format!("/disconnect {n}"));
    }
    cmds.push(format!("/connect {n}"));
    cmds.push("/save".into());
    Ok(cmds)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn form(sign_in: SignIn) -> IrcSetup {
        IrcSetup {
            name: "libera".into(),
            host: "irc.libera.chat".into(),
            port: 6697,
            tls: true,
            nick: "ada".into(),
            sign_in,
            channels: vec!["#weechat".into(), "#rust".into()],
            autoconnect: true,
            logs: false,
        }
    }

    #[test]
    fn commands_for_a_new_network() {
        let cmds = setup_commands(&form(SignIn::None), false).unwrap();
        assert_eq!(
            cmds,
            [
                "/server add libera irc.libera.chat/6697 -tls",
                "/set irc.server.libera.nicks \"ada\"",
                "/unset irc.server.libera.password",
                "/unset irc.server.libera.sasl_username",
                "/unset irc.server.libera.sasl_password",
                "/set irc.server.libera.autojoin \"#weechat,#rust\"",
                "/set irc.server.libera.autoconnect on",
                "/set logger.level.irc.libera 0",
                "/connect libera",
                "/save",
            ]
        );
    }

    #[test]
    fn passwords_go_to_secure_data_only() {
        let sasl = setup_commands(&form(SignIn::Sasl { username: "ada".into(), password: "s3cr\"t pw".into() }), true).unwrap();
        assert_eq!(sasl[0], "/set irc.server.libera.addresses \"irc.libera.chat/6697\"");
        assert!(sasl.contains(&"/secure set blether_libera_sasl s3cr\"t pw".to_owned()));
        assert!(sasl.contains(&"/set irc.server.libera.sasl_password \"${sec.data.blether_libera_sasl}\"".to_owned()));
        assert!(sasl.contains(&"/set irc.server.libera.sasl_username \"ada\"".to_owned()));
        assert!(sasl.contains(&"/disconnect libera".to_owned()));
        assert!(!sasl.iter().any(|c| c.starts_with("/server add")), "an existing network is updated");
        let nickserv = setup_commands(&form(SignIn::NickServ { password: "hunter2".into() }), false).unwrap();
        assert!(nickserv.contains(&"/set irc.server.libera.password \"${sec.data.blether_libera_pass}\"".to_owned()));
        for cmds in [&sasl, &nickserv] {
            let with_pw: Vec<_> = cmds.iter().filter(|c| c.contains("s3cr") || c.contains("hunter2")).collect();
            assert_eq!(with_pw.len(), 1, "{with_pw:?}");
            assert!(with_pw[0].starts_with("/secure set "));
        }
    }

    #[test]
    fn editing_can_keep_the_sign_in() {
        let cmds = setup_commands(&form(SignIn::Keep), true).unwrap();
        assert!(!cmds.iter().any(|c| c.contains("password") || c.contains("sasl")), "{cmds:?}");
        assert!(cmds.contains(&"/set irc.server.libera.nicks \"ada\"".to_owned()));
    }

    #[test]
    fn refuses_what_would_break_a_command() {
        let bad = |f: IrcSetup| setup_commands(&f, false).is_err();
        assert!(bad(IrcSetup { nick: "a b".into(), ..form(SignIn::None) }));
        assert!(bad(IrcSetup { nick: "a\"b".into(), ..form(SignIn::None) }));
        assert!(bad(IrcSetup { host: "evil;/quit".into(), ..form(SignIn::None) }));
        assert!(bad(IrcSetup { channels: vec!["weechat".into()], ..form(SignIn::None) }));
        assert!(bad(IrcSetup { channels: vec!["#a,#b".into()], ..form(SignIn::None) }));
        assert!(bad(IrcSetup { name: "lib era".into(), ..form(SignIn::None) }));
        assert!(bad(IrcSetup { port: 0, ..form(SignIn::None) }));
        assert!(bad(form(SignIn::NickServ { password: "a\nb".into() })));
        assert!(bad(form(SignIn::Sasl { username: "a b".into(), password: "x".into() })));
        assert!(setup_commands(&IrcSetup { channels: vec![], ..form(SignIn::None) }, false).is_ok(), "no channel is fine");
    }

    #[test]
    fn names_from_hosts() {
        assert_eq!(network_name("irc.libera.chat"), "libera");
        assert_eq!(network_name("IRC.OFTC.net"), "oftc");
        assert_eq!(network_name("chat.example.org"), "chat");
        assert_eq!(network_name("127.0.0.1"), "net127");
        assert_eq!(network_name(""), "net");
    }
}
