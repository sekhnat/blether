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

/// Where the relay listens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Endpoint {
    Tcp { host: String, port: u16, tls: Option<TlsConfig> },
    Unix { path: PathBuf },
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TlsConfig {
    /// Accept exactly this certificate (hex SHA-256 of the DER leaf), even if self-signed.
    pub pinned_sha256: Option<String>,
}

impl Endpoint {
    /// Parse `https://host:port`, `http://host:port`, `wss://…`, `ws://…` or `unix:/path`.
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
        let authority = rest.split('/').next().unwrap_or(rest);
        let bad_port = || Error::Http(format!("bad port in {url:?}"));
        let (host, port) = if let Some(v6) = authority.strip_prefix('[') {
            let (h, after) = v6.split_once(']').ok_or_else(|| Error::Http(format!("bad IPv6 host in {url:?}")))?;
            match after.strip_prefix(':') {
                Some(p) => (h.to_owned(), p.parse().map_err(|_| bad_port())?),
                None => (h.to_owned(), 9000),
            }
        } else {
            match authority.rsplit_once(':') {
                Some((h, p)) => (h.to_owned(), p.parse().map_err(|_| bad_port())?),
                None => (authority.to_owned(), 9000),
            }
        };
        Ok(Endpoint::Tcp { host, port, tls })
    }

    /// Value of the HTTP `Host` header.
    pub fn host_header(&self) -> String {
        match self {
            Endpoint::Tcp { host, port, .. } if host.contains(':') => format!("[{host}]:{port}"),
            Endpoint::Tcp { host, port, .. } => format!("{host}:{port}"),
            Endpoint::Unix { .. } => "localhost".to_owned(),
        }
    }

    pub fn is_secure(&self) -> bool {
        matches!(self, Endpoint::Tcp { tls: Some(_), .. } | Endpoint::Unix { .. })
    }

    pub async fn connect(&self) -> Result<Stream> {
        match self {
            Endpoint::Unix { path } => Ok(Stream::Unix(UnixStream::connect(path).await?)),
            Endpoint::Tcp { host, port, tls: None } => {
                let s = TcpStream::connect((host.as_str(), *port)).await?;
                s.set_nodelay(true)?;
                Ok(Stream::Tcp(s))
            }
            Endpoint::Tcp { host, port, tls: Some(cfg) } => {
                let s = TcpStream::connect((host.as_str(), *port)).await?;
                s.set_nodelay(true)?;
                let seen = Arc::new(Mutex::new(None));
                let verifier = Arc::new(PinningVerifier::new(cfg.pinned_sha256.clone(), seen.clone())?);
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
                        if let Some(fp) = seen.lock().unwrap().take() {
                            return Err(Error::UntrustedCertificate { fingerprint_sha256: fp });
                        }
                        Err(Error::Tls(e.to_string()))
                    }
                }
            }
        }
    }
}

impl fmt::Display for Endpoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Endpoint::Tcp { tls: Some(_), .. } => write!(f, "https://{}", self.host_header()),
            Endpoint::Tcp { tls: None, .. } => write!(f, "http://{}", self.host_header()),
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

/// Verifier that accepts system-trusted certificates or exactly the pinned one.
/// When rejecting an untrusted certificate it records its fingerprint so the UI
/// can offer trust-on-first-use.
#[derive(Debug)]
struct PinningVerifier {
    pinned: Option<String>,
    webpki: Option<Arc<WebPkiServerVerifier>>,
    rejected: Arc<Mutex<Option<String>>>,
    provider: Arc<rustls::crypto::CryptoProvider>,
}

impl PinningVerifier {
    fn new(pinned: Option<String>, rejected: Arc<Mutex<Option<String>>>) -> Result<Self> {
        let provider = Arc::new(crypto_provider());
        let mut roots = rustls::RootCertStore::empty();
        for cert in rustls_native_certs::load_native_certs().certs {
            let _ = roots.add(cert);
        }
        let webpki = if roots.is_empty() {
            None
        } else {
            Some(
                WebPkiServerVerifier::builder_with_provider(Arc::new(roots), provider.clone())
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
        if res.is_err() {
            *self.rejected.lock().unwrap() = Some(fp);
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
    fn parse_endpoints() {
        assert_eq!(
            Endpoint::parse("https://example.org:9001").unwrap(),
            Endpoint::Tcp { host: "example.org".into(), port: 9001, tls: Some(TlsConfig::default()) }
        );
        assert_eq!(
            Endpoint::parse("http://127.0.0.1:9000/api").unwrap(),
            Endpoint::Tcp { host: "127.0.0.1".into(), port: 9000, tls: None }
        );
        assert_eq!(
            Endpoint::parse("ws://[::1]:9000").unwrap(),
            Endpoint::Tcp { host: "::1".into(), port: 9000, tls: None }
        );
        assert_eq!(
            Endpoint::parse("unix:/run/user/1000/weechat/api.sock").unwrap(),
            Endpoint::Unix { path: "/run/user/1000/weechat/api.sock".into() }
        );
        assert_eq!(Endpoint::parse("http://[::1]:9000").unwrap().host_header(), "[::1]:9000");
    }
}
