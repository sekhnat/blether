//! WeeChat's relay, the one Blether talks to WeeChat through: its ports and sockets
//! (`relay.port.*`, `relay.path.*`), password, TOTP, allowed addresses and TLS certificate
//! (`relay.network.*`), and the clients connected now (`/relay list`).

use serde::{Deserialize, Serialize};

/// A port or a UNIX socket the relay listens on.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct RelayPort {
    /// As WeeChat names it: `[ipv4.][ipv6.][tls.]<protocol>`, `unix.[tls.]<protocol>`.
    pub name: String,
    /// `api`, `weechat` or `irc.<network>`.
    pub protocol: String,
    pub tls: bool,
    pub port: Option<u16>,
    pub path: Option<String>,
    /// Blether is connected through it: it cannot be removed here.
    pub ours: bool,
}

/// A client of the relay, connected now.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct RelayClient {
    /// `api`, `weechat` or `irc`.
    pub protocol: String,
    /// The address it connects from (`127.0.0.1`), or WeeChat's word for a UNIX socket.
    pub address: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct Relay {
    pub ports: Vec<RelayPort>,
    /// A password is set (its value is not read).
    pub password: bool,
    /// The password is kept in WeeChat's secured data (`${sec.data.…}`).
    pub password_secured: bool,
    /// A TOTP secret is set: clients give a code besides the password.
    pub totp: bool,
    /// `relay.network.allowed_ips`: a regular expression of the addresses let in; empty: any.
    pub allowed_ips: String,
    /// `relay.network.tls_cert_key`: the certificate and key of the `tls.` ports.
    pub tls_cert_key: String,
    pub clients: Vec<RelayClient>,
}

/// Where Blether reaches the relay: a TCP port, a socket path, or any UNIX socket (the built-in
/// WeeChat's).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OurRelay {
    pub port: Option<u16>,
    pub path: Option<String>,
    pub any_unix: bool,
}

/// The ports from the options `relay.port.<name>` and `relay.path.<name>`.
pub fn relay_ports(options: &[(String, Option<String>)], ours: &OurRelay) -> Vec<RelayPort> {
    let mut out: Vec<RelayPort> = options
        .iter()
        .filter_map(|(option, value)| {
            let (name, is_path) = match (option.strip_prefix("relay.port."), option.strip_prefix("relay.path.")) {
                (Some(n), _) => (n, false),
                (_, Some(n)) => (n, true),
                _ => return None,
            };
            let value = value.clone().unwrap_or_default();
            let words: Vec<&str> = name.split('.').collect();
            let tls = words.contains(&"tls");
            let protocol = words.iter().skip_while(|w| ["ipv4", "ipv6", "tls", "unix"].contains(w)).copied().collect::<Vec<_>>().join(".");
            let (port, path) = if is_path { (None, Some(value)) } else { (value.parse().ok(), None) };
            let ours = protocol == "api"
                && match (&port, &path) {
                    (Some(p), _) => ours.port == Some(*p),
                    (_, Some(p)) => ours.any_unix || ours.path.as_deref() == Some(p.as_str()),
                    _ => false,
                };
            Some(RelayPort { name: name.to_owned(), protocol, tls, port, path, ours })
        })
        .collect();
    // Not found (a reverse proxy in between, a port forwarded): the only api port is ours.
    if !out.iter().any(|p| p.ours) && !ours.any_unix {
        let api: Vec<usize> = out.iter().enumerate().filter(|(_, p)| p.protocol == "api" && p.port.is_some()).map(|(i, _)| i).collect();
        if let [only] = api[..] {
            out[only].ours = true;
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// Whether the port `name` may be removed: not the one Blether is connected through, nor,
/// when that one is not known (a reverse proxy in front of several api ports), any api port.
pub fn deletable(ports: &[RelayPort], name: &str) -> Result<(), String> {
    let port = ports.iter().find(|p| p.name == name).ok_or_else(|| format!("the relay has no port {name}"))?;
    if port.ours {
        return Err("Blether is connected through this one: removed, it would be cut off".into());
    }
    if port.protocol == "api" && !ports.iter().any(|p| p.ours) {
        return Err("Blether cannot tell which api port it is connected through (something is in between): remove this one in WeeChat itself".into());
    }
    Ok(())
}

/// The clients from `/relay list`'s lines: `  3/api/127.0.0.1 (connected), started on: …`.
pub fn parse_relay_clients(lines: &[String]) -> Vec<RelayClient> {
    lines
        .iter()
        .filter_map(|l| {
            let first = l.split_whitespace().next()?;
            let mut parts = first.splitn(3, '/');
            let (id, protocol, address) = (parts.next()?, parts.next()?, parts.next()?);
            id.parse::<u32>().ok()?;
            Some(RelayClient { protocol: protocol.to_owned(), address: address.trim_end_matches(',').to_owned() })
        })
        .collect()
}

/// `/relay list`'s answer is there.
pub fn relay_list_complete(lines: &[String]) -> bool {
    lines.iter().any(|l| !l.trim().is_empty())
}

/// What kind of port to add.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, schemars::JsonSchema)]
pub struct NewRelayPort {
    /// `api` (Blether, Glowing Bear…), `weechat` (WeeChat's older protocol: weechat-android,
    /// Lith) or `irc.<network>` (an IRC client through WeeChat).
    pub protocol: String,
    pub tls: bool,
    /// `None`: both IPv4 and IPv6 (WeeChat's default).
    pub ip: Option<String>,
    pub port: Option<u16>,
    /// A UNIX socket instead of a port.
    pub path: Option<String>,
}

/// The command that adds a port or socket.
pub fn relay_add_command(p: &NewRelayPort) -> Result<String, String> {
    let protocol = p.protocol.trim();
    let ok = protocol == "api"
        || protocol == "weechat"
        || protocol.strip_prefix("irc.").is_some_and(|n| super::check_network_name(n).is_ok())
        || protocol == "irc";
    if !ok {
        return Err(format!("“{protocol}” is not a relay protocol (api, weechat, irc.<network>)"));
    }
    let tls = if p.tls { "tls." } else { "" };
    match (p.port, p.path.as_deref().map(str::trim).filter(|s| !s.is_empty())) {
        (_, Some(path)) => {
            if path.chars().any(|c| c.is_whitespace() || c.is_control()) {
                return Err("a socket path without spaces".into());
            }
            Ok(format!("/relay add unix.{tls}{protocol} {path}"))
        }
        (Some(0), None) | (None, None) => Err("a port (1 to 65535) or a socket path".into()),
        (Some(port), None) => {
            let ip = match p.ip.as_deref() {
                None | Some("") => "",
                Some("ipv4") => "ipv4.",
                Some("ipv6") => "ipv6.",
                Some(other) => return Err(format!("“{other}” is not ipv4 or ipv6")),
            };
            Ok(format!("/relay add {ip}{tls}{protocol} {port}"))
        }
    }
}

/// A port's name as `/relay del` takes it.
pub fn check_relay_name(name: &str) -> Result<(), String> {
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c)) {
        return Err(format!("“{name}” is not a relay port"));
    }
    Ok(())
}

/// The secured data a value uses, when it is only that (`${sec.data.relay}` → `relay`).
pub fn secured_name(value: &str) -> Option<&str> {
    value.strip_prefix("${sec.data.")?.strip_suffix('}').filter(|n| super::check_secured_name(n).is_ok())
}

/// A new TOTP secret: 20 random bytes in base32 (RFC 4648, no padding), 32 characters.
pub fn new_totp_secret() -> Result<String, String> {
    Ok(base32(&crate::settings::random_bytes(20)?))
}

fn base32(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
    let mut out = String::new();
    let (mut buffer, mut bits) = (0u32, 0);
    for b in bytes {
        buffer = (buffer << 8) | u32::from(*b);
        bits += 8;
        while bits >= 5 {
            out.push(ALPHABET[((buffer >> (bits - 5)) & 31) as usize] as char);
            bits -= 5;
        }
    }
    if bits > 0 {
        out.push(ALPHABET[((buffer << (5 - bits)) & 31) as usize] as char);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn o(name: &str, v: &str) -> (String, Option<String>) {
        (name.to_owned(), Some(v.to_owned()))
    }

    #[test]
    fn ports_clients_and_commands() {
        let opts = [
            o("relay.port.ipv4.api", "9001"),
            o("relay.port.tls.weechat", "9002"),
            o("relay.path.unix.api", "/run/w.sock"),
            o("relay.port.irc.libera", "6667"),
        ];
        let ours = OurRelay { port: Some(9001), ..Default::default() };
        let p = relay_ports(&opts, &ours);
        assert_eq!(
            p.iter().map(|p| (p.name.as_str(), p.protocol.as_str(), p.tls, p.ours)).collect::<Vec<_>>(),
            [
                ("ipv4.api", "api", false, true),
                ("irc.libera", "irc.libera", false, false),
                ("tls.weechat", "weechat", true, false),
                ("unix.api", "api", false, false),
            ]
        );
        assert_eq!(p[3].path.as_deref(), Some("/run/w.sock"));
        // Unknown: the only api port.
        let unknown = relay_ports(&opts, &OurRelay { port: Some(443), ..Default::default() });
        assert!(unknown.iter().find(|p| p.name == "ipv4.api").unwrap().ours);
        let unix = relay_ports(&opts, &OurRelay { any_unix: true, ..Default::default() });
        assert!(unix.iter().find(|p| p.name == "unix.api").unwrap().ours);
        assert!(deletable(&p, "ipv4.api").is_err(), "ours");
        assert!(deletable(&p, "unix.api").is_ok());
        assert!(deletable(&p, "nope").is_err());
        // Behind a proxy with two api ports: neither is known to be ours, so neither goes.
        let two = [o("relay.port.ipv4.api", "9001"), o("relay.port.ipv6.api", "9003"), o("relay.port.tls.weechat", "9002")];
        let behind = relay_ports(&two, &OurRelay { port: Some(443), ..Default::default() });
        assert!(behind.iter().all(|p| !p.ours));
        assert!(deletable(&behind, "ipv4.api").is_err() && deletable(&behind, "ipv6.api").is_err());
        assert!(deletable(&behind, "tls.weechat").is_ok());

        let clients = parse_relay_clients(&[
            "".into(),
            "Clients for relay:".into(),
            "  3/api/127.0.0.1 (connected), started on: Tue, 15 Dec 2026".into(),
            "  4/weechat/::1 (connected), started on: x".into(),
        ]);
        assert_eq!(
            clients,
            [RelayClient { protocol: "api".into(), address: "127.0.0.1".into() }, RelayClient { protocol: "weechat".into(), address: "::1".into() }]
        );

        let new = |protocol: &str, tls, ip: Option<&str>, port: Option<u16>, path: Option<&str>| NewRelayPort {
            protocol: protocol.into(),
            tls,
            ip: ip.map(Into::into),
            port,
            path: path.map(Into::into),
        };
        assert_eq!(relay_add_command(&new("api", true, None, Some(9443), None)).unwrap(), "/relay add tls.api 9443");
        assert_eq!(relay_add_command(&new("weechat", false, Some("ipv6"), Some(9000), None)).unwrap(), "/relay add ipv6.weechat 9000");
        assert_eq!(relay_add_command(&new("api", false, None, None, Some("/tmp/a.sock"))).unwrap(), "/relay add unix.api /tmp/a.sock");
        assert_eq!(relay_add_command(&new("irc.libera", false, None, Some(6667), None)).unwrap(), "/relay add irc.libera 6667");
        assert!(relay_add_command(&new("http", false, None, Some(1), None)).is_err());
        assert!(relay_add_command(&new("api", false, None, None, None)).is_err());
        assert!(relay_add_command(&new("api", false, Some("ipv5"), Some(1), None)).is_err());
        assert_eq!(secured_name("${sec.data.relay_pw}"), Some("relay_pw"));
        assert_eq!(secured_name("plain"), None);
        let s = new_totp_secret().unwrap();
        assert_eq!(s.len(), 32);
        assert!(weechat_api::auth::totp_code(&s, 0).is_ok());
        assert_eq!(base32(b"foobar"), "MZXW6YTBOI");
    }
}
