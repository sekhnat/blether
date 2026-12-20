//! Blether's HTTP client for third-party servers (media previews, uploads).
//!
//! - no cookies, no `Referer`, a fixed `User-Agent: Blether/<version>`;
//! - 10 s connect and read timeouts, at most 5 redirects, `http`/`https` only;
//! - [`Net::guarded`] refuses private, loopback, link-local and other non-public addresses
//!   (SSRF): after DNS resolution (a resolver that drops them, so DNS rebinding cannot get
//!   around it) and for IP-literal URLs and every redirect hop (checked here, as those
//!   never reach the resolver).
//!
//! Builds with the `test-hooks` feature (the end-to-end tests' build, never a release) may
//! allow exact loopback socket addresses with `BLETHER_MEDIA_ALLOW` (see [`allow_from_env`]);
//! nothing else is exempt.
//!
//! Every client follows the proxy set with [`set_proxy`] (the connected profile's, G23):
//! through it, a host name is resolved by the proxy, so only IP-literal URLs can be checked
//! here.

use parking_lot::{Mutex, RwLock};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, ToSocketAddrs as _};
use std::sync::Arc;
use std::time::Duration;

use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use reqwest::{Url, redirect};

pub use reqwest;

pub const MAX_REDIRECTS: usize = 5;
pub const TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("not an http(s) URL: {0}")]
    BadUrl(String),
    #[error("refused: {0} is not a public address")]
    Private(String),
}

/// Which addresses may be contacted.
#[derive(Debug, Clone, Default)]
pub struct Policy {
    /// Refuse non-public addresses.
    pub block_private: bool,
    /// Exact socket addresses allowed even so (tests only).
    pub allow: Vec<SocketAddr>,
}

/// The proxy every client uses (`socks5://`, `socks5h://` or `http://` URL), and how many
/// times it was set, for clients to notice.
static PROXY: RwLock<(Option<String>, u64)> = RwLock::new((None, 0));

/// Send every request of every [`Net`] through `proxy` (`None`: directly). Requests already
/// under way finish as they started.
pub fn set_proxy(proxy: Option<String>) {
    let mut p = PROXY.write();
    if p.0 != proxy {
        *p = (proxy, p.1 + 1);
    }
}

/// An HTTP client with its address policy.
#[derive(Clone)]
pub struct Net {
    /// The client, and the [`PROXY`] generation it was built for.
    client: Arc<Mutex<(reqwest::Client, u64)>>,
    policy: Arc<Policy>,
}

impl Net {
    /// For URLs from messages (media previews): non-public addresses are refused, except
    /// those in `BLETHER_MEDIA_ALLOW` in a `test-hooks` build.
    pub fn guarded() -> Net {
        Net::new(Policy { block_private: true, allow: allow_from_env() })
    }

    /// For servers the user configured themselves (a self-hosted Up1 on the LAN is fine).
    pub fn trusted() -> Net {
        Net::new(Policy::default())
    }

    pub fn new(policy: Policy) -> Net {
        let policy = Arc::new(policy);
        let (proxy, generation) = PROXY.read().clone();
        let client = build(&policy, proxy.as_deref());
        Net { client: Arc::new(Mutex::new((client, generation))), policy }
    }

    /// The client, rebuilt if the proxy changed since.
    pub fn client(&self) -> reqwest::Client {
        let (proxy, generation) = PROXY.read().clone();
        let mut c = self.client.lock();
        if c.1 != generation {
            *c = (build(&self.policy, proxy.as_deref()), generation);
        }
        c.0.clone()
    }

    /// Parse and check a URL before requesting it.
    pub fn url(&self, url: &str) -> Result<Url, Error> {
        let url = Url::parse(url).map_err(|_| Error::BadUrl(url.to_owned()))?;
        check(&url, &self.policy)?;
        Ok(url)
    }

    /// A checked GET request.
    pub fn get(&self, url: &str) -> Result<reqwest::RequestBuilder, Error> {
        Ok(self.client().get(self.url(url)?))
    }
}

fn build(policy: &Arc<Policy>, proxy: Option<&str>) -> reqwest::Client {
    {
        let redirect_policy = policy.clone();
        let mut builder = reqwest::Client::builder()
            .tls_backend_preconfigured(tls_config())
            .user_agent(concat!("Blether/", env!("CARGO_PKG_VERSION")))
            .referer(false)
            .connect_timeout(TIMEOUT)
            .read_timeout(TIMEOUT)
            .redirect(redirect::Policy::custom(move |attempt| {
                if attempt.previous().len() >= MAX_REDIRECTS {
                    return attempt.error("too many redirects");
                }
                match check(attempt.url(), &redirect_policy) {
                    Ok(()) => attempt.follow(),
                    Err(e) => attempt.error(e),
                }
            }));
        if policy.block_private {
            builder = builder.dns_resolver(PublicOnly);
        }
        // The profile's proxy comes before any from the environment.
        if let Some(p) = proxy {
            match reqwest::Proxy::all(p) {
                Ok(p) => builder = builder.proxy(p),
                // Checked when the profile was saved; refuse rather than go direct.
                Err(_) => builder = builder.proxy(reqwest::Proxy::all("socks5h://0.0.0.0:9").expect("valid")),
            }
        }
        builder.build().expect("HTTP client configuration is valid")
    }
}

/// Why [`read_capped`] gave no body.
#[derive(Debug, thiserror::Error)]
pub enum BodyError {
    #[error("the answer is larger than {0} bytes")]
    TooLarge(u64),
    #[error("the answer took longer than {} s to arrive", .0.as_secs())]
    TooSlow(Duration),
    #[error(transparent)]
    Http(#[from] reqwest::Error),
}

/// The longest a body takes to arrive: each read has its own timeout, but a server sending a
/// byte at a time could otherwise go on for ever.
pub const BODY_WITHIN: Duration = Duration::from_secs(300);

/// A response's body, refused once it is longer than `max` bytes: by its Content-Length,
/// else as it arrives (never buffered whole first, nor past `max`), or once it has taken
/// [`BODY_WITHIN`].
pub async fn read_capped(resp: reqwest::Response, max: u64) -> Result<Vec<u8>, BodyError> {
    read_within(resp, max, BODY_WITHIN).await
}

async fn read_within(mut resp: reqwest::Response, max: u64, within: Duration) -> Result<Vec<u8>, BodyError> {
    if resp.content_length().is_some_and(|len| len > max) {
        return Err(BodyError::TooLarge(max));
    }
    let read = async move {
        let mut body = Vec::new();
        while let Some(chunk) = resp.chunk().await? {
            if (body.len() + chunk.len()) as u64 > max {
                return Err(BodyError::TooLarge(max));
            }
            body.extend_from_slice(&chunk);
        }
        Ok(body)
    };
    tokio::time::timeout(within, read).await.map_err(|_| BodyError::TooSlow(within))?
}

/// Scheme and (for IP literals) address checks; host names are checked at resolution.
fn check(url: &Url, policy: &Policy) -> Result<(), Error> {
    if !matches!(url.scheme(), "http" | "https") {
        return Err(Error::BadUrl(url.to_string()));
    }
    if !policy.block_private {
        return Ok(());
    }
    let ip = match url.host() {
        Some(url::Host::Ipv4(ip)) => IpAddr::V4(ip),
        Some(url::Host::Ipv6(ip)) => IpAddr::V6(ip),
        Some(url::Host::Domain(d)) if d.eq_ignore_ascii_case("localhost") || d.to_ascii_lowercase().ends_with(".localhost") => {
            return Err(Error::Private(d.to_owned()));
        }
        Some(url::Host::Domain(_)) => return Ok(()),
        None => return Err(Error::BadUrl(url.to_string())),
    };
    let port = url.port_or_known_default().unwrap_or(0);
    if is_public(ip) || policy.allow.contains(&SocketAddr::new(ip, port)) {
        Ok(())
    } else {
        Err(Error::Private(SocketAddr::new(ip, port).to_string()))
    }
}

/// Socket addresses allowed for tests: `BLETHER_MEDIA_ALLOW=127.0.0.1:8080,[::1]:9000`.
/// Only loopback addresses are accepted, each with its exact port, and only with the
/// `test-hooks` feature: otherwise none, whatever the environment says.
pub fn allow_from_env() -> Vec<SocketAddr> {
    if !cfg!(feature = "test-hooks") {
        return Vec::new();
    }
    std::env::var("BLETHER_MEDIA_ALLOW")
        .unwrap_or_default()
        .split(',')
        .filter_map(|s| s.trim().parse::<SocketAddr>().ok())
        .filter(|a| a.ip().is_loopback() && a.port() != 0)
        .collect()
}

/// Whether an address is on the public internet.
pub fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_public_v4(v4),
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_public_v4(v4);
            }
            // Only global unicast (2000::/3); everything else (loopback, unique and
            // site-local, link-local, multicast, NAT64, IPv4-compatible) is outside it.
            let s = v6.segments();
            (s[0] & 0xe000) == 0x2000
                && !(s[0] == 0x2001 && s[1] == 0x0000 // Teredo (tunnels to any IPv4)
                    || s[0] == 0x2001 && (s[1] & 0xffe0) == 0x0020 // ORCHIDv2 (non-routed)
                    || s[0] == 0x2001 && (s[1] & 0xfff0) == 0x0010 // ORCHID (deprecated)
                    || s[0] == 0x2001 && s[1] == 0x0db8 // documentation
                    || s[0] == 0x2002 // 6to4 (tunnels to any IPv4)
                    || s[0] == 0x3fff && s[1] < 0x1000) // documentation (3fff::/20)
        }
    }
}

fn is_public_v4(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    !(ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_broadcast()
        || ip.is_documentation()
        || ip.is_unspecified()
        || ip.is_multicast()
        || o[0] == 0
        || (o[0] == 100 && (o[1] & 0xc0) == 64) // shared address space (CGNAT)
        || (o[0] == 192 && o[1] == 0 && o[2] == 0) // IETF protocol assignments
        || (o[0] == 192 && o[1] == 88 && o[2] == 99) // 6to4 relay anycast (deprecated)
        || (o[0] == 198 && (o[1] & 0xfe) == 18) // benchmarking
        || o[0] >= 240) // reserved
}

/// A resolver that returns only public addresses.
struct PublicOnly;

impl Resolve for PublicOnly {
    fn resolve(&self, name: Name) -> Resolving {
        let host = name.as_str().to_owned();
        Box::pin(async move {
            let lookup = host.clone();
            let addrs = tokio::task::spawn_blocking(move || (lookup.as_str(), 0).to_socket_addrs().map(|a| a.collect::<Vec<_>>()))
                .await
                .map_err(|e| Box::new(e) as Box<dyn std::error::Error + Send + Sync>)??;
            let public: Vec<SocketAddr> = addrs.into_iter().filter(|a| is_public(a.ip())).collect();
            if public.is_empty() {
                return Err(Box::new(Error::Private(host)) as Box<dyn std::error::Error + Send + Sync>);
            }
            Ok(Box::new(public.into_iter()) as Addrs)
        })
    }
}

/// rustls with the ring provider (as in weechat-api: aws-lc-sys does not link in the Tauri
/// binary with the system toolchain; rustls deprecates ring's provider only for lacking
/// post-quantum key exchange) and the system's root certificates (Android's too, see
/// [`weechat_api::roots`]).
#[allow(deprecated)]
fn tls_config() -> rustls::ClientConfig {
    let roots = weechat_api::roots::system_roots();
    rustls::ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .with_safe_default_protocol_versions()
        .expect("ring supports the default TLS versions")
        .with_root_certificates(roots)
        .with_no_client_auth()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn public_addresses() {
        for ip in ["1.1.1.1", "8.8.8.8", "2606:4700:4700::1111", "::ffff:1.1.1.1", "2a00:1450:4007:80e::200e", "2001:4860:4860::8888", "3fff:1000::1"]
        {
            assert!(is_public(ip.parse().unwrap()), "{ip}");
        }
        for ip in [
            "127.0.0.1",
            "10.1.2.3",
            "172.16.0.1",
            "192.168.1.1",
            "169.254.169.254",
            "100.64.0.1",
            "0.0.0.0",
            "255.255.255.255",
            "224.0.0.1",
            "192.0.0.1",
            "198.18.0.1",
            "240.0.0.1",
            "::1",
            "::",
            "fd00::1",
            "fe80::1",
            "::ffff:127.0.0.1",
            "64:ff9b::7f00:1",
            "2001:db8::1",
            "ff02::1",
            "2002:7f00:1::1",
            "2001:0:4136:e378:8000:63bf:3fff:fdd2",
            "fec0::1",
            "2001:20::1",
            "2001:10::1",
            "3fff::1",
            "192.88.99.1",
            "::7f00:1",
            "4000::1",
            "100::1",
        ] {
            assert!(!is_public(ip.parse().unwrap()), "{ip}");
        }
    }

    #[test]
    fn url_checks() {
        let guarded = Policy { block_private: true, allow: vec!["127.0.0.1:8080".parse().unwrap()] };
        let ok = |u: &str| check(&Url::parse(u).unwrap(), &guarded).is_ok();
        assert!(ok("https://example.org/a.png"));
        assert!(ok("http://127.0.0.1:8080/a.png"), "allowed for tests");
        assert!(!ok("http://127.0.0.1:8081/a.png"), "only the exact port");
        assert!(!ok("http://[::1]:8080/"));
        assert!(!ok("http://localhost:8080/"));
        assert!(!ok("http://192.168.1.1/"));
        assert!(!ok("http://169.254.169.254/latest/meta-data"));
        assert!(!ok("file:///etc/passwd"));
        assert!(!ok("ftp://example.org/"));
        let trusted = Policy::default();
        assert!(check(&Url::parse("http://192.168.1.10:9000/").unwrap(), &trusted).is_ok());
    }

    #[tokio::test]
    async fn private_names_are_refused_after_resolution() {
        let net = Net::new(Policy { block_private: true, allow: vec![] });
        // `localhost.` resolves to loopback; the trailing dot dodges the name check above,
        // so this exercises the resolver.
        let err = net.get("http://localhost.:1/").unwrap().send().await.unwrap_err();
        assert!(format!("{err:?}").contains("Private(\"localhost.\")"), "{err:?}");
    }

    /// One HTTP answer from a local server: `length` is the Content-Length sent, if any.
    async fn serve(body: usize, length: Option<usize>) -> String {
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let (mut s, _) = listener.accept().await.unwrap();
            let mut buf = [0; 4096];
            let _ = s.read(&mut buf).await;
            let header = match length {
                Some(n) => format!("HTTP/1.1 200 OK\r\nContent-Length: {n}\r\nConnection: close\r\n\r\n"),
                None => "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n".to_owned(),
            };
            let _ = s.write_all(header.as_bytes()).await;
            let _ = s.write_all(&vec![b'a'; body]).await;
        });
        format!("http://{addr}/")
    }

    #[tokio::test]
    async fn bodies_past_the_cap_are_refused() {
        let get = |url: String| async move { Net::trusted().get(&url).unwrap().send().await.unwrap() };
        assert_eq!(read_capped(get(serve(100, Some(100)).await).await, 100).await.unwrap().len(), 100);
        assert_eq!(read_capped(get(serve(100, None).await).await, 100).await.unwrap().len(), 100);
        // By its Content-Length, before reading any of it.
        assert!(matches!(read_capped(get(serve(0, Some(101)).await).await, 100).await, Err(BodyError::TooLarge(100))));
        // Without one, as it arrives.
        assert!(matches!(read_capped(get(serve(1 << 20, None).await).await, 100).await, Err(BodyError::TooLarge(100))));
    }

    #[tokio::test]
    async fn a_body_arriving_a_byte_at_a_time_is_given_up() {
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let (mut s, _) = listener.accept().await.unwrap();
            let _ = s.read(&mut [0; 4096]).await;
            let _ = s.write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n").await;
            // Each byte well within the read timeout.
            for _ in 0..100 {
                if s.write_all(b"a").await.is_err() {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        });
        let resp = Net::trusted().get(&format!("http://{addr}/")).unwrap().send().await.unwrap();
        let started = std::time::Instant::now();
        let within = Duration::from_millis(500);
        assert!(matches!(read_within(resp, 1 << 20, within).await, Err(BodyError::TooSlow(w)) if w == within));
        assert!(started.elapsed() < Duration::from_secs(2));
    }
}
