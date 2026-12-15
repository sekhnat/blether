//! Minimal HTTP/1.1 client for the relay REST endpoints (one request per connection).
//!
//! Used for the unauthenticated `POST /api/handshake` and for one-off REST calls; all
//! steady-state traffic goes over the WebSocket. Works over every [`Endpoint`] transport,
//! including UNIX sockets.

use std::time::Duration;

use serde::de::DeserializeOwned;
use serde_json::Value;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};

use crate::auth::{AuthParams, Credentials, HashAlgo, ITERATIONS};
use crate::error::{Error, Result};
use crate::transport::Endpoint;
use crate::types::HandshakeResponse;

const TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Debug, Clone)]
pub struct HttpResponse {
    pub status: u16,
    pub body: Vec<u8>,
}

impl HttpResponse {
    pub fn json<T: DeserializeOwned>(&self) -> Result<T> {
        Ok(serde_json::from_slice(&self.body)?)
    }

    fn error_text(&self) -> Option<String> {
        serde_json::from_slice::<Value>(&self.body)
            .ok()
            .and_then(|v| v.get("error").and_then(Value::as_str).map(str::to_owned))
    }

    /// Turn a non-2xx status into an error.
    pub fn check(self, request: &str) -> Result<Self> {
        match self.status {
            200..=299 => Ok(self),
            401 => Err(Error::Auth(self.error_text().unwrap_or_else(|| "unauthorized".into()))),
            code => Err(Error::Request {
                code: i32::from(code),
                message: String::new(),
                request: request.to_owned(),
                error: self.error_text(),
            }),
        }
    }
}

/// Perform one HTTP request.
pub async fn request(
    endpoint: &Endpoint,
    method: &str,
    path: &str,
    headers: &[(&str, String)],
    body: Option<&Value>,
) -> Result<HttpResponse> {
    tokio::time::timeout(TIMEOUT, request_inner(endpoint, method, path, headers, body))
        .await
        .map_err(|_| Error::Timeout)?
}

/// The largest response the client accepts, over HTTP and over the WebSocket (frame and
/// message). The relay disconnects a client with more than 8 MiB queued (see
/// [`crate::connection::SYNC_FETCHES`]), so a larger reply is not one this client can use.
pub const MAX_RESPONSE_BYTES: usize = 64 << 20;

/// The most bytes of response headers read before giving up.
const MAX_HEADER_BYTES: usize = 64 << 10;

/// A request line or header with a line break or NUL in it would split the request.
fn check_field(what: &str, s: &str) -> Result<()> {
    if s.contains(['\r', '\n', '\0']) {
        return Err(Error::Http(format!("{what} contains a line break or NUL")));
    }
    Ok(())
}

async fn request_inner(
    endpoint: &Endpoint,
    method: &str,
    path: &str,
    headers: &[(&str, String)],
    body: Option<&Value>,
) -> Result<HttpResponse> {
    let host = endpoint.host_header();
    check_field("method", method)?;
    check_field("path", path)?;
    check_field("host", &host)?;
    for (k, v) in headers {
        check_field("header name", k)?;
        check_field(&format!("value of header {k}"), v)?;
    }
    let mut stream = endpoint.connect().await?;
    let body_bytes = body.map(serde_json::to_vec).transpose()?.unwrap_or_default();
    let mut req = format!(
        "{method} {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\nAccept: application/json\r\nUser-Agent: weechat-api-rs\r\n"
    );
    for (k, v) in headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    if body.is_some() {
        req.push_str(&format!("Content-Type: application/json\r\nContent-Length: {}\r\n", body_bytes.len()));
    }
    req.push_str("\r\n");
    stream.write_all(req.as_bytes()).await?;
    stream.write_all(&body_bytes).await?;
    stream.flush().await?;
    read_response(&mut stream, method, MAX_RESPONSE_BYTES).await
}

fn too_large(limit: usize) -> Error {
    Error::Http(format!("response larger than {} MiB", limit >> 20))
}

/// Read a response from these bytes, as from a server (the fuzz targets' entry point).
#[cfg(feature = "fuzzing")]
pub fn fuzz_read_response(mut bytes: &[u8]) {
    let runtime = tokio::runtime::Builder::new_current_thread().build().expect("a runtime");
    let _ = runtime.block_on(read_response(&mut bytes, "GET", 1 << 20));
}

/// Read one response (the connection is closed after it) of at most `limit` bytes of body.
async fn read_response<S: AsyncRead + Unpin>(stream: &mut S, method: &str, limit: usize) -> Result<HttpResponse> {
    let mut buf = Vec::with_capacity(4096);
    let (status, header_len, content_length, chunked) = loop {
        let mut chunk = [0u8; 4096];
        let n = stream.read(&mut chunk).await?;
        if n == 0 {
            return Err(Error::Http("connection closed before response headers".into()));
        }
        buf.extend_from_slice(&chunk[..n]);
        let mut hdrs = [httparse::EMPTY_HEADER; 64];
        let mut resp = httparse::Response::new(&mut hdrs);
        match resp.parse(&buf).map_err(|e| Error::Http(e.to_string()))? {
            httparse::Status::Partial if buf.len() > MAX_HEADER_BYTES => {
                return Err(Error::Http(format!("response headers larger than {} KiB", MAX_HEADER_BYTES >> 10)));
            }
            httparse::Status::Partial => continue,
            httparse::Status::Complete(len) => {
                let mut content_length = None;
                let mut chunked = false;
                for h in resp.headers.iter() {
                    if h.name.eq_ignore_ascii_case("content-length") {
                        content_length = std::str::from_utf8(h.value).ok().and_then(|v| v.trim().parse::<usize>().ok());
                    } else if h.name.eq_ignore_ascii_case("transfer-encoding") {
                        chunked = String::from_utf8_lossy(h.value).to_ascii_lowercase().contains("chunked");
                    }
                }
                break (resp.code.unwrap_or(0), len, content_length, chunked);
            }
        }
    };

    let mut body = buf.split_off(header_len);
    let no_body = status == 204 || status == 304 || method == "HEAD";
    if no_body {
        body.clear();
    } else if let Some(len) = content_length {
        if len > limit {
            return Err(too_large(limit));
        }
        while body.len() < len {
            let mut chunk = [0u8; 8192];
            let n = stream.read(&mut chunk).await?;
            if n == 0 {
                return Err(Error::Http(format!("response cut short: {} of {len} bytes", body.len())));
            }
            body.extend_from_slice(&chunk[..n]);
        }
        body.truncate(len);
    } else {
        // Until the connection closes; a chunked body's framing counts towards the limit.
        let room = (limit + 1).saturating_sub(body.len());
        (&mut *stream).take(room as u64).read_to_end(&mut body).await?;
        if body.len() > limit {
            return Err(too_large(limit));
        }
        if chunked {
            body = decode_chunked(&body)?;
        }
    }
    Ok(HttpResponse { status, body })
}

fn decode_chunked(mut data: &[u8]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    loop {
        let line_end = data.windows(2).position(|w| w == b"\r\n").ok_or_else(|| Error::Http("bad chunk".into()))?;
        let size_str = std::str::from_utf8(&data[..line_end]).map_err(|e| Error::Http(e.to_string()))?;
        let size = usize::from_str_radix(size_str.split(';').next().unwrap_or("").trim(), 16)
            .map_err(|e| Error::Http(e.to_string()))?;
        data = &data[line_end + 2..];
        if size == 0 {
            return Ok(out);
        }
        if data.len() < size {
            return Err(Error::Http("truncated chunk".into()));
        }
        out.extend_from_slice(&data[..size]);
        if data.get(size..size + 2) != Some(b"\r\n") {
            return Err(Error::Http("chunk not followed by CRLF".into()));
        }
        data = &data[size + 2..];
    }
}

/// `POST /api/handshake`: negotiate the password hash algorithm.
///
/// The answer must be one of the algorithms offered: on a plaintext transport the handshake
/// can be rewritten on the way, and `plain` (left out of the offer there) would send the
/// password as it is. PBKDF2 iterations must be within [`ITERATIONS`].
pub async fn handshake(endpoint: &Endpoint, offer: &[HashAlgo]) -> Result<AuthParams> {
    let algos: Vec<&str> = offer.iter().map(|a| a.as_str()).collect();
    let body = serde_json::json!({ "password_hash_algo": algos });
    let resp = request(endpoint, "POST", &endpoint.http_path("/api/handshake"), &[], Some(&body)).await?.check("POST /api/handshake")?;
    params_of(offer, resp.json()?)
}

/// The parameters a handshake answer gives, if acceptable for this offer.
fn params_of(offer: &[HashAlgo], hs: HandshakeResponse) -> Result<AuthParams> {
    let algo: HashAlgo = hs.password_hash_algo.as_deref().ok_or(Error::NoCommonHashAlgo)?.parse()?;
    if !offer.contains(&algo) {
        return Err(Error::NoCommonHashAlgo);
    }
    let iterations = hs.password_hash_iterations;
    if algo.is_pbkdf2() && !ITERATIONS.contains(&iterations) {
        return Err(Error::Auth(format!("the relay asks for {iterations} PBKDF2 iterations (at most {})", ITERATIONS.end())));
    }
    Ok(AuthParams { algo, iterations, totp_required: hs.totp })
}

/// Authenticated REST call returning JSON (or `Value::Null` for 204).
pub async fn call(
    endpoint: &Endpoint,
    params: &AuthParams,
    creds: &Credentials,
    method: &str,
    path: &str,
    body: Option<&Value>,
) -> Result<Value> {
    let headers = creds.headers_blocking(params).await?;
    let resp = request(endpoint, method, path, &headers, body).await?.check(&format!("{method} {path}"))?;
    if resp.body.is_empty() { Ok(Value::Null) } else { resp.json() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::AsyncWriteExt;
    use tokio::net::TcpListener;

    fn answer(algo: &str, iterations: u32) -> HandshakeResponse {
        HandshakeResponse { password_hash_algo: Some(algo.into()), password_hash_iterations: iterations, totp: false }
    }

    #[test]
    fn handshake_answer_must_be_offered() {
        let offer = [HashAlgo::Pbkdf2Sha512, HashAlgo::Sha256];
        assert!(matches!(params_of(&offer, answer("plain", 0)), Err(Error::NoCommonHashAlgo)));
        assert!(matches!(params_of(&offer, answer("sha512", 0)), Err(Error::NoCommonHashAlgo)));
        assert_eq!(params_of(&offer, answer("sha256", 0)).unwrap().algo, HashAlgo::Sha256);
        let none = HandshakeResponse::default();
        assert!(matches!(params_of(&offer, none), Err(Error::NoCommonHashAlgo)));
    }

    #[test]
    fn pbkdf2_iterations_are_bounded() {
        let offer = HashAlgo::ALL;
        assert_eq!(params_of(&offer, answer("pbkdf2+sha512", 100_000)).unwrap().iterations, 100_000);
        assert!(matches!(params_of(&offer, answer("pbkdf2+sha512", 0)), Err(Error::Auth(_))));
        assert!(matches!(params_of(&offer, answer("pbkdf2+sha256", u32::MAX)), Err(Error::Auth(_))));
        // Iterations mean nothing to the other algorithms.
        assert!(params_of(&offer, answer("sha512", 0)).is_ok());
    }

    #[test]
    fn chunked() {
        let data = b"5\r\nhello\r\n6\r\n world\r\n0\r\n\r\n";
        assert_eq!(super::decode_chunked(data).unwrap(), b"hello world");
        // Each chunk's data must end with CRLF.
        assert!(super::decode_chunked(b"5\r\nhelloXX6\r\n world\r\n0\r\n\r\n").is_err());
        assert!(super::decode_chunked(b"5\r\nhello").is_err());
    }

    #[tokio::test]
    async fn body_shorter_than_its_content_length_is_an_error() {
        let mut data = b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\nabc".as_slice();
        let err = read_response(&mut data, "GET", MAX_RESPONSE_BYTES).await.unwrap_err();
        assert!(matches!(&err, Error::Http(m) if m.contains("cut short")), "{err:?}");
        let mut whole = b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\nabc".as_slice();
        assert_eq!(read_response(&mut whole, "GET", MAX_RESPONSE_BYTES).await.unwrap().body, b"abc");
    }

    /// Nothing listens there: the request is refused before connecting.
    fn nowhere() -> Endpoint {
        Endpoint::tcp("127.0.0.1", 9, None)
    }

    #[tokio::test]
    async fn header_value_with_a_line_break_is_refused() {
        let headers = [("x-weechat-totp", "123\r\nX-Evil: 1".to_owned())];
        let err = request(&nowhere(), "GET", "/api/version", &headers, None).await.unwrap_err();
        assert!(matches!(&err, Error::Http(m) if m.contains("x-weechat-totp")), "{err:?}");
        let headers = [("Authorization", "Basic a\0b".to_owned())];
        assert!(matches!(request(&nowhere(), "GET", "/", &headers, None).await, Err(Error::Http(_))));
    }

    #[tokio::test]
    async fn path_or_header_name_with_a_line_break_is_refused() {
        assert!(matches!(request(&nowhere(), "GET", "/api\nX: y", &[], None).await, Err(Error::Http(_))));
        let headers = [("X-A\r\nX-B", "1".to_owned())];
        assert!(matches!(request(&nowhere(), "GET", "/", &headers, None).await, Err(Error::Http(_))));
    }

    /// A server that reads the request and answers with `head` followed by `body_len` bytes.
    async fn serve(head: &'static str, body_len: usize) -> Endpoint {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut req = Vec::new();
            while !req.ends_with(b"\r\n\r\n") {
                let mut b = [0u8; 1024];
                let n = sock.read(&mut b).await.unwrap();
                if n == 0 {
                    return;
                }
                req.extend_from_slice(&b[..n]);
            }
            sock.write_all(head.as_bytes()).await.unwrap();
            let chunk = vec![b'x'; 1 << 20];
            let mut left = body_len;
            while left > 0 {
                let n = left.min(chunk.len());
                // The client stops reading at the limit and closes.
                if sock.write_all(&chunk[..n]).await.is_err() {
                    return;
                }
                left -= n;
            }
        });
        Endpoint::tcp("127.0.0.1", port, None)
    }

    #[tokio::test]
    async fn body_longer_than_the_limit_is_cut_off() {
        let endpoint = serve("HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n", MAX_RESPONSE_BYTES + 1).await;
        let err = request(&endpoint, "GET", "/", &[], None).await.unwrap_err();
        assert!(matches!(&err, Error::Http(m) if m.contains("larger than")), "{err:?}");
    }

    #[tokio::test]
    async fn body_of_the_limit_is_read_whole() {
        let endpoint = serve("HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n", MAX_RESPONSE_BYTES).await;
        assert_eq!(request(&endpoint, "GET", "/", &[], None).await.unwrap().body.len(), MAX_RESPONSE_BYTES);
    }

    #[tokio::test]
    async fn content_length_over_the_limit_is_refused() {
        let endpoint = serve("HTTP/1.1 200 OK\r\nContent-Length: 67108865\r\n\r\n", 0).await;
        let err = request(&endpoint, "GET", "/", &[], None).await.unwrap_err();
        assert!(matches!(&err, Error::Http(m) if m.contains("larger than")), "{err:?}");
    }

    #[tokio::test]
    async fn endless_headers_are_refused() {
        let mut data = b"HTTP/1.1 200 OK\r\nX-Long: ".to_vec();
        data.resize(data.len() + MAX_HEADER_BYTES + 8192, b'x');
        let err = read_response(&mut data.as_slice(), "GET", MAX_RESPONSE_BYTES).await.unwrap_err();
        assert!(matches!(&err, Error::Http(m) if m.contains("headers larger")), "{err:?}");
    }
}
