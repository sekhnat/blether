//! WeeChat's proxies (`/proxy`), which its IRC networks can connect through: read from their
//! options (`weechat.proxy.<name>.*`), saved with `/proxy addreplace` and `/set`; a network
//! uses one by its `irc.server.<name>.proxy`.

use serde::{Deserialize, Serialize};

use super::{OptionKind, OptionValue, set_command};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct WeechatProxy {
    pub name: String,
    /// `http`, `socks4` or `socks5`.
    pub kind: String,
    pub address: String,
    pub port: u16,
    /// `auto`, `disable` or `force`.
    pub ipv6: String,
    pub username: String,
    /// A password is set (its value is not sent to the page).
    pub password: bool,
}

/// The proxies, and which proxy each network uses.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct Proxies {
    pub proxies: Vec<WeechatProxy>,
    /// Network and the proxy it uses (`None`: as `irc.server_default.proxy`, given in
    /// `default`).
    pub networks: Vec<(String, Option<String>)>,
    pub default: String,
}

/// A proxy as the page sends it to be saved.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, schemars::JsonSchema)]
pub struct ProxyForm {
    pub name: String,
    pub kind: String,
    pub address: String,
    pub port: u16,
    pub ipv6: String,
    pub username: String,
    /// `None`: kept as it is; empty: removed.
    pub password: Option<String>,
}

const KINDS: [&str; 3] = ["http", "socks4", "socks5"];
const IPV6: [&str; 3] = ["auto", "disable", "force"];

/// The proxies from their options (`weechat.proxy.<name>.<field>`).
pub fn proxies(options: &[(String, Option<String>)]) -> Vec<WeechatProxy> {
    let mut out: Vec<WeechatProxy> = Vec::new();
    for (option, value) in options {
        let Some((name, field)) = option.strip_prefix("weechat.proxy.").and_then(|r| r.rsplit_once('.')) else { continue };
        let i = match out.iter().position(|p| p.name == name) {
            Some(i) => i,
            None => {
                out.push(WeechatProxy { name: name.to_owned(), ..Default::default() });
                out.len() - 1
            }
        };
        let v = value.clone().unwrap_or_default();
        let p = &mut out[i];
        match field {
            "type" => p.kind = v,
            "address" => p.address = v,
            "port" => p.port = v.parse().unwrap_or(0),
            "ipv6" => p.ipv6 = v,
            "username" => p.username = v,
            "password" => p.password = !v.is_empty(),
            _ => {}
        }
    }
    out.sort_by_key(|p| p.name.to_lowercase());
    out
}

pub fn check_proxy_name(name: &str) -> Result<(), String> {
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || "_-".contains(c)) {
        return Err(format!("“{name}” cannot be the name of a proxy: letters, digits, _ and -"));
    }
    Ok(())
}

/// The secured data Blether keeps a proxy's password in.
pub fn proxy_secret(name: &str) -> String {
    format!("blether_proxy_{name}")
}

/// The commands that save a proxy: created (`new`) with `/proxy add`, or changed field by field
/// with `/set` (quoted safely; what is not changed stays), its password in WeeChat's secured
/// data.
pub fn proxy_save_commands(p: &ProxyForm, new: bool) -> Result<Vec<String>, String> {
    check_proxy_name(&p.name)?;
    if !KINDS.contains(&p.kind.as_str()) {
        return Err(format!("“{}” is not http, socks4 or socks5", p.kind));
    }
    let address = p.address.trim();
    if address.is_empty() || address.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("an address, without spaces".into());
    }
    if p.port == 0 {
        return Err("a port (1 to 65535)".into());
    }
    let ipv6 = if p.ipv6.is_empty() { "auto" } else { p.ipv6.as_str() };
    let option = |field: &str, kind: OptionKind, choices: &[&str]| OptionValue {
        name: format!("weechat.proxy.{}.{field}", p.name),
        value: None,
        kind,
        choices: choices.iter().map(|c| c.to_string()).collect(),
        nullable: false,
    };
    let mut cmds = Vec::new();
    if new {
        cmds.push(format!("/proxy add {} {} {address} {}", p.name, p.kind, p.port));
    } else {
        cmds.push(set_command(&option("type", OptionKind::Enum, &KINDS), &p.kind)?);
        cmds.push(set_command(&option("address", OptionKind::String, &[]), address)?);
        cmds.push(set_command(&option("port", OptionKind::Integer, &[]), &p.port.to_string())?);
    }
    cmds.push(set_command(&option("ipv6", OptionKind::Enum, &IPV6), ipv6)?);
    cmds.push(set_command(&option("username", OptionKind::String, &[]), p.username.trim())?);
    match p.password.as_deref() {
        None => {}
        Some("") => {
            cmds.push(set_command(&option("password", OptionKind::String, &[]), "")?);
            cmds.push(format!("/secure del {}", proxy_secret(&p.name)));
        }
        Some(pw) => {
            cmds.push(super::secured_set_command(&proxy_secret(&p.name), pw)?);
            cmds.push(set_command(&option("password", OptionKind::String, &[]), &format!("${{sec.data.{}}}", proxy_secret(&p.name)))?);
        }
    }
    cmds.push("/save".into());
    Ok(cmds)
}

pub fn proxy_delete_commands(name: &str, has_secret: bool) -> Result<Vec<String>, String> {
    check_proxy_name(name)?;
    let mut cmds = vec![format!("/proxy del {name}")];
    if has_secret {
        cmds.push(format!("/secure del {}", proxy_secret(name)));
    }
    cmds.push("/save".into());
    Ok(cmds)
}

/// The command that has a network use a proxy (`None`: as the default again).
pub fn network_proxy_command(network: &str, proxy: Option<&str>) -> Result<String, String> {
    super::check_network_name(network)?;
    Ok(match proxy {
        None => format!("/unset irc.server.{network}.proxy"),
        Some("") => format!("/set irc.server.{network}.proxy \"\""),
        Some(p) => {
            check_proxy_name(p)?;
            format!("/set irc.server.{network}.proxy \"{p}\"")
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn o(name: &str, v: &str) -> (String, Option<String>) {
        (format!("weechat.proxy.{name}"), Some(v.to_owned()))
    }

    #[test]
    fn proxies_from_options_and_commands() {
        let p = proxies(&[o("tor.type", "socks5"), o("tor.address", "127.0.0.1"), o("tor.port", "9050"), o("tor.password", ""), o("work.type", "http"), o("work.password", "${sec.data.x}")]);
        assert_eq!(p.len(), 2);
        assert_eq!((p[0].name.as_str(), p[0].kind.as_str(), p[0].port, p[0].password), ("tor", "socks5", 9050, false));
        assert!(p[1].password);
        let form = ProxyForm {
            name: "tor".into(),
            kind: "socks5".into(),
            address: "127.0.0.1".into(),
            port: 9050,
            ipv6: "".into(),
            username: "me \"x\"".into(),
            password: Some("p w".into()),
        };
        let c = proxy_save_commands(&form, true).unwrap();
        assert_eq!(c[0], "/proxy add tor socks5 127.0.0.1 9050");
        let edit = proxy_save_commands(&form, false).unwrap();
        assert_eq!(&edit[..3], ["/set weechat.proxy.tor.type socks5", "/set weechat.proxy.tor.address \"127.0.0.1\"", "/set weechat.proxy.tor.port 9050"]);
        assert!(c.contains(&"/set weechat.proxy.tor.username \"me \\\"x\\\"\"".to_owned()));
        assert!(c.contains(&"/secure set blether_proxy_tor p w".to_owned()));
        assert!(c.contains(&"/set weechat.proxy.tor.password \"${sec.data.blether_proxy_tor}\"".to_owned()));
        assert!(proxy_save_commands(&ProxyForm { kind: "ftp".into(), ..form.clone() }, true).is_err());
        assert!(proxy_save_commands(&ProxyForm { port: 0, ..form.clone() }, true).is_err());
        assert!(proxy_save_commands(&ProxyForm { address: "a b".into(), ..form.clone() }, true).is_err());
        assert!(proxy_save_commands(&ProxyForm { name: "a.b".into(), ..form.clone() }, true).is_err());
        assert!(!proxy_save_commands(&ProxyForm { password: None, ..form.clone() }, true).unwrap().iter().any(|c| c.contains("password")));
        assert_eq!(proxy_delete_commands("tor", true).unwrap(), ["/proxy del tor", "/secure del blether_proxy_tor", "/save"]);
        assert_eq!(network_proxy_command("libera", Some("tor")).unwrap(), "/set irc.server.libera.proxy \"tor\"");
        assert_eq!(network_proxy_command("libera", None).unwrap(), "/unset irc.server.libera.proxy");
    }
}
