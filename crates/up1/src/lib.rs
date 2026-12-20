//! The client side of [Up1](https://github.com/Upload/Up1), the encrypted file sharing that
//! share.riseup.net runs: files are encrypted before upload and the key lives only in the
//! link's `#fragment`.
//!
//! The crypto matches Up1's web client (`js/encryption.js`, SJCL) byte for byte, which the
//! interop tests check against pinned copies of Riseup's own client code:
//! - a 16-byte random seed; `SHA-512(seed)` gives the AES-256 key (bytes 0..32), the CCM IV
//!   (32..48) and the server-side ident (48..64);
//! - plaintext: `{"mime":…,"name":…}` as UTF-16BE, two zero bytes, then the file;
//! - AES-256-CCM with a 64-bit tag and no associated data. Like SJCL, the length field L is
//!   the smallest of 2, 3, 4 bytes that holds the plaintext length, and the nonce is the
//!   first 15 − L bytes of the IV;
//! - seed and ident are base64url without padding (22 characters).

use aes::Aes256;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ccm::Ccm;
use ccm::aead::{AeadInPlace, KeyInit};
use ccm::consts::{U8, U11, U12, U13};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha512};

/// share.riseup.net, with the public API key from its web client's `config.js`.
pub const RISEUP: &str = "https://share.riseup.net/";
pub const RISEUP_API_KEY: &str = "59Mnk5nY6eCn4bi9GvfOXhMH54E7Bh6EMJXtyJfs";

/// Largest file accepted (share.riseup.net's limit). Up1 servers truncate larger uploads
/// silently instead of refusing them, so this is checked before anything is sent.
pub const MAX_BYTES: usize = 50_000_000;

/// What the server puts in front of stored files.
const FILE_HEADER: &[u8] = b"UP1\0";
const TAG_LEN: usize = 8;

/// The largest encrypted file: [`MAX_BYTES`] of file, a header within [`HEADER_MAX`] and the
/// tag. What [`encrypt`] makes, [`Server::upload`] sends and [`Server::download`] reads.
pub const ENCRYPTED_MAX: usize = MAX_BYTES + HEADER_MAX + TAG_LEN;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("the file is larger than {} MB", MAX_BYTES / 1_000_000)]
    TooLarge,
    #[error("not an Up1 link")]
    BadLink,
    #[error("the file could not be decrypted (wrong link or damaged file)")]
    Decrypt,
    #[error("the decrypted file has no valid header")]
    BadHeader,
    #[error("the file's name and type are too long to upload")]
    HeaderTooLong,
    #[error("not an Up1 server address (http:// or https://, without ? or #): {0}")]
    BadServer(String),
    #[error("no random numbers from the operating system: {0}")]
    Random(String),
    #[error("the file does not exist (expired or deleted)")]
    NotFound,
    #[error("the server refused: {message} (code {code})")]
    Server { code: i64, message: String },
    #[error("unexpected answer from the server: {0}")]
    Protocol(String),
    #[error(transparent)]
    Http(#[from] reqwest::Error),
}

pub type Result<T> = std::result::Result<T, Error>;

/// Key material derived from a seed.
pub struct Params {
    pub key: [u8; 32],
    pub iv: [u8; 16],
    pub ident: [u8; 16],
}

impl Params {
    pub fn from_seed(seed: &[u8]) -> Params {
        let h = Sha512::digest(seed);
        Params { key: h[0..32].try_into().unwrap(), iv: h[32..48].try_into().unwrap(), ident: h[48..64].try_into().unwrap() }
    }

    pub fn ident_b64(&self) -> String {
        URL_SAFE_NO_PAD.encode(self.ident)
    }
}

/// An encrypted file, ready to upload.
#[derive(Debug, Clone)]
pub struct Encrypted {
    /// The secret part of the link (base64url).
    pub seed: String,
    /// The server-side name (base64url).
    pub ident: String,
    /// The ciphertext: cheap to clone (a reference count).
    pub data: bytes::Bytes,
}

/// A decrypted file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decrypted {
    pub mime: String,
    pub name: String,
    pub data: Vec<u8>,
}

#[derive(Serialize, Deserialize)]
struct Header {
    mime: String,
    #[serde(default)]
    name: String,
}

/// The plaintext Up1 encrypts: UTF-16BE JSON header, `00 00`, the file. Room is left for
/// the tag, so it is encrypted where it is.
pub fn plaintext(file: &[u8], mime: &str, name: &str) -> Vec<u8> {
    let header = serde_json::to_string(&Header { mime: mime.to_owned(), name: name.to_owned() }).expect("serializable");
    let mut out = Vec::with_capacity(header.len() * 2 + 2 + file.len() + TAG_LEN);
    for unit in header.encode_utf16() {
        out.extend_from_slice(&unit.to_be_bytes());
    }
    out.extend_from_slice(&[0, 0]);
    out.extend_from_slice(file);
    out
}

/// SJCL's CCM length-field size for a message of `len` bytes.
fn length_field(len: usize) -> usize {
    if len < 1 << 16 {
        2
    } else if len < 1 << 24 {
        3
    } else {
        4
    }
}

/// Encrypt `buf` where it is, the tag appended.
fn ccm_seal(key: &[u8; 32], iv: &[u8; 16], buf: &mut Vec<u8>) {
    let nonce = &iv[..15 - length_field(buf.len())];
    let out = match nonce.len() {
        13 => Ccm::<Aes256, U8, U13>::new(key.into()).encrypt_in_place(nonce.into(), b"", buf),
        12 => Ccm::<Aes256, U8, U12>::new(key.into()).encrypt_in_place(nonce.into(), b"", buf),
        _ => Ccm::<Aes256, U8, U11>::new(key.into()).encrypt_in_place(nonce.into(), b"", buf),
    };
    out.expect("CCM encryption of a message within its length field cannot fail")
}

/// Decrypt `buf` where it is, the tag removed.
fn ccm_open(key: &[u8; 32], iv: &[u8; 16], buf: &mut Vec<u8>) -> Result<()> {
    let len = buf.len().checked_sub(TAG_LEN).ok_or(Error::Decrypt)?;
    let nonce = &iv[..15 - length_field(len)];
    match nonce.len() {
        13 => Ccm::<Aes256, U8, U13>::new(key.into()).decrypt_in_place(nonce.into(), b"", buf),
        12 => Ccm::<Aes256, U8, U12>::new(key.into()).decrypt_in_place(nonce.into(), b"", buf),
        _ => Ccm::<Aes256, U8, U11>::new(key.into()).decrypt_in_place(nonce.into(), b"", buf),
    }
    .map_err(|_| Error::Decrypt)
}

/// Encrypt with a given seed (tests and interop); use [`encrypt`] otherwise.
pub fn encrypt_with_seed(seed: &[u8; 16], file: &[u8], mime: &str, name: &str) -> Result<Encrypted> {
    if file.len() > MAX_BYTES {
        return Err(Error::TooLarge);
    }
    let p = Params::from_seed(seed);
    // One copy of the file beside the caller's, encrypted where it is.
    let mut data = plaintext(file, mime, name);
    // The header and its end are read within its first [`HEADER_MAX`] bytes: a longer one
    // would make a file no one could open.
    if data.len() - file.len() > HEADER_MAX {
        return Err(Error::HeaderTooLong);
    }
    ccm_seal(&p.key, &p.iv, &mut data);
    Ok(Encrypted { seed: URL_SAFE_NO_PAD.encode(seed), ident: p.ident_b64(), data: data.into() })
}

/// Encrypt a file under a fresh random seed.
pub fn encrypt(file: &[u8], mime: &str, name: &str) -> Result<Encrypted> {
    let mut seed = [0u8; 16];
    getrandom::fill(&mut seed).map_err(|e| Error::Random(e.to_string()))?;
    encrypt_with_seed(&seed, file, mime, name)
}

/// A link's seed: base64url (its padding aside) of at least 16 characters, as Up1 makes
/// them. The one test of a seed, for links ([`Server::seed_of`]) and decryption alike.
fn decode_seed(seed: &str) -> Result<Vec<u8>> {
    let s = seed.trim_end_matches('=');
    if s.len() < 16 || !s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') {
        return Err(Error::BadLink);
    }
    URL_SAFE_NO_PAD.decode(s).map_err(|_| Error::BadLink)
}

/// The server-side ident for a link's seed.
pub fn ident_for(seed: &str) -> Result<String> {
    Ok(Params::from_seed(&decode_seed(seed)?).ident_b64())
}

/// Decrypt a downloaded file (with or without the server's `UP1\0` header).
pub fn decrypt(seed: &str, bytes: &[u8]) -> Result<Decrypted> {
    decrypt_vec(seed, bytes.to_vec())
}

/// The most of a file's header read, its end included: a mime type and a name take a few
/// hundred bytes, and a file whose header has no end is refused there rather than read to
/// its end.
const HEADER_MAX: usize = 4096;

/// `base` without spaces around it, ending in `/`.
fn with_slash(base: &str) -> String {
    let mut base = base.trim().to_owned();
    if !base.ends_with('/') {
        base.push('/');
    }
    base
}

/// [`decrypt`], where the downloaded bytes are: no copy of the file is made.
pub fn decrypt_vec(seed: &str, mut bytes: Vec<u8>) -> Result<Decrypted> {
    let p = Params::from_seed(&decode_seed(seed)?);
    if bytes.starts_with(FILE_HEADER) {
        bytes.drain(..FILE_HEADER.len());
    }
    ccm_open(&p.key, &p.iv, &mut bytes)?;
    let mut data = bytes;
    // UTF-16BE up to `00 00`.
    let (head, _) = data[..data.len().min(HEADER_MAX)].as_chunks::<2>();
    let end = head.iter().position(|u| *u == [0, 0]).ok_or(Error::BadHeader)?;
    let units = head[..end].iter().map(|u| u16::from_be_bytes(*u));
    let header: String = char::decode_utf16(units).collect::<std::result::Result<_, _>>().map_err(|_| Error::BadHeader)?;
    let header: Header = serde_json::from_str(&header).map_err(|_| Error::BadHeader)?;
    // The file follows the header: moved down in place rather than copied.
    data.drain(..end * 2 + 2);
    Ok(Decrypted { mime: header.mime, name: header.name, data })
}

/// An Up1 server: its base URL (ending in `/`) and upload API key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Server {
    pub base: String,
    pub api_key: String,
}

impl Server {
    /// The server at `base`: an http:// or https:// address with a host, without query or
    /// fragment (the link's seed follows `#`, and paths are added to it).
    pub fn new(base: &str, api_key: &str) -> Result<Server> {
        let base = with_slash(base);
        let url = reqwest::Url::parse(&base).map_err(|_| Error::BadServer(base.clone()))?;
        if !matches!(url.scheme(), "http" | "https")
            || url.host().is_none()
            || base.contains(['?', '#'])
            || !url.username().is_empty()
            || url.password().is_some()
        {
            return Err(Error::BadServer(base));
        }
        Ok(Server { base, api_key: api_key.to_owned() })
    }

    pub fn riseup() -> Server {
        Server::new(RISEUP, RISEUP_API_KEY).expect("a valid address")
    }

    /// Whether this is the server at `base` (case and the final `/` aside).
    pub fn is(&self, base: &str) -> bool {
        with_slash(base).eq_ignore_ascii_case(&self.base)
    }

    /// Whether its API key may be sent to it: over https://, or over http:// to this computer
    /// only (the key would go in the clear).
    pub fn key_is_safe(&self) -> bool {
        let lower = self.base.to_ascii_lowercase();
        if lower.starts_with("https://") {
            return true;
        }
        let Some(rest) = lower.strip_prefix("http://") else { return false };
        let authority = rest.split('/').next().unwrap_or_default();
        let host = match authority.strip_prefix('[') {
            Some(v6) => v6.split(']').next().unwrap_or_default(),
            None => authority.split(':').next().unwrap_or_default(),
        };
        host == "localhost" || host.parse::<std::net::IpAddr>().is_ok_and(|ip| ip.is_loopback())
    }

    /// The shareable link for an upload.
    pub fn link(&self, seed: &str) -> String {
        format!("{}#{seed}", self.base)
    }

    /// The seed of a link to a file on this server, if it is one.
    pub fn seed_of<'a>(&self, url: &'a str) -> Option<&'a str> {
        let (base, seed) = url.split_once('#')?;
        (self.is(base) && decode_seed(seed).is_ok()).then_some(seed)
    }

    /// Upload an encrypted file; returns its delete key. Its data (up to 50 MB) is shared with
    /// the request, not copied.
    pub async fn upload(&self, client: &reqwest::Client, file: &Encrypted) -> Result<String> {
        if file.data.len() > ENCRYPTED_MAX {
            return Err(Error::TooLarge);
        }
        let body = reqwest::Body::from(file.data.clone());
        let part = reqwest::multipart::Part::stream_with_length(body, file.data.len() as u64)
            .file_name("blob")
            .mime_str("application/octet-stream")
            .expect("valid MIME type");
        let form = reqwest::multipart::Form::new().text("api_key", self.api_key.clone()).text("ident", file.ident.clone()).part("file", part);
        let resp = client.post(format!("{}up", self.base)).multipart(form).send().await?;
        let status = resp.status();
        let body = answer_text(resp).await?;
        let json = answer(&body).ok_or_else(|| Error::Protocol(format!("HTTP {status}: {}", snippet(&body))))?;
        if let Some(e) = server_error(&json) {
            return Err(e);
        }
        json.get("delkey").and_then(|d| d.as_str()).map(str::to_owned).ok_or_else(|| Error::Protocol(snippet(&body)))
    }

    /// Download the (still encrypted) file of a link's seed.
    pub async fn download(&self, client: &reqwest::Client, seed: &str) -> Result<Vec<u8>> {
        let resp = client.get(format!("{}i/{}", self.base, ident_for(seed)?)).send().await?;
        if resp.status() == reqwest::StatusCode::NOT_FOUND {
            return Err(Error::NotFound);
        }
        let resp = resp.error_for_status()?;
        // The encrypted file is a little larger than the file itself.
        read_capped(resp, (ENCRYPTED_MAX + FILE_HEADER.len()) as u64).await?.ok_or(Error::TooLarge)
    }

    /// The link that deletes an upload (what [`Server::delete`] opens; also works in a browser).
    pub fn delete_link(&self, ident: &str, delkey: &str) -> Result<String> {
        let url_safe = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
        if !url_safe(ident) || !url_safe(delkey) {
            return Err(Error::Protocol("malformed ident or delete key".into()));
        }
        Ok(format!("{}del?delkey={delkey}&ident={ident}", self.base))
    }

    /// Delete an upload before it expires.
    pub async fn delete(&self, client: &reqwest::Client, ident: &str, delkey: &str) -> Result<()> {
        let resp = client.get(self.delete_link(ident, delkey)?).send().await?;
        // Success redirects (to the web client); Up1's failures are a JSON error with HTTP
        // 200. Any other failure (a proxy's, a server down) is no success, nor is an answer
        // too large to be the web client.
        let status = resp.status();
        if status.is_client_error() || status.is_server_error() {
            return Err(Error::Protocol(format!("HTTP {status}")));
        }
        let body = answer_text(resp).await?;
        match answer(&body) {
            Some(json) => Err(server_error(&json).unwrap_or_else(|| Error::Protocol(snippet(&body)))),
            None => Ok(()),
        }
    }
}

/// A JSON object answer (Up1 sends errors as `{"error":…,"code":…}` with HTTP 200), or
/// `None` for other bodies.
fn answer(body: &str) -> Option<serde_json::Value> {
    serde_json::from_str::<serde_json::Value>(body).ok().filter(|v| v.is_object())
}

/// The server's answer to an upload or a delete: a short JSON or a page, refused past
/// [`ANSWER_MAX`] rather than read whole.
async fn answer_text(resp: reqwest::Response) -> Result<String> {
    match read_capped(resp, ANSWER_MAX).await? {
        Some(body) => Ok(String::from_utf8_lossy(&body).into_owned()),
        None => Err(Error::Protocol(format!("an answer larger than {} KB", ANSWER_MAX / 1024))),
    }
}

/// A response's body, `None` once it is longer than `max` bytes ([`blether_net::read_capped`]).
async fn read_capped(resp: reqwest::Response, max: u64) -> Result<Option<Vec<u8>>> {
    match blether_net::read_capped(resp, max).await {
        Ok(body) => Ok(Some(body)),
        Err(blether_net::BodyError::TooLarge(_)) => Ok(None),
        Err(blether_net::BodyError::Http(e)) => Err(e.into()),
        Err(e @ blether_net::BodyError::TooSlow(_)) => Err(Error::Protocol(e.to_string())),
    }
}

/// The most read of an upload's or a delete's answer.
const ANSWER_MAX: u64 = 256 * 1024;
fn snippet(body: &str) -> String {
    body.chars().take(200).collect()
}

/// Turn a server's JSON error into [`Error::Server`].
fn server_error(v: &serde_json::Value) -> Option<Error> {
    let message = v.get("error")?.as_str()?.to_owned();
    Some(Error::Server { code: v.get("code").and_then(|c| c.as_i64()).unwrap_or(0), message })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The API key goes in the clear over http://: only to this computer.
    #[test]
    fn its_key_is_sent_over_https_or_to_this_computer_only() {
        for base in ["https://share.riseup.net/", "HTTPS://up.example.org", "http://localhost:8080/", "http://127.0.0.1/", "http://[::1]:9000"] {
            assert!(Server::new(base, "k").unwrap().key_is_safe(), "{base}");
        }
        for base in ["http://up.example.org/", "http://localhost.example.org/", "http://192.168.1.2/"] {
            assert!(!Server::new(base, "k").unwrap().key_is_safe(), "{base}");
        }
    }

    /// A server is an http(s) address its paths and the link's `#seed` can follow.
    #[test]
    fn a_server_address_is_checked() {
        for base in [
            "ftp://up.example.org/",
            "up.example.org",
            "https://up.example.org/?a=b",
            "https://up.example.org/#x",
            "https://user:pw@up.example.org/",
            "https:///",
            "",
        ] {
            assert!(matches!(Server::new(base, "k"), Err(Error::BadServer(_))), "{base}");
        }
        assert_eq!(Server::new(" https://up.example.org/files ", "k").unwrap().base, "https://up.example.org/files/");
    }

    /// Links and decryption take the same seeds.
    #[test]
    fn a_seed_is_the_same_for_links_and_decryption() {
        let s = Server::riseup();
        for seed in ["short", "abcdefghijklmno!", "abc/def+ghijklmnopqrs", ""] {
            assert!(s.seed_of(&s.link(seed)).is_none(), "{seed}");
            assert!(matches!(ident_for(seed), Err(Error::BadLink)), "{seed}");
        }
        let seed = URL_SAFE_NO_PAD.encode([7u8; 16]);
        assert_eq!(s.seed_of(&s.link(&seed)), Some(seed.as_str()));
        assert!(ident_for(&seed).is_ok() && ident_for(&format!("{seed}==")).is_ok());
    }

    /// A header past what decryption reads would make a file no one can open.
    #[test]
    fn a_header_too_long_to_read_back_is_refused() {
        let mime = format!("application/{}", "x".repeat(2100));
        assert!(matches!(encrypt(b"data", &mime, "f"), Err(Error::HeaderTooLong)));
        let fits = "y".repeat(1000);
        let enc = encrypt(b"data", "text/plain", &fits).unwrap();
        assert!(enc.data.len() <= ENCRYPTED_MAX);
        assert_eq!(decrypt(&enc.seed, &enc.data).unwrap().name, fits);
    }

    /// Up1 refuses with JSON over HTTP 200; any other refusal is not taken for a deletion.
    #[tokio::test]
    async fn a_delete_answered_with_an_http_error_fails() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            while let Ok((mut s, _)) = listener.accept().await {
                let mut buf = [0; 4096];
                let _ = s.read(&mut buf).await;
                let _ = s.write_all(b"HTTP/1.1 502 Bad Gateway\r\ncontent-length: 0\r\nconnection: close\r\n\r\n").await;
            }
        });
        let server = Server::new(&format!("http://{addr}/"), "").unwrap();
        let r = server.delete(&blether_net::Net::trusted().client(), "abc", "def").await;
        assert!(matches!(&r, Err(Error::Protocol(m)) if m.contains("502")), "{r:?}");
    }

    #[test]
    fn a_server_is_the_same_whatever_the_case_or_final_slash() {
        assert!(Server::new("https://share.riseup.net", "").unwrap().is("HTTPS://share.riseup.net/ "));
        assert!(!Server::new("https://share.riseup.net/", "").unwrap().is("https://evil.example/"));
    }

    #[test]
    fn roundtrip_across_length_fields() {
        let seed = [7u8; 16];
        for len in [0usize, 1, 65_000, 70_000] {
            let file: Vec<u8> = (0..len).map(|i| (i * 31 % 251) as u8).collect();
            let enc = encrypt_with_seed(&seed, &file, "image/png", "été.png").unwrap();
            assert_eq!(enc.seed.len(), 22);
            assert_eq!(enc.ident.len(), 22);
            assert_eq!(enc.data.len(), plaintext(&file, "image/png", "été.png").len() + TAG_LEN);
            let mut served = FILE_HEADER.to_vec();
            served.extend_from_slice(&enc.data);
            let dec = decrypt(&enc.seed, &served).unwrap();
            assert_eq!(dec, Decrypted { mime: "image/png".into(), name: "été.png".into(), data: file });
            assert_eq!(ident_for(&enc.seed).unwrap(), enc.ident);
        }
        let enc = encrypt_with_seed(&seed, b"x", "text/plain", "a").unwrap();
        assert!(matches!(decrypt(&URL_SAFE_NO_PAD.encode([8u8; 16]), &enc.data), Err(Error::Decrypt)));
        assert!(matches!(decrypt("!!", &enc.data), Err(Error::BadLink)));
        assert_ne!(encrypt(b"x", "text/plain", "a").unwrap().seed, encrypt(b"x", "text/plain", "a").unwrap().seed);
    }

    #[test]
    fn a_header_without_end_is_refused_at_4_kib() {
        let seed = [9u8; 16];
        let p = Params::from_seed(&seed);
        let seed_b64 = URL_SAFE_NO_PAD.encode(seed);
        // 5 MB with no `00 00` anywhere: refused, the header not read to the end.
        let mut bytes = vec![0x41; 5_000_000];
        ccm_seal(&p.key, &p.iv, &mut bytes);
        assert!(matches!(decrypt_vec(&seed_b64, bytes), Err(Error::BadHeader)));
        // A name of 2,100 characters: its header ends past 4 KiB.
        let long = "n".repeat(2100);
        let mut made = plaintext(b"x", "text/plain", &long);
        ccm_seal(&p.key, &p.iv, &mut made);
        assert!(matches!(decrypt(&seed_b64, &made), Err(Error::BadHeader)));
        let enc = encrypt_with_seed(&seed, b"x", "text/plain", &long[..1000]).unwrap();
        assert_eq!(decrypt_vec(&seed_b64, enc.data.to_vec()).unwrap().name.len(), 1000);
        // A header cut by an odd byte, and an empty plaintext.
        for plain in [vec![0x41], vec![]] {
            let mut bytes = plain;
            ccm_seal(&p.key, &p.iv, &mut bytes);
            assert!(matches!(decrypt_vec(&seed_b64, bytes), Err(Error::BadHeader)));
        }
    }

    #[test]
    fn length_field_matches_sjcl() {
        assert_eq!([0, 65_535, 65_536, (1 << 24) - 1, 1 << 24].map(length_field), [2, 2, 3, 3, 4]);
    }

    #[test]
    fn too_large_is_refused_before_encrypting() {
        assert!(matches!(encrypt(&vec![0; MAX_BYTES + 1], "a/b", "x"), Err(Error::TooLarge)));
    }

    #[test]
    fn delete_links() {
        let s = Server::new("https://share.riseup.net", RISEUP_API_KEY).unwrap();
        assert_eq!(s.delete_link("abc-_1", "Key9").unwrap(), "https://share.riseup.net/del?delkey=Key9&ident=abc-_1");
        assert!(s.delete_link("a&b", "k").is_err() && s.delete_link("a", "k?x").is_err() && s.delete_link("", "k").is_err());
    }

    #[test]
    fn links() {
        let s = Server::new("https://share.riseup.net", RISEUP_API_KEY).unwrap();
        assert_eq!(s.base, "https://share.riseup.net/");
        let link = s.link("abcdefghijklmnopqrstug");
        assert_eq!(link, "https://share.riseup.net/#abcdefghijklmnopqrstug");
        assert_eq!(s.seed_of(&link), Some("abcdefghijklmnopqrstug"));
        assert_eq!(s.seed_of("https://share.riseup.net#abcdefghijklmnopqrstug"), Some("abcdefghijklmnopqrstug"));
        assert_eq!(s.seed_of("https://share.riseup.net/#short"), None);
        assert_eq!(s.seed_of("https://evil.example/#abcdefghijklmnopqrstug"), None);
        assert_eq!(s.seed_of("https://share.riseup.net/x#abcdefghijklmnopqrstug"), None);
        assert_eq!(s.seed_of("https://share.riseup.net/#abc/def?ghijklmnopqrs"), None);
    }
}
