//! Media for the webview without giving it network access: bytes Blether fetched or holds
//! (previews, the upload sheet's thumbnail) are served from memory through the
//! `blether-media://localhost/<key>` scheme, which the CSP allows for images and media.

use std::sync::{Arc, Mutex};

use tauri::http::{Response, StatusCode, header};

/// Bytes kept in memory for previews.
pub const CACHE_BYTES: usize = 64 * 1024 * 1024;

pub const SCHEME: &str = "blether-media";

/// The URL the webview loads a cached entry from.
pub fn url(key: &str) -> String {
    format!("{SCHEME}://localhost/{key}")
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
        let mut guard = self.inner.lock().unwrap();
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
        self.inner.lock().unwrap().0.get(key).cloned()
    }

    pub fn remove(&self, key: &str) {
        let mut guard = self.inner.lock().unwrap();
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

#[cfg(test)]
mod tests {
    use super::*;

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
