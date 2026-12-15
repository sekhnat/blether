//! Authentication for the relay api protocol.
//!
//! Verified against WeeChat 4.10.5:
//! * `plain:<password>`
//! * `hash:sha256|sha512:<ts>:hex(H(ts ‖ password))`
//! * `hash:pbkdf2+sha256|pbkdf2+sha512:<ts>:<iterations>:hex(PBKDF2(password, salt = ts))`
//!
//! The whole credential string is base64-encoded into an `Authorization: Basic` header.
//! TOTP codes go in the `x-weechat-totp` header.

use std::fmt;
use std::ops::RangeInclusive;
use std::str::FromStr;
use std::time::{SystemTime, UNIX_EPOCH};

use base64::Engine;
use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256, Sha512};

use crate::error::{Error, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum HashAlgo {
    Plain,
    Sha256,
    Sha512,
    Pbkdf2Sha256,
    Pbkdf2Sha512,
}

impl HashAlgo {
    /// All algorithms, strongest first (offered in this order in the handshake).
    pub const ALL: [HashAlgo; 5] = [
        HashAlgo::Pbkdf2Sha512,
        HashAlgo::Pbkdf2Sha256,
        HashAlgo::Sha512,
        HashAlgo::Sha256,
        HashAlgo::Plain,
    ];

    /// PBKDF2, which runs the number of iterations the relay asks for.
    pub fn is_pbkdf2(self) -> bool {
        matches!(self, HashAlgo::Pbkdf2Sha256 | HashAlgo::Pbkdf2Sha512)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            HashAlgo::Plain => "plain",
            HashAlgo::Sha256 => "sha256",
            HashAlgo::Sha512 => "sha512",
            HashAlgo::Pbkdf2Sha256 => "pbkdf2+sha256",
            HashAlgo::Pbkdf2Sha512 => "pbkdf2+sha512",
        }
    }
}

impl fmt::Display for HashAlgo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for HashAlgo {
    type Err = Error;
    fn from_str(s: &str) -> Result<Self> {
        HashAlgo::ALL
            .into_iter()
            .find(|a| a.as_str() == s)
            .ok_or_else(|| Error::Auth(format!("unknown hash algorithm {s:?}")))
    }
}

/// Where the TOTP code comes from.
#[derive(Clone, Default)]
pub enum Totp {
    #[default]
    None,
    /// Base32 TOTP secret (same as `relay.network.totp_secret`); codes are generated locally.
    Secret(String),
    /// A code typed by the user.
    Code(String),
}

impl fmt::Debug for Totp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Totp::None => f.write_str("None"),
            Totp::Secret(_) => f.write_str("Secret(..)"),
            Totp::Code(_) => f.write_str("Code(..)"),
        }
    }
}

/// User credentials. `Debug` never prints secrets.
#[derive(Clone, Default)]
pub struct Credentials {
    pub password: String,
    pub totp: Totp,
}

impl fmt::Debug for Credentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Credentials").field("password", &"..").field("totp", &self.totp).finish()
    }
}

/// The PBKDF2 iterations a relay may ask for: the range of WeeChat's
/// `relay.network.password_hash_iterations`. More would keep a thread busy for minutes at
/// every connection attempt.
pub const ITERATIONS: RangeInclusive<u32> = 1..=1_000_000;

/// Negotiated authentication parameters (result of the handshake).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AuthParams {
    pub algo: HashAlgo,
    pub iterations: u32,
    pub totp_required: bool,
}

pub fn unix_now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Build the credential string (before base64) for the given algorithm and timestamp.
pub fn credential_string(algo: HashAlgo, password: &str, iterations: u32, timestamp: u64) -> String {
    let ts = timestamp.to_string();
    match algo {
        HashAlgo::Plain => format!("plain:{password}"),
        HashAlgo::Sha256 => {
            let h = Sha256::new().chain_update(ts.as_bytes()).chain_update(password.as_bytes()).finalize();
            format!("hash:sha256:{ts}:{}", hex::encode(h))
        }
        HashAlgo::Sha512 => {
            let h = Sha512::new().chain_update(ts.as_bytes()).chain_update(password.as_bytes()).finalize();
            format!("hash:sha512:{ts}:{}", hex::encode(h))
        }
        HashAlgo::Pbkdf2Sha256 => {
            let mut out = [0u8; 32];
            pbkdf2::pbkdf2_hmac::<Sha256>(password.as_bytes(), ts.as_bytes(), iterations, &mut out);
            format!("hash:pbkdf2+sha256:{ts}:{iterations}:{}", hex::encode(out))
        }
        HashAlgo::Pbkdf2Sha512 => {
            let mut out = [0u8; 64];
            pbkdf2::pbkdf2_hmac::<Sha512>(password.as_bytes(), ts.as_bytes(), iterations, &mut out);
            format!("hash:pbkdf2+sha512:{ts}:{iterations}:{}", hex::encode(out))
        }
    }
}

/// Value for the `Authorization` header.
pub fn authorization_header(params: &AuthParams, password: &str, timestamp: u64) -> String {
    let cred = credential_string(params.algo, password, params.iterations, timestamp);
    format!("Basic {}", base64::engine::general_purpose::STANDARD.encode(cred))
}

/// Value for the `Sec-WebSocket-Protocol` bearer subprotocol (browser-style auth).
pub fn websocket_bearer_protocol(params: &AuthParams, password: &str, timestamp: u64) -> String {
    let cred = credential_string(params.algo, password, params.iterations, timestamp);
    format!(
        "base64url.bearer.authorization.weechat.{}",
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(cred)
    )
}

/// Generate an RFC 6238 TOTP code (HMAC-SHA1, 30 s step, 6 digits) — the WeeChat defaults.
pub fn totp_code(secret_base32: &str, unix_time: u64) -> Result<String> {
    let cleaned: String =
        secret_base32.chars().filter(|c| !c.is_whitespace() && *c != '=').map(|c| c.to_ascii_uppercase()).collect();
    let key = data_encoding::BASE32_NOPAD
        .decode(cleaned.as_bytes())
        .map_err(|e| Error::Auth(format!("invalid TOTP secret: {e}")))?;
    let counter = unix_time / 30;
    let mut mac = Hmac::<sha1::Sha1>::new_from_slice(&key).map_err(|e| Error::Auth(e.to_string()))?;
    mac.update(&counter.to_be_bytes());
    let digest = mac.finalize().into_bytes();
    let offset = (digest[19] & 0x0f) as usize;
    let bin = ((u32::from(digest[offset]) & 0x7f) << 24)
        | (u32::from(digest[offset + 1]) << 16)
        | (u32::from(digest[offset + 2]) << 8)
        | u32::from(digest[offset + 3]);
    Ok(format!("{:06}", bin % 1_000_000))
}

impl Credentials {
    pub fn new(password: impl Into<String>) -> Self {
        Self { password: password.into(), totp: Totp::None }
    }

    /// TOTP header value if one is configured.
    pub fn totp_header(&self, unix_time: u64) -> Result<Option<String>> {
        match &self.totp {
            Totp::None => Ok(None),
            Totp::Code(c) => Ok(Some(c.trim().to_owned())),
            Totp::Secret(s) => totp_code(s, unix_time).map(Some),
        }
    }

    /// Headers to authenticate one HTTP request or WebSocket upgrade.
    pub fn headers(&self, params: &AuthParams) -> Result<Vec<(&'static str, String)>> {
        let now = unix_now();
        let mut headers = vec![("Authorization", authorization_header(params, &self.password, now))];
        match self.totp_header(now)? {
            Some(code) => headers.push(("x-weechat-totp", code)),
            None if params.totp_required => return Err(Error::TotpRequired),
            None => {}
        }
        Ok(headers)
    }

    /// [`Credentials::headers`] on a blocking thread, as PBKDF2 can take a while.
    pub async fn headers_blocking(&self, params: &AuthParams) -> Result<Vec<(&'static str, String)>> {
        let (creds, params) = (self.clone(), *params);
        tokio::task::spawn_blocking(move || creds.headers(&params)).await.map_err(|e| Error::Auth(e.to_string()))?
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha_hash_is_timestamp_then_password() {
        let s = credential_string(HashAlgo::Sha256, "my_secret_password", 0, 1706431066);
        let expected = hex::encode(Sha256::digest(b"1706431066my_secret_password"));
        assert_eq!(s, format!("hash:sha256:1706431066:{expected}"));
    }

    #[test]
    fn pbkdf2_salt_is_timestamp_only() {
        // Verified live: salt = timestamp string, password = relay password.
        let s = credential_string(HashAlgo::Pbkdf2Sha512, "test", 1000, 1700000000);
        let mut expected = [0u8; 64];
        pbkdf2::pbkdf2_hmac::<Sha512>(b"test", b"1700000000", 1000, &mut expected);
        assert_eq!(s, format!("hash:pbkdf2+sha512:1700000000:1000:{}", hex::encode(expected)));
    }

    #[test]
    fn totp_rfc6238_vector() {
        // RFC 6238 SHA1 secret "12345678901234567890", T=59 → 94287082 (8 digits) → 287082.
        let secret = data_encoding::BASE32_NOPAD.encode(b"12345678901234567890");
        assert_eq!(totp_code(&secret, 59).unwrap(), "287082");
        assert_eq!(totp_code(&secret, 1111111109).unwrap(), "081804");
    }

    #[test]
    fn algo_roundtrip() {
        for a in HashAlgo::ALL {
            assert_eq!(a.as_str().parse::<HashAlgo>().unwrap(), a);
        }
    }
}
