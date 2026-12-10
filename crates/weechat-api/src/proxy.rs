//! Reaching a relay through a proxy (spec ergonomics-and-history G23): SOCKS5 (names resolved
//! here, `socks5://`, or by the proxy, `socks5h://`) or an HTTP proxy's `CONNECT`. Both end in
//! a plain TCP stream to the relay, which TLS and the WebSocket then use as usual.
//!
//! Proxies that want a user name and password are not supported: those would have to be kept
//! with the other secrets.

use std::net::IpAddr;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use crate::error::{Error, Result};

/// Time for the whole proxy handshake.
pub const PROXY_TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProxyKind {
    /// `socks5://`: the relay's name is resolved here.
    Socks5,
    /// `socks5h://`: the proxy resolves the name (Tor).
    Socks5h,
    /// `http://`: an HTTP proxy's `CONNECT`.
    Http,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proxy {
    pub kind: ProxyKind,
    pub host: String,
    pub port: u16,
}

impl Proxy {
    /// Parse `socks5://host:port`, `socks5h://host:port` or `http://host:port` (an IPv6 host
    /// in brackets). The port is required.
    pub fn parse(url: &str) -> std::result::Result<Proxy, String> {
        let url = url.trim();
        let (scheme, rest) = url.split_once("://").ok_or_else(|| format!("A proxy address looks like socks5h://127.0.0.1:9050, not {url:?}."))?;
        let kind = match scheme.to_ascii_lowercase().as_str() {
            "socks5" => ProxyKind::Socks5,
            "socks5h" => ProxyKind::Socks5h,
            "http" => ProxyKind::Http,
            _ => return Err(format!("Proxies can be socks5://, socks5h:// or http://, not {scheme}://.")),
        };
        let authority = rest.trim_end_matches('/');
        if authority.contains('@') {
            return Err("Proxies with a user name and password are not supported.".into());
        }
        if authority.contains('/') {
            return Err(format!("A proxy address has no path: {url:?}."));
        }
        let (host, port) = match authority.strip_prefix('[') {
            Some(v6) => {
                let (h, p) = v6.split_once("]:").ok_or_else(|| format!("The proxy address {url:?} needs a port."))?;
                (h, p)
            }
            None => authority.rsplit_once(':').ok_or_else(|| format!("The proxy address {url:?} needs a port."))?,
        };
        let port = port.parse::<u16>().ok().filter(|p| *p != 0).ok_or_else(|| format!("Bad port in the proxy address {url:?}."))?;
        if host.is_empty() {
            return Err(format!("The proxy address {url:?} has no host."));
        }
        Ok(Proxy { kind, host: host.to_owned(), port })
    }

    /// The proxy as a URL (for other HTTP clients).
    pub fn url(&self) -> String {
        let scheme = match self.kind {
            ProxyKind::Socks5 => "socks5",
            ProxyKind::Socks5h => "socks5h",
            ProxyKind::Http => "http",
        };
        format!("{scheme}://{}:{}", bracket(&self.host), self.port)
    }

    fn fail(&self, message: impl Into<String>) -> Error {
        Error::Proxy(format!("proxy {}:{}: {}", bracket(&self.host), self.port, message.into()))
    }

    /// A TCP stream to `host:port` through the proxy.
    pub async fn connect(&self, host: &str, port: u16) -> Result<TcpStream> {
        match tokio::time::timeout(PROXY_TIMEOUT, self.handshake(host, port)).await {
            Ok(r) => r,
            Err(_) => Err(self.fail("no answer")),
        }
    }

    async fn handshake(&self, host: &str, port: u16) -> Result<TcpStream> {
        if self.kind == ProxyKind::Http {
            let mut s = self.open().await?;
            self.http_connect(&mut s, host, port).await?;
            return Ok(s);
        }
        let targets = match (host.parse::<IpAddr>(), self.kind) {
            (Ok(ip), _) => vec![Target::Ip(ip)],
            (Err(_), ProxyKind::Socks5h) => vec![Target::Name(host.to_owned())],
            // Resolved here: every address in turn, as a direct connection does.
            (Err(_), _) => tokio::net::lookup_host((host, port))
                .await
                .map_err(|e| self.fail(format!("cannot resolve {host}: {e}")))?
                .map(|a| Target::Ip(a.ip()))
                .collect(),
        };
        let mut last = self.fail(format!("cannot resolve {host}"));
        for target in &targets {
            let mut s = self.open().await?;
            match self.socks5(&mut s, target, port).await {
                Ok(()) => return Ok(s),
                Err(e) => last = e,
            }
        }
        Err(last)
    }

    async fn open(&self) -> Result<TcpStream> {
        let s = TcpStream::connect((self.host.as_str(), self.port)).await.map_err(|e| self.fail(e.to_string()))?;
        s.set_nodelay(true)?;
        Ok(s)
    }

    async fn socks5(&self, s: &mut TcpStream, target: &Target, port: u16) -> Result<()> {
        let io = |e: std::io::Error| self.fail(e.to_string());
        s.write_all(&[5, 1, 0]).await.map_err(io)?;
        let mut hello = [0u8; 2];
        s.read_exact(&mut hello).await.map_err(io)?;
        if hello[0] != 5 {
            return Err(self.fail("not a SOCKS5 proxy"));
        }
        if hello[1] != 0 {
            return Err(self.fail("the proxy wants a sign-in, which Blether does not support"));
        }
        s.write_all(&socks5_request(target, port).map_err(|m| self.fail(m))?).await.map_err(io)?;
        let mut head = [0u8; 4];
        s.read_exact(&mut head).await.map_err(io)?;
        if head[1] != 0 {
            return Err(self.fail(socks5_reply(head[1])));
        }
        // The address the proxy bound: read and forget.
        let rest = match head[3] {
            1 => 4 + 2,
            4 => 16 + 2,
            3 => s.read_u8().await.map_err(io)? as usize + 2,
            _ => return Err(self.fail("unexpected answer")),
        };
        let mut skip = vec![0u8; rest];
        s.read_exact(&mut skip).await.map_err(io)?;
        Ok(())
    }

    async fn http_connect(&self, s: &mut TcpStream, host: &str, port: u16) -> Result<()> {
        let io = |e: std::io::Error| self.fail(e.to_string());
        let authority = format!("{}:{port}", bracket(host));
        s.write_all(format!("CONNECT {authority} HTTP/1.1\r\nHost: {authority}\r\n\r\n").as_bytes()).await.map_err(io)?;
        // Byte by byte up to the end of the headers: nothing after them may be read here.
        let mut head = Vec::new();
        while !head.ends_with(b"\r\n\r\n") {
            if head.len() > 16 * 1024 {
                return Err(self.fail("answer too long"));
            }
            head.push(s.read_u8().await.map_err(io)?);
        }
        let status = String::from_utf8_lossy(&head);
        let line = status.lines().next().unwrap_or_default();
        let code = line.split_whitespace().nth(1).and_then(|c| c.parse::<u16>().ok());
        match code {
            Some(200..=299) => Ok(()),
            Some(_) => Err(self.fail(format!("refused: {line}"))),
            None => Err(self.fail("not an HTTP proxy")),
        }
    }
}

enum Target {
    Ip(IpAddr),
    Name(String),
}

fn socks5_request(target: &Target, port: u16) -> std::result::Result<Vec<u8>, String> {
    let mut req = vec![5, 1, 0];
    match target {
        Target::Ip(IpAddr::V4(ip)) => {
            req.push(1);
            req.extend(ip.octets());
        }
        Target::Ip(IpAddr::V6(ip)) => {
            req.push(4);
            req.extend(ip.octets());
        }
        Target::Name(name) => {
            let len = u8::try_from(name.len()).map_err(|_| "host name too long".to_owned())?;
            req.extend([3, len]);
            req.extend(name.as_bytes());
        }
    }
    req.extend(port.to_be_bytes());
    Ok(req)
}

fn socks5_reply(code: u8) -> String {
    match code {
        1 => "the proxy failed",
        2 => "the proxy does not allow this connection",
        3 => "network unreachable from the proxy",
        4 => "host unreachable from the proxy",
        5 => "connection refused (by the relay, through the proxy)",
        6 => "timed out at the proxy",
        7 => "the proxy does not support connecting",
        8 => "the proxy does not support this address type",
        _ => "unknown error from the proxy",
    }
    .to_owned()
}

fn bracket(host: &str) -> String {
    if host.contains(':') { format!("[{host}]") } else { host.to_owned() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_proxy_addresses() {
        let p = |s| Proxy::parse(s);
        assert_eq!(p("socks5h://127.0.0.1:9050"), Ok(Proxy { kind: ProxyKind::Socks5h, host: "127.0.0.1".into(), port: 9050 }));
        assert_eq!(p(" SOCKS5://proxy.lan:1080/ "), Ok(Proxy { kind: ProxyKind::Socks5, host: "proxy.lan".into(), port: 1080 }));
        assert_eq!(p("http://[::1]:3128"), Ok(Proxy { kind: ProxyKind::Http, host: "::1".into(), port: 3128 }));
        assert_eq!(p("http://[::1]:3128").unwrap().url(), "http://[::1]:3128");
        for bad in ["127.0.0.1:9050", "https://p:1", "socks5://p", "socks5://user:pw@p:1", "socks5://p:0", "socks5://:1", "http://p:1/x"] {
            assert!(p(bad).is_err(), "{bad}");
        }
        assert!(p("socks5://user:pw@p:1").unwrap_err().contains("user name"));
    }

    #[test]
    fn socks5_requests_carry_an_address_or_the_name() {
        let ip = socks5_request(&Target::Ip("127.0.0.1".parse().unwrap()), 9001).unwrap();
        assert_eq!(ip, [5, 1, 0, 1, 127, 0, 0, 1, 0x23, 0x29]);
        let v6 = socks5_request(&Target::Ip("::1".parse().unwrap()), 80).unwrap();
        assert_eq!((v6[3], v6.len()), (4, 4 + 16 + 2));
        let name = socks5_request(&Target::Name("relay.onion".into()), 443).unwrap();
        assert_eq!(&name[..5], [5, 1, 0, 3, 11]);
        assert_eq!(&name[5..16], b"relay.onion");
        assert_eq!(&name[16..], [1, 187]);
        assert!(socks5_request(&Target::Name("x".repeat(300)), 1).is_err());
    }
}
