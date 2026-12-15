use thiserror::Error;

#[derive(Debug, Error)]
pub enum Error {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("TLS error: {0}")]
    Tls(String),
    /// The server presented a certificate that is not trusted by the system store and
    /// does not match the pinned fingerprint. The UI can offer to pin `fingerprint_sha256`;
    /// `pinned` is the fingerprint trusted before, when there is one (the certificate changed).
    #[error("untrusted TLS certificate (SHA-256 {fingerprint_sha256})")]
    UntrustedCertificate { fingerprint_sha256: String, pinned: Option<String>, reason: crate::transport::CertProblem },
    /// The proxy could not be reached or refused (G23); the text names the proxy.
    #[error("{0}")]
    Proxy(String),
    #[error("HTTP protocol error: {0}")]
    Http(String),
    /// Boxed: the WebSocket error is large and would make every `Result` of this crate as
    /// large. Made with `?` from the unboxed error (the `From` impl below).
    #[error("WebSocket error: {0}")]
    WebSocket(#[source] Box<tokio_tungstenite::tungstenite::Error>),
    #[error("authentication failed: {0}")]
    Auth(String),
    #[error("a TOTP code is required by this relay")]
    TotpRequired,
    /// WeeChat checks the TOTP code before the password, so this says nothing about the password.
    #[error("the TOTP code was not accepted")]
    TotpInvalid,
    #[error("no password hash algorithm in common with the relay")]
    NoCommonHashAlgo,
    #[error("relay api version {found} is older than supported minimum {min}")]
    UnsupportedVersion { found: String, min: i64 },
    #[error("relay returned {code} {message} for {request}")]
    Request { code: i32, message: String, request: String, error: Option<String> },
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("connection closed")]
    Closed,
    #[error("timed out")]
    Timeout,
}

impl From<tokio_tungstenite::tungstenite::Error> for Error {
    fn from(e: tokio_tungstenite::tungstenite::Error) -> Self {
        Error::WebSocket(Box::new(e))
    }
}

pub type Result<T, E = Error> = std::result::Result<T, E>;
