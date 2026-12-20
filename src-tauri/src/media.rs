//! Media for the webview without giving it network access: bytes Blether fetched or holds
//! (previews, the upload sheet's thumbnail) are served from memory through the
//! `blether-media://localhost/<key>` scheme, which the CSP allows for images and media.

use parking_lot::Mutex;
use std::sync::Arc;

use blether_net::{Net, reqwest};
use serde::Serialize;
use tauri::http::{Response, StatusCode, header};

/// Bytes kept in memory for previews.
pub const CACHE_BYTES: usize = 64 * 1024 * 1024;

pub const SCHEME: &str = "blether-media";

/// Where the webview finds the scheme: `blether-media://localhost/` with WebKitGTK, and
/// `http://blether-media.localhost/` on Android, whose WebView only intercepts http(s).
#[cfg(not(target_os = "android"))]
const URL_PREFIX: &str = "blether-media://localhost/";
#[cfg(target_os = "android")]
const URL_PREFIX: &str = "http://blether-media.localhost/";

/// The URL the webview loads a cached entry from.
pub fn url(key: &str) -> String {
    format!("{URL_PREFIX}{key}")
}

#[derive(Clone)]
pub struct Entry {
    pub mime: String,
    pub bytes: Arc<Vec<u8>>,
}

/// An LRU cache bounded by total size.
pub struct MediaCache {
    inner: Mutex<(lru::LruCache<String, Entry>, usize)>,
    limit: usize,
}

impl MediaCache {
    pub fn new(limit: usize) -> MediaCache {
        MediaCache { inner: Mutex::new((lru::LruCache::unbounded(), 0)), limit }
    }

    /// Keep an entry; the least recently used ones go when over the limit.
    pub fn insert(&self, key: String, entry: Entry) {
        let mut guard = self.inner.lock();
        let (cache, total) = &mut *guard;
        *total += entry.bytes.len();
        if let Some(old) = cache.put(key, entry) {
            *total -= old.bytes.len();
        }
        while *total > self.limit && cache.len() > 1 {
            if let Some((_, old)) = cache.pop_lru() {
                *total -= old.bytes.len();
            }
        }
    }

    pub fn get(&self, key: &str) -> Option<Entry> {
        self.inner.lock().0.get(key).cloned()
    }

    pub fn remove(&self, key: &str) {
        let mut guard = self.inner.lock();
        let (cache, total) = &mut *guard;
        if let Some(old) = cache.pop(key) {
            *total -= old.bytes.len();
        }
    }

    /// Answer a `blether-media:` request (path = key), honouring `Range` so audio and video
    /// can seek.
    pub fn respond(&self, path: &str, range: Option<&str>) -> Response<Vec<u8>> {
        let key = path.trim_start_matches('/');
        match self.get(key) {
            Some(e) => serve(&e.mime, &e.bytes, range),
            None => status(StatusCode::NOT_FOUND),
        }
    }
}

impl Default for MediaCache {
    fn default() -> Self {
        MediaCache::new(CACHE_BYTES)
    }
}

fn status(code: StatusCode) -> Response<Vec<u8>> {
    Response::builder().status(code).body(Vec::new()).unwrap()
}

/// `bytes=a-b`, `bytes=a-`, `bytes=-n` → inclusive byte range within `len`.
fn parse_range(range: &str, len: usize) -> Option<(usize, usize)> {
    let spec = range.trim().strip_prefix("bytes=")?;
    if spec.contains(',') || len == 0 {
        return None;
    }
    let (a, b) = spec.split_once('-')?;
    let (start, end) = match (a.trim(), b.trim()) {
        ("", n) => {
            let n: usize = n.parse().ok()?;
            (len.saturating_sub(n), len - 1)
        }
        (a, "") => (a.parse().ok()?, len - 1),
        (a, b) => (a.parse().ok()?, b.parse::<usize>().ok()?.min(len - 1)),
    };
    (start <= end && start < len).then_some((start, end))
}

/// A response for `bytes` (whole, or the requested range).
pub fn serve(mime: &str, bytes: &[u8], range: Option<&str>) -> Response<Vec<u8>> {
    let base = Response::builder()
        .header(header::CONTENT_TYPE, mime)
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CACHE_CONTROL, "no-store")
        .header("X-Content-Type-Options", "nosniff");
    match range {
        Some(r) => match parse_range(r, bytes.len()) {
            Some((start, end)) => base
                .status(StatusCode::PARTIAL_CONTENT)
                .header(header::CONTENT_RANGE, format!("bytes {start}-{end}/{}", bytes.len()))
                .body(bytes[start..=end].to_vec())
                .unwrap(),
            None => Response::builder()
                .status(StatusCode::RANGE_NOT_SATISFIABLE)
                .header(header::CONTENT_RANGE, format!("bytes */{}", bytes.len()))
                .body(Vec::new())
                .unwrap(),
        },
        None => base.status(StatusCode::OK).body(bytes.to_vec()).unwrap(),
    }
}

/// Cache key for some content: hex SHA-256 of a string.
pub fn key_for(s: &str) -> String {
    use sha2::Digest;
    hex::encode(sha2::Sha256::digest(s.as_bytes()))
}

// ---- previews (F11): fetched through the guarded client, only when the UI asks ----

/// Text previews: files and lines shown, bytes fetched.
const TEXT_FILES: usize = 3;
const TEXT_LINES: usize = 200;
const TEXT_BYTES: u64 = 2 * 1024 * 1024;

/// A preview ready to show.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Preview {
    /// `image`, `audio`, `video` or `text`.
    pub kind: &'static str,
    /// `blether-media:` URL (not for text).
    pub src: Option<String>,
    pub mime: String,
    /// Size in bytes, when known.
    pub bytes: Option<u64>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// File name (Up1 uploads).
    pub name: Option<String>,
    /// Text previews.
    pub files: Vec<TextFile>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct TextFile {
    pub name: String,
    pub text: String,
    /// Lines were cut.
    pub truncated: bool,
}

impl Preview {
    fn media(kind: &'static str, src: String, mime: String, bytes: Option<u64>) -> Preview {
        Preview { kind, src: Some(src), mime, bytes, width: None, height: None, name: None, files: Vec::new() }
    }
}

/// The media proxy: fetches previews with the guarded client and serves them from memory.
pub struct Media {
    pub cache: Arc<MediaCache>,
    net: Net,
    trusted: Net,
}

fn mb(n: u64) -> String {
    format!("{:.0} MB", n as f64 / 1_000_000.0)
}

/// SVG is text: recognise it by its start (after an optional BOM, XML declaration, comments).
fn looks_like_svg(bytes: &[u8]) -> bool {
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(1024)]);
    let t = head.trim_start_matches('\u{feff}').trim_start();
    (t.starts_with("<svg") || t.starts_with("<?xml") || t.starts_with("<!--")) && head.contains("<svg")
}

/// The real type of some bytes. SVG first (infer calls it `text/xml`); Ogg Opus as the
/// container type (`audio/ogg`) players expect.
fn sniff(bytes: &[u8]) -> Option<String> {
    if looks_like_svg(bytes) {
        return Some("image/svg+xml".to_owned());
    }
    infer::get(bytes).map(|t| match t.mime_type() {
        "audio/opus" => "audio/ogg".to_owned(),
        m => m.to_owned(),
    })
}

/// A text preview's source: `gist:<hex id>` or `pastebin:<id>`.
#[derive(Debug, PartialEq, Eq)]
enum TextSource<'a> {
    Gist(&'a str),
    Pastebin(&'a str),
}

/// The source of `src`, if it names one with an id (not empty, of the characters its site
/// uses, at most 64): never a request to the site's index.
fn text_source(src: &str) -> Option<TextSource<'_>> {
    let id = |prefix: &str, ok: fn(char) -> bool| src.strip_prefix(prefix).filter(|id| !id.is_empty() && id.len() <= 64 && id.chars().all(ok));
    if let Some(id) = id("gist:", |c| c.is_ascii_hexdigit()) {
        Some(TextSource::Gist(id))
    } else {
        id("pastebin:", |c| c.is_ascii_alphanumeric()).map(TextSource::Pastebin)
    }
}

fn first_lines(text: &str) -> (String, bool) {
    let mut lines = text.lines();
    let shown: Vec<&str> = lines.by_ref().take(TEXT_LINES).collect();
    (shown.join("\n"), lines.next().is_some())
}

/// The first files of a gist, from GitHub's answer.
fn gist_files(body: &[u8]) -> Result<Vec<TextFile>, String> {
    let json: serde_json::Value = serde_json::from_slice(body).map_err(|_| "unexpected answer from GitHub")?;
    Ok(json["files"]
        .as_object()
        .into_iter()
        .flatten()
        .take(TEXT_FILES)
        .map(|(name, f)| {
            let (text, cut) = first_lines(f["content"].as_str().unwrap_or(""));
            TextFile { name: name.clone(), text, truncated: cut || f["truncated"].as_bool() == Some(true) }
        })
        .collect())
}

impl Media {
    pub fn new(cache: Arc<MediaCache>, net: Net) -> Media {
        Media { cache, net, trusted: Net::trusted() }
    }

    /// GET a URL; fails when the body is larger than `max` (Content-Length or streamed).
    async fn fetch(&self, net: &Net, url: &str, max: u64) -> Result<Vec<u8>, String> {
        let too_big = || format!("larger than {} (the preview limit)", mb(max));
        let resp = net.get(url).map_err(|e| e.to_string())?.send().await.map_err(|e| describe(&e))?;
        let status = resp.status();
        if !status.is_success() {
            return Err(format!("{} answered {status}", host_of(url)));
        }
        blether_net::read_capped(resp, max).await.map_err(|e| match e {
            blether_net::BodyError::TooLarge(_) => too_big(),
            e @ blether_net::BodyError::TooSlow(_) => e.to_string(),
            blether_net::BodyError::Http(e) => describe(&e),
        })
    }

    /// Fetch a preview: `kind` is the UI's guess (`image`, `audio`, `video`, `text`, `up1`)
    /// and `src` what to fetch. Up1 links of `own` (the configured server) skip the private
    /// address block; share.riseup.net and the configured server are recognised.
    pub async fn preview(&self, kind: &str, src: &str, max_bytes: u64, own: &up1::Server) -> Result<Preview, String> {
        match kind {
            "image" => self.image(src, max_bytes).await,
            "audio" => self.stream("audio", src, max_bytes).await,
            "video" => self.stream("video", src, max_bytes).await,
            "text" => self.text(src).await,
            "up1" => self.up1(src, max_bytes, own).await,
            _ => Err(format!("unknown preview kind {kind}")),
        }
    }

    async fn image(&self, url: &str, max: u64) -> Result<Preview, String> {
        let body = self.fetch(&self.net, url, max).await?;
        self.image_bytes(&key_for(url), body, None)
    }

    fn image_bytes(&self, key: &str, body: Vec<u8>, name: Option<String>) -> Result<Preview, String> {
        let mime = sniff(&body).filter(|m| m.starts_with("image/")).ok_or("not an image")?;
        let size = imagesize::blob_size(&body).ok();
        let bytes = body.len() as u64;
        self.cache.insert(key.to_owned(), Entry { mime: mime.clone(), bytes: Arc::new(body) });
        Ok(Preview {
            width: size.map(|s| s.width as u32),
            height: size.map(|s| s.height as u32),
            name,
            ..Preview::media("image", url(key), mime, Some(bytes))
        })
    }

    /// Audio/video: downloaded whole (within the preview limit) and handed to the page as
    /// bytes ([`Media::bytes`]), which plays them from a `blob:` URL. WebKitGTK's media
    /// player loads only http(s) and blob URLs, not custom schemes like `blether-media:`.
    async fn stream(&self, kind: &'static str, url: &str, max: u64) -> Result<Preview, String> {
        let body = self.fetch(&self.net, url, max).await?;
        let mime = sniff(&body).ok_or("unknown file type")?;
        let ok = match kind {
            "audio" => mime.starts_with("audio/") || mime == "video/webm" || mime == "video/mp4",
            _ => mime.starts_with("video/"),
        };
        if !ok {
            return Err(format!("not {kind} ({mime})"));
        }
        let key = key_for(url);
        let bytes = body.len() as u64;
        self.cache.insert(key.clone(), Entry { mime: mime.clone(), bytes: Arc::new(body) });
        let kind = if mime.starts_with("audio/") { "audio" } else { kind };
        Ok(Preview::media(kind, self::url(&key), mime, Some(bytes)))
    }

    async fn text(&self, src: &str) -> Result<Preview, String> {
        let mut files = Vec::new();
        match text_source(src).ok_or("unknown text source")? {
            TextSource::Gist(id) => {
                let body = self.fetch(&self.net, &format!("https://api.github.com/gists/{id}"), TEXT_BYTES).await?;
                // Up to 2 MB of JSON: read on a blocking thread.
                files = tokio::task::spawn_blocking(move || gist_files(&body)).await.map_err(|e| e.to_string())??;
            }
            TextSource::Pastebin(id) => {
                let body = self.fetch(&self.net, &format!("https://pastebin.com/raw/{id}"), TEXT_BYTES).await?;
                let (text, truncated) = first_lines(&String::from_utf8_lossy(&body));
                files.push(TextFile { name: format!("pastebin.com/{id}"), text, truncated });
            }
        }
        if files.is_empty() {
            return Err("nothing to show".into());
        }
        Ok(Preview { kind: "text", src: None, mime: "text/plain".into(), bytes: None, width: None, height: None, name: None, files })
    }

    /// An Up1 link: download, decrypt here, show by type.
    async fn up1(&self, link: &str, max: u64, own: &up1::Server) -> Result<Preview, String> {
        let riseup = up1::Server::riseup();
        let (server, net) = if let Some(seed) = own.seed_of(link) {
            ((own, seed), &self.trusted)
        } else if let Some(seed) = riseup.seed_of(link) {
            ((&riseup, seed), &self.net)
        } else {
            return Err("not a link to a known Up1 server".into());
        };
        let (srv, seed) = server;
        let ident = up1::ident_for(seed).map_err(|e| e.to_string())?;
        let body = self
            .fetch(net, &format!("{}i/{ident}", srv.base), max + 64 * 1024)
            .await
            .map_err(|e| if e.contains("404") { "expired or deleted".to_owned() } else { e })?;
        let seed = seed.to_owned();
        let file = tokio::task::spawn_blocking(move || up1::decrypt_vec(&seed, body)).await.map_err(|e| e.to_string())?.map_err(|e| e.to_string())?;
        let key = key_for(link);
        let mime = sniff(&file.data).unwrap_or_else(|| file.mime.clone());
        let name = Some(file.name.clone()).filter(|n| !n.is_empty());
        if mime.starts_with("image/") {
            return self.image_bytes(&key, file.data, name);
        }
        if mime.starts_with("audio/") || mime.starts_with("video/") {
            let kind = if mime.starts_with("audio/") { "audio" } else { "video" };
            let bytes = file.data.len() as u64;
            self.cache.insert(key.clone(), Entry { mime: mime.clone(), bytes: Arc::new(file.data) });
            return Ok(Preview { name, ..Preview::media(kind, url(&key), mime, Some(bytes)) });
        }
        if file.mime.starts_with("text/") || std::str::from_utf8(&file.data).is_ok() {
            let (text, truncated) = first_lines(&String::from_utf8_lossy(&file.data));
            let name = name.unwrap_or_else(|| "text".into());
            return Ok(Preview {
                kind: "text",
                src: None,
                mime: file.mime,
                bytes: Some(file.data.len() as u64),
                width: None,
                height: None,
                name: Some(name.clone()),
                files: vec![TextFile { name, text, truncated }],
            });
        }
        Err(format!("cannot preview {mime}"))
    }

    /// Answer a `blether-media:` request (images) from memory.
    pub fn respond(&self, path: &str, range: Option<&str>) -> Response<Vec<u8>> {
        self.cache.respond(path, range)
    }

    /// The bytes behind a `blether-media:` URL (audio and video, played from a `blob:`).
    pub fn bytes(&self, src: &str) -> Option<(String, Arc<Vec<u8>>)> {
        let key = src.strip_prefix(URL_PREFIX)?;
        self.cache.get(key).map(|e| (e.mime, e.bytes))
    }
}

fn host_of(url: &str) -> String {
    reqwest::Url::parse(url).ok().and_then(|u| u.host_str().map(str::to_owned)).unwrap_or_default()
}

/// A readable reason for a failed request (refusals of private addresses included).
fn describe(e: &reqwest::Error) -> String {
    let mut msg = e.to_string();
    let mut src = std::error::Error::source(e);
    while let Some(s) = src {
        msg = s.to_string();
        src = s.source();
    }
    if e.is_timeout() {
        "timed out".into()
    } else if e.is_redirect() {
        format!("redirect refused: {msg}")
    } else {
        msg
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An empty id would fetch the site's index (`api.github.com/gists/`: public gists).
    #[test]
    fn a_text_source_needs_an_id() {
        assert_eq!(text_source("gist:0a1b"), Some(TextSource::Gist("0a1b")));
        assert_eq!(text_source("pastebin:Ab12"), Some(TextSource::Pastebin("Ab12")));
        for bad in ["gist:", "pastebin:", "gist:xyz", "pastebin:a/b", "other:1", &format!("gist:{}", "a".repeat(65))] {
            assert_eq!(text_source(bad), None, "{bad}");
        }
    }

    #[test]
    fn ranges() {
        let data: Vec<u8> = (0..100).collect();
        let r = serve("audio/ogg", &data, Some("bytes=10-19"));
        assert_eq!(r.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(r.headers()[header::CONTENT_RANGE], "bytes 10-19/100");
        assert_eq!(r.body(), &(10..20).collect::<Vec<u8>>());
        assert_eq!(serve("a/b", &data, Some("bytes=90-")).body().len(), 10);
        assert_eq!(serve("a/b", &data, Some("bytes=-5")).body(), &[95, 96, 97, 98, 99]);
        assert_eq!(serve("a/b", &data, Some("bytes=50-500")).body().len(), 50);
        assert_eq!(serve("a/b", &data, Some("bytes=100-")).status(), StatusCode::RANGE_NOT_SATISFIABLE);
        assert_eq!(serve("a/b", &data, Some("bytes=0-1,5-6")).status(), StatusCode::RANGE_NOT_SATISFIABLE);
        let whole = serve("image/png", &data, None);
        assert_eq!((whole.status(), whole.body().len()), (StatusCode::OK, 100));
        assert_eq!(whole.headers()[header::CONTENT_TYPE], "image/png");
    }

    #[test]
    fn cache_evicts_least_recently_used_by_size() {
        let c = MediaCache::new(10);
        let e = |n: usize| Entry { mime: "a/b".into(), bytes: Arc::new(vec![0; n]) };
        c.insert("a".into(), e(4));
        c.insert("b".into(), e(4));
        assert!(c.get("a").is_some()); // a is now more recent than b
        c.insert("c".into(), e(4));
        assert!(c.get("b").is_none() && c.get("a").is_some() && c.get("c").is_some());
        assert_eq!(c.respond("/c", None).status(), StatusCode::OK);
        assert_eq!(c.respond("/zzz", None).status(), StatusCode::NOT_FOUND);
        c.remove("c");
        assert!(c.get("c").is_none());
    }
}
