//! Byte-stream transports to a relay: TCP, TLS-over-TCP and UNIX domain sockets.

use std::fmt;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::client::WebPkiServerVerifier;
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, SignatureScheme};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::{TcpStream, UnixStream};

use crate::error::{Error, Result};
use crate::proxy::Proxy;

/// Where the relay listens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Endpoint {
    Tcp {
        host: String,
        port: u16,
        tls: Option<TlsConfig>,
        /// URL path the relay is published under by a reverse proxy (`/weechat`), normalized
        /// to a leading `/` and no trailing `/`; empty when the relay is at the root.
        base_path: String,
        /// Reach the relay through this proxy (G23); `None`: directly.
        proxy: Option<Proxy>,
    },
    Unix { path: PathBuf },
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TlsConfig {
    /// Accept exactly this certificate (hex SHA-256 of the DER leaf), even if self-signed.
    pub pinned_sha256: Option<String>,
}

impl Endpoint {
    /// Parse `https://host:port/path`, `http://…`, `wss://…`, `ws://…` or `unix:/path`.
    ///
    /// A path is kept as the reverse-proxy prefix (`https://example.org/weechat`). Without a
    /// port, the scheme's standard port is used (443 or 80). A trailing `/api` is the relay's
    /// own endpoint rather than a prefix, and is dropped.
    pub fn parse(url: &str) -> Result<Endpoint> {
        if let Some(path) = url.strip_prefix("unix:") {
            return Ok(Endpoint::Unix { path: PathBuf::from(path.trim_start_matches("//")) });
        }
        let (scheme, rest) = url.split_once("://").ok_or_else(|| Error::Http(format!("invalid URL {url:?}")))?;
        let tls = match scheme {
            "https" | "wss" => Some(TlsConfig::default()),
            "http" | "ws" => None,
            _ => return Err(Error::Http(format!("unsupported scheme {scheme:?}"))),
        };
        let rest = rest.split(['?', '#']).next().unwrap_or(rest);
        let (authority, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
        let default_port = if tls.is_some() { 443 } else { 80 };
        let bad_port = || Error::Http(format!("bad port in {url:?}"));
        let (host, port) = if let Some(v6) = authority.strip_prefix('[') {
            let (h, after) = v6.split_once(']').ok_or_else(|| Error::Http(format!("bad IPv6 host in {url:?}")))?;
            match after.strip_prefix(':') {
                Some(p) => (h.to_owned(), p.parse().map_err(|_| bad_port())?),
                None if after.is_empty() => (h.to_owned(), default_port),
                None => return Err(Error::Http(format!("bad IPv6 host in {url:?}"))),
            }
        } else {
            match authority.rsplit_once(':') {
                Some((h, p)) => (h.to_owned(), p.parse().map_err(|_| bad_port())?),
                None => (authority.to_owned(), default_port),
            }
        };
        if host.is_empty() {
            return Err(Error::Http(format!("missing host in {url:?}")));
        }
        Ok(Endpoint::Tcp { host, port, tls, base_path: normalize_base_path(path), proxy: None })
    }

    pub fn tcp(host: impl Into<String>, port: u16, tls: Option<TlsConfig>) -> Endpoint {
        Endpoint::Tcp { host: host.into(), port, tls, base_path: String::new(), proxy: None }
    }

    /// The same endpoint, reached through `proxy` (TCP endpoints only).
    pub fn with_proxy(mut self, proxy: Option<Proxy>) -> Endpoint {
        if let Endpoint::Tcp { proxy: p, .. } = &mut self {
            *p = proxy;
        }
        self
    }

    /// TCP to the relay, through the proxy if there is one.
    async fn tcp_stream(host: &str, port: u16, proxy: Option<&Proxy>) -> Result<TcpStream> {
        let s = match proxy {
            Some(p) => p.connect(host, port).await?,
            None => TcpStream::connect((host, port)).await?,
        };
        s.set_nodelay(true)?;
        Ok(s)
    }

    /// HTTP path for a relay resource (`/api/handshake` → `/weechat/api/handshake`).
    /// Only for HTTP-level requests: request paths inside WebSocket frames are read by
    /// WeeChat itself and never carry the proxy prefix.
    pub fn http_path(&self, path: &str) -> String {
        match self {
            Endpoint::Tcp { base_path, .. } => format!("{base_path}{path}"),
            Endpoint::Unix { .. } => path.to_owned(),
        }
    }

    /// Value of the HTTP `Host` header (the port is left out when it is the scheme's default,
    /// as browsers do, so name-based virtual hosts behind a proxy match).
    pub fn host_header(&self) -> String {
        match self {
            Endpoint::Tcp { host, port, tls, .. } => {
                let host = bracket(host);
                match (tls.is_some(), port) {
                    (true, 443) | (false, 80) => host,
                    _ => format!("{host}:{port}"),
                }
            }
            Endpoint::Unix { .. } => "localhost".to_owned(),
        }
    }

    pub fn is_secure(&self) -> bool {
        matches!(self, Endpoint::Tcp { tls: Some(_), .. } | Endpoint::Unix { .. })
    }

    pub async fn connect(&self) -> Result<Stream> {
        match self {
            Endpoint::Unix { path } => Ok(Stream::Unix(UnixStream::connect(path).await?)),
            Endpoint::Tcp { host, port, tls: None, proxy, .. } => Ok(Stream::Tcp(Self::tcp_stream(host, *port, proxy.as_ref()).await?)),
            Endpoint::Tcp { host, port, tls: Some(cfg), proxy, .. } => {
                let s = Self::tcp_stream(host, *port, proxy.as_ref()).await?;
                let seen = Arc::new(Mutex::new(None));
                let verifier = PinningVerifier::new(cfg.pinned_sha256.clone(), seen.clone())?;
                let pinned = verifier.pinned.clone();
                let verifier = Arc::new(verifier);
                let config = rustls::ClientConfig::builder_with_provider(Arc::new(
                    crypto_provider(),
                ))
                .with_safe_default_protocol_versions()
                .map_err(|e| Error::Tls(e.to_string()))?
                .dangerous()
                .with_custom_certificate_verifier(verifier)
                .with_no_client_auth();
                let name = ServerName::try_from(host.clone()).map_err(|e| Error::Tls(e.to_string()))?;
                let connector = tokio_rustls::TlsConnector::from(Arc::new(config));
                match connector.connect(name, s).await {
                    Ok(tls) => Ok(Stream::Tls(Box::new(tls))),
                    Err(e) => {
                        if let Some((fingerprint_sha256, reason)) = seen.lock().unwrap().take() {
                            return Err(Error::UntrustedCertificate { fingerprint_sha256, pinned, reason });
                        }
                        Err(Error::Tls(e.to_string()))
                    }
                }
            }
        }
    }
}

/// A host as it goes before `:port` in a URL or `Host` header: an IPv6 address in brackets.
pub(crate) fn bracket(host: &str) -> String {
    if host.contains(':') { format!("[{host}]") } else { host.to_owned() }
}

/// `/weechat/` → `/weechat`, `/` → ``, `/a//b/api` → `/a/b`.
fn normalize_base_path(path: &str) -> String {
    let mut parts: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
    if parts.last() == Some(&"api") {
        parts.pop();
    }
    parts.iter().map(|p| format!("/{p}")).collect()
}

impl fmt::Display for Endpoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Endpoint::Tcp { tls: Some(_), base_path, .. } => write!(f, "https://{}{base_path}", self.host_header()),
            Endpoint::Tcp { tls: None, base_path, .. } => write!(f, "http://{}{base_path}", self.host_header()),
            Endpoint::Unix { path } => write!(f, "unix:{}", path.display()),
        }
    }
}

/// rustls crypto provider. `ring` is used because aws-lc-sys fails to link in the Tauri
/// binary with the system toolchain (gcc + ld.lld); rustls deprecates ring's provider
/// only for lacking post-quantum key exchange.
#[allow(deprecated)]
fn crypto_provider() -> rustls::crypto::CryptoProvider {
    rustls::crypto::ring::default_provider()
}

/// Hex SHA-256 fingerprint of a DER certificate (lowercase, no separators).
pub fn cert_fingerprint(cert: &CertificateDer<'_>) -> String {
    hex::encode(Sha256::digest(cert.as_ref()))
}

/// Why a certificate that is not pinned was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CertProblem {
    /// Not signed by an authority the system trusts: a self-signed certificate (whether it
    /// says it is a CA or not), or anything else that does not lead to a trusted root.
    Untrusted,
    /// Signed by a trusted authority, but expired.
    Expired,
    /// Signed by a trusted authority, for another name.
    NameMismatch,
}

impl CertProblem {
    fn of(e: &rustls::Error) -> CertProblem {
        use rustls::CertificateError as C;
        match e {
            rustls::Error::InvalidCertificate(C::Expired | C::ExpiredContext { .. }) => CertProblem::Expired,
            rustls::Error::InvalidCertificate(C::NotValidForName | C::NotValidForNameContext { .. }) => {
                CertProblem::NameMismatch
            }
            _ => CertProblem::Untrusted,
        }
    }
}

/// Verifier that accepts system-trusted certificates or exactly the pinned one.
/// When rejecting an untrusted certificate it records its fingerprint and why, so the UI
/// can offer trust-on-first-use (or warn that a pinned certificate changed).
#[derive(Debug)]
struct PinningVerifier {
    /// Normalized: lowercase hex without separators.
    pinned: Option<String>,
    webpki: Option<Arc<WebPkiServerVerifier>>,
    rejected: Arc<Mutex<Option<(String, CertProblem)>>>,
    provider: Arc<rustls::crypto::CryptoProvider>,
}

impl PinningVerifier {
    fn new(pinned: Option<String>, rejected: Arc<Mutex<Option<(String, CertProblem)>>>) -> Result<Self> {
        let provider = Arc::new(crypto_provider());
        let roots = crate::roots::system_roots();
        let webpki = if roots.is_empty() {
            None
        } else {
            Some(
                WebPkiServerVerifier::builder_with_provider(roots, provider.clone())
                    .build()
                    .map_err(|e| Error::Tls(e.to_string()))?,
            )
        };
        Ok(Self { pinned: pinned.map(|p| p.to_ascii_lowercase().replace(':', "")), webpki, rejected, provider })
    }
}

impl ServerCertVerifier for PinningVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        server_name: &ServerName<'_>,
        ocsp_response: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        let fp = cert_fingerprint(end_entity);
        if self.pinned.as_deref() == Some(fp.as_str()) {
            return Ok(ServerCertVerified::assertion());
        }
        let res = match &self.webpki {
            Some(v) => v.verify_server_cert(end_entity, intermediates, server_name, ocsp_response, now),
            None => Err(rustls::Error::InvalidCertificate(rustls::CertificateError::UnknownIssuer)),
        };
        if let Err(e) = &res {
            *self.rejected.lock().unwrap() = Some((fp, CertProblem::of(e)));
        }
        res
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider.signature_verification_algorithms.supported_schemes()
    }
}

/// A connected byte stream.
pub enum Stream {
    Tcp(TcpStream),
    Tls(Box<tokio_rustls::client::TlsStream<TcpStream>>),
    Unix(UnixStream),
}

impl AsyncRead for Stream {
    fn poll_read(self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<std::io::Result<()>> {
        match self.get_mut() {
            Stream::Tcp(s) => Pin::new(s).poll_read(cx, buf),
            Stream::Tls(s) => Pin::new(s.as_mut()).poll_read(cx, buf),
            Stream::Unix(s) => Pin::new(s).poll_read(cx, buf),
        }
    }
}

impl AsyncWrite for Stream {
    fn poll_write(self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &[u8]) -> Poll<std::io::Result<usize>> {
        match self.get_mut() {
            Stream::Tcp(s) => Pin::new(s).poll_write(cx, buf),
            Stream::Tls(s) => Pin::new(s.as_mut()).poll_write(cx, buf),
            Stream::Unix(s) => Pin::new(s).poll_write(cx, buf),
        }
    }
    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        match self.get_mut() {
            Stream::Tcp(s) => Pin::new(s).poll_flush(cx),
            Stream::Tls(s) => Pin::new(s.as_mut()).poll_flush(cx),
            Stream::Unix(s) => Pin::new(s).poll_flush(cx),
        }
    }
    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        match self.get_mut() {
            Stream::Tcp(s) => Pin::new(s).poll_shutdown(cx),
            Stream::Tls(s) => Pin::new(s.as_mut()).poll_shutdown(cx),
            Stream::Unix(s) => Pin::new(s).poll_shutdown(cx),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn why_a_certificate_was_refused() {
        use rustls::CertificateError as C;
        let of = |c: C| CertProblem::of(&rustls::Error::InvalidCertificate(c));
        assert_eq!(of(C::UnknownIssuer), CertProblem::Untrusted);
        assert_eq!(of(C::Expired), CertProblem::Expired);
        assert_eq!(of(C::NotValidForName), CertProblem::NameMismatch);
        assert_eq!(of(C::Revoked), CertProblem::Untrusted);
    }

    /// The verifier refuses a certificate that is not the pinned one and says what it saw.
    #[test]
    fn a_pin_that_does_not_match_is_recorded() {
        let rejected = Arc::new(Mutex::new(None));
        let v = PinningVerifier::new(Some("AB:CD".into()), rejected.clone()).unwrap();
        assert_eq!(v.pinned.as_deref(), Some("abcd"));
        let cert = CertificateDer::from(b"not a certificate".to_vec());
        let name = ServerName::try_from("relay.example").unwrap();
        assert!(v.verify_server_cert(&cert, &[], &name, &[], UnixTime::now()).is_err());
        let (fp, _) = rejected.lock().unwrap().clone().expect("recorded");
        assert_eq!(fp, cert_fingerprint(&cert));
    }

    fn tcp(host: &str, port: u16, tls: bool, base_path: &str) -> Endpoint {
        Endpoint::Tcp { host: host.into(), port, tls: tls.then(TlsConfig::default), base_path: base_path.into(), proxy: None }
    }

    #[test]
    fn parse_endpoints() {
        assert_eq!(Endpoint::parse("https://example.org:9001").unwrap(), tcp("example.org", 9001, true, ""));
        assert_eq!(Endpoint::parse("http://127.0.0.1:9000/api").unwrap(), tcp("127.0.0.1", 9000, false, ""));
        assert_eq!(Endpoint::parse("ws://[::1]:9000").unwrap(), tcp("::1", 9000, false, ""));
        assert_eq!(
            Endpoint::parse("unix:/run/user/1000/weechat/api.sock").unwrap(),
            Endpoint::Unix { path: "/run/user/1000/weechat/api.sock".into() }
        );
        assert_eq!(Endpoint::parse("http://[::1]:9000").unwrap().host_header(), "[::1]:9000");
    }

    #[test]
    fn parse_proxy_paths_and_default_ports() {
        let cases = [
            ("https://example.org/weechat", tcp("example.org", 443, true, "/weechat")),
            ("https://example.org/weechat/", tcp("example.org", 443, true, "/weechat")),
            ("wss://example.org/weechat/api", tcp("example.org", 443, true, "/weechat")),
            ("http://example.org", tcp("example.org", 80, false, "")),
            ("ws://example.org/", tcp("example.org", 80, false, "")),
            ("https://example.org:8443/a//b/", tcp("example.org", 8443, true, "/a/b")),
            ("https://[2001:db8::1]/irc", tcp("2001:db8::1", 443, true, "/irc")),
            ("http://[::1]:9000/irc/relay", tcp("::1", 9000, false, "/irc/relay")),
            ("https://example.org/weechat?x=1#y", tcp("example.org", 443, true, "/weechat")),
        ];
        for (url, want) in cases {
            assert_eq!(Endpoint::parse(url).unwrap(), want, "{url}");
        }
        let ep = Endpoint::parse("https://example.org/weechat").unwrap();
        assert_eq!(ep.http_path("/api/handshake"), "/weechat/api/handshake");
        assert_eq!(ep.to_string(), "https://example.org/weechat");
        assert_eq!(Endpoint::parse("http://[::1]").unwrap().host_header(), "[::1]");
        assert_eq!(Endpoint::parse("http://h:1").unwrap().http_path("/api"), "/api");
        for bad in ["ftp://x", "https://", "https://[::1", "https://h:port", "https://[::1]x/"] {
            assert!(Endpoint::parse(bad).is_err(), "{bad}");
        }
    }
}
