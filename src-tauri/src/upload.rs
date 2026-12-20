//! Uploads of pasted or dropped files to an Up1 server (share.riseup.net by default):
//! files wait as "pending" while the confirmation sheet shows them, then are stripped of
//! location and camera data, encrypted ([`up1`]) and uploaded. The link carries the key.
//!
//! Recent uploads (with their delete keys) are kept in `uploads.json` (mode 0600) until the
//! server has expired them (12 hours), so they can be deleted early.

use parking_lot::Mutex;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use blether_net::Net;
use serde::{Deserialize, Serialize};

use crate::media::{self, Entry, MediaCache};
use crate::settings::Prefs;

/// How long share.riseup.net keeps files.
pub const KEEP: Duration = Duration::from_secs(12 * 3600);
/// At most one upload this often: share.riseup.net is a donation-funded service.
pub const INTERVAL: Duration = Duration::from_secs(5);

/// A file waiting for confirmation.
#[derive(Debug, Clone, Serialize)]
pub struct Prepared {
    pub id: String,
    pub name: String,
    pub size: usize,
    pub mime: String,
    /// `blether-media:` URL of the file, for images (the sheet's thumbnail).
    pub preview: Option<String>,
}

struct Pending {
    name: String,
    mime: String,
    bytes: Arc<Vec<u8>>,
    added: Instant,
    /// Set while it is being uploaded: told when it is cancelled, which ends the upload.
    uploading: Option<Arc<tokio::sync::Notify>>,
}

/// How long a file waits for its confirmation sheet, and how many files and bytes wait at
/// most: one a sheet was never answered for (another file offered over it, the window
/// closed) is let go, the oldest first.
const PENDING_KEPT: Duration = Duration::from_secs(15 * 60);
const PENDING_FILES: usize = 10;
const PENDING_BYTES: usize = 512 * 1024 * 1024;

/// A finished upload.
#[derive(Debug, Clone, Serialize)]
pub struct Uploaded {
    pub link: String,
    pub ident: String,
}

/// A remembered upload (`uploads.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    pub ident: String,
    pub delkey: String,
    /// Up1 server base URL.
    pub server: String,
    /// The file's real name (kept locally even when hidden from the upload).
    pub name: String,
    pub link: String,
    /// Upload time, ms since the epoch.
    pub time: u64,
}

/// A remembered upload as the shares list shows it.
#[derive(Debug, Clone, Serialize)]
pub struct Share {
    #[serde(flatten)]
    pub record: Record,
    /// The link that deletes it from the server.
    pub delete_link: Option<String>,
    /// When the server deletes it by itself, ms since the epoch.
    pub expires: u64,
}

impl Share {
    fn of(record: Record) -> Share {
        let delete_link = up1::Server::new(&record.server, "").ok().and_then(|s| s.delete_link(&record.ident, &record.delkey).ok());
        let expires = record.time + KEEP.as_millis() as u64;
        Share { record, delete_link, expires }
    }
}

pub struct Uploads {
    pending: Mutex<HashMap<String, Pending>>,
    last: tokio::sync::Mutex<Option<Instant>>,
    history: Arc<History>,
    net: Net,
}

/// `uploads.json`. Its methods read and write the file: call them on a blocking thread.
struct History {
    path: PathBuf,
    /// Held while the history is read, changed and written back (by an upload, a delete or
    /// forgetting them all), so that none undoes another.
    lock: Mutex<()>,
}

impl History {
    /// Remembered uploads that have not expired yet, newest first. A file that cannot be
    /// read as uploads is moved aside (`uploads.json.bad-<ms>`): its delete keys are not
    /// written over by the next upload.
    fn all(&self) -> Vec<Record> {
        let mut all: Vec<Record> = match std::fs::read(&self.path) {
            Ok(bytes) => match serde_json::from_slice(&bytes) {
                Ok(all) => all,
                Err(e) => {
                    let mut aside = self.path.as_os_str().to_owned();
                    aside.push(format!(".bad-{}", crate::util::now_ms()));
                    tracing::warn!("{} cannot be read ({e}); moved to {}", self.path.display(), PathBuf::from(&aside).display());
                    let _ = std::fs::rename(&self.path, &aside);
                    Vec::new()
                }
            },
            Err(_) => Vec::new(),
        };
        let cutoff = (crate::util::now_ms() as u64).saturating_sub(KEEP.as_millis() as u64);
        all.retain(|r| r.time > cutoff);
        all.sort_by_key(|r| std::cmp::Reverse(r.time));
        all
    }

    fn add(&self, record: Record) -> std::io::Result<()> {
        let _held = self.lock.lock();
        let mut all = self.all();
        all.push(record);
        self.write(&all)
    }

    fn remove(&self, ident: &str) -> std::io::Result<()> {
        let _held = self.lock.lock();
        let rest: Vec<Record> = self.all().into_iter().filter(|r| r.ident != ident).collect();
        self.write(&rest)
    }

    fn clear(&self) {
        let _held = self.lock.lock();
        let _ = self.write(&[]);
    }

    fn write(&self, all: &[Record]) -> std::io::Result<()> {
        if all.is_empty() {
            return match std::fs::remove_file(&self.path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            };
        }
        crate::drafts::write_private(&self.path, &serde_json::to_vec_pretty(all)?)
    }
}

/// Run `f` on a blocking thread (the history's file work), off the async runtime.
async fn off_runtime<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    tokio::task::spawn_blocking(f).await.map_err(|e| e.to_string())
}

impl Uploads {
    pub fn new(history_path: PathBuf) -> Uploads {
        // The Up1 server is the user's choice, so it may be on the LAN: no address block.
        Uploads {
            pending: Mutex::default(),
            last: tokio::sync::Mutex::new(None),
            history: Arc::new(History { path: history_path, lock: Mutex::new(()) }),
            net: Net::trusted(),
        }
    }

    /// Hold a file for the confirmation sheet. Its type is sniffed from the bytes.
    pub fn prepare(&self, cache: &MediaCache, name: &str, mime_hint: Option<&str>, bytes: Vec<u8>) -> Result<Prepared, String> {
        if bytes.len() > up1::MAX_BYTES {
            return Err(format!("{} is larger than {} MB", display_name(name), up1::MAX_BYTES / 1_000_000));
        }
        let mime = infer::get(&bytes)
            .map(|t| t.mime_type().to_owned())
            .or_else(|| mime_hint.filter(|m| m.len() <= 255 && m.contains('/') && !m.contains(['\n', '\r'])).map(str::to_owned))
            .unwrap_or_else(|| "application/octet-stream".to_owned());
        let id = crate::settings::random_token(12)?;
        let bytes = Arc::new(bytes);
        let preview = mime.starts_with("image/").then(|| {
            let key = format!("upload-{id}");
            cache.insert(key.clone(), Entry { mime: mime.clone(), bytes: bytes.clone() });
            media::url(&key)
        });
        let name = display_name(name);
        let prepared = Prepared { id: id.clone(), name: name.clone(), size: bytes.len(), mime: mime.clone(), preview };
        let mut pending = self.pending.lock();
        for gone in let_go(&mut pending, bytes.len(), Instant::now()) {
            cache.remove(&format!("upload-{gone}"));
        }
        pending.insert(id, Pending { name, mime, bytes, added: Instant::now(), uploading: None });
        Ok(prepared)
    }

    /// Let go of a waiting file; one being uploaded stops being uploaded.
    pub fn cancel(&self, cache: &MediaCache, id: &str) {
        if let Some(p) = self.pending.lock().remove(id)
            && let Some(cancelled) = p.uploading
        {
            cancelled.notify_one();
        }
        cache.remove(&format!("upload-{id}"));
    }

    /// Upload a pending file with the current preferences. Once: asked again while it is
    /// being uploaded (a second click), it is refused. Cancelled meanwhile, it ends there.
    pub async fn start(&self, cache: &MediaCache, id: &str, prefs: &Prefs) -> Result<Uploaded, String> {
        let cancelled = Arc::new(tokio::sync::Notify::new());
        {
            let mut pending = self.pending.lock();
            let p = pending.get_mut(id).ok_or("this file is no longer waiting to be uploaded")?;
            if p.uploading.is_some() {
                return Err("this file is being uploaded already".into());
            }
            p.uploading = Some(cancelled.clone());
        }
        let result = tokio::select! {
            r = self.upload(id, prefs) => r,
            () = cancelled.notified() => Err("the upload was cancelled".into()),
        };
        match &result {
            Ok(_) => self.cancel(cache, id),
            // Still waiting, to be tried again from its sheet.
            Err(_) => {
                if let Some(p) = self.pending.lock().get_mut(id) {
                    p.uploading = None;
                }
            }
        }
        result
    }

    async fn upload(&self, id: &str, prefs: &Prefs) -> Result<Uploaded, String> {
        let (name, mime, bytes) = {
            let pending = self.pending.lock();
            let p = pending.get(id).ok_or("this file is no longer waiting to be uploaded")?;
            (p.name.clone(), p.mime.clone(), p.bytes.clone())
        };
        let server = up1::Server::new(&prefs.upload_up1_server, &prefs.upload_up1_api_key).map_err(|e| e.to_string())?;
        let mut last = self.last.lock().await;
        if let Some(t) = *last {
            tokio::time::sleep(INTERVAL.saturating_sub(t.elapsed())).await;
        }
        let strip = prefs.upload_strip_metadata;
        let upload_name = upload_name(&name, &mime, prefs.upload_hide_name);
        let enc = tokio::task::spawn_blocking(move || {
            let data = if strip { strip_metadata(&mime, &bytes)? } else { bytes.to_vec() };
            up1::encrypt(&data, &mime, &upload_name).map_err(|e| e.to_string())
        })
        .await
        .map_err(|e| e.to_string())??;
        if !server.key_is_safe() {
            return Err(format!("{} does not use https://: its API key would be sent in the clear", server.base));
        }
        let uploaded = server.upload(&self.net.client(), &enc).await;
        // A failed attempt counts too: trying again waits as long.
        *last = Some(Instant::now());
        // The next upload need not wait for the history to be written.
        drop(last);
        let delkey = uploaded.map_err(|e| e.to_string())?;
        let link = server.link(&enc.seed);
        if prefs.upload_history {
            let record = Record {
                ident: enc.ident.clone(),
                delkey,
                server: server.base.clone(),
                name,
                link: link.clone(),
                time: crate::util::now_ms() as u64,
            };
            let history = self.history.clone();
            if let Err(e) = off_runtime(move || history.add(record)).await.and_then(|r| r.map_err(|e| e.to_string())) {
                tracing::warn!("cannot save {}: {e}", self.history.path.display());
            }
        }
        Ok(Uploaded { link, ident: enc.ident })
    }

    /// Remembered uploads that have not expired yet, newest first. Reads the file.
    pub fn history(&self) -> Vec<Record> {
        self.history.all()
    }

    /// [`Uploads::history`] with each upload's delete link and expiry, for the shares list.
    pub fn shares(&self) -> Vec<Share> {
        self.history().into_iter().map(Share::of).collect()
    }

    /// Delete an upload from its server now, and forget it.
    pub async fn delete(&self, ident: &str) -> Result<(), String> {
        let history = self.history.clone();
        let record = off_runtime(move || history.all()).await?.into_iter().find(|r| r.ident == ident).ok_or("unknown upload")?;
        let server = up1::Server::new(&record.server, "").map_err(|e| e.to_string())?;
        match server.delete(&self.net.client(), &record.ident, &record.delkey).await {
            // Already gone (expired or deleted elsewhere) counts as deleted.
            Ok(()) | Err(up1::Error::Server { code: 9, .. }) => {}
            Err(e) => return Err(e.to_string()),
        }
        let (history, ident) = (self.history.clone(), ident.to_owned());
        off_runtime(move || history.remove(&ident)).await?.map_err(|e| e.to_string())
    }

    /// Forget all remembered uploads (when the setting is turned off). Removes the file.
    pub fn forget_all(&self) {
        self.history.clear();
    }
}

/// Let go of the files waiting too long, then of the oldest until one of `adding` bytes
/// fits. Returns their ids.
fn let_go(pending: &mut HashMap<String, Pending>, adding: usize, now: Instant) -> Vec<String> {
    let mut gone: Vec<String> = pending.iter().filter(|(_, p)| now.duration_since(p.added) > PENDING_KEPT).map(|(id, _)| id.clone()).collect();
    for id in &gone {
        pending.remove(id);
    }
    let mut by_age: Vec<(Instant, String)> = pending.iter().map(|(id, p)| (p.added, id.clone())).collect();
    by_age.sort();
    let mut bytes: usize = pending.values().map(|p| p.bytes.len()).sum();
    for (_, id) in by_age {
        if pending.len() < PENDING_FILES && bytes + adding <= PENDING_BYTES {
            break;
        }
        if let Some(p) = pending.remove(&id) {
            bytes -= p.bytes.len();
            gone.push(id);
        }
    }
    gone
}

/// A file name for display: no path, no control characters, not empty.
fn display_name(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or("");
    let clean: String = base.chars().filter(|c| !c.is_control()).take(200).collect();
    if clean.trim().is_empty() { "file".to_owned() } else { clean }
}

/// The name stored in the encrypted header: the real one, or `upload.<ext>`.
pub fn upload_name(name: &str, mime: &str, hide: bool) -> String {
    if !hide {
        return display_name(name);
    }
    let from_mime = match mime {
        "image/jpeg" => Some("jpg"),
        "image/png" => Some("png"),
        "image/gif" => Some("gif"),
        "image/webp" => Some("webp"),
        "text/plain" => Some("txt"),
        _ => None,
    };
    let from_name = display_name(name)
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .filter(|e| e.len() <= 8 && e.chars().all(|c| c.is_ascii_alphanumeric()));
    match from_mime.map(str::to_owned).or(from_name) {
        Some(ext) => format!("upload.{ext}"),
        None => "upload".to_owned(),
    }
}

/// Remove location and camera data (EXIF, XMP, IPTC, comments) from JPEG, PNG and WebP
/// without re-encoding. Files that are not images, and images that carry no such data (GIF,
/// BMP, icons, SVG), are returned unchanged. Any other image, and one of those three that
/// fails to parse, is an error: it would go out with its metadata.
pub fn strip_metadata(mime: &str, bytes: &[u8]) -> Result<Vec<u8>, String> {
    use img_parts::jpeg::{Jpeg, markers};
    use img_parts::{Bytes, ImageEXIF};
    let input = Bytes::copy_from_slice(bytes);
    let out = match mime {
        "image/jpeg" => Jpeg::from_bytes(input).ok().map(|mut j| {
            // APP1: EXIF and XMP; APP13: IPTC (Photoshop); COM: comments. ICC (APP2) stays.
            for m in [markers::APP1, markers::APP13, markers::COM] {
                j.remove_segments_by_marker(m);
            }
            j.encoder().bytes()
        }),
        "image/png" => img_parts::png::Png::from_bytes(input).ok().map(|mut p| {
            for kind in [*b"eXIf", *b"tEXt", *b"zTXt", *b"iTXt"] {
                p.remove_chunks_by_type(kind);
            }
            p.encoder().bytes()
        }),
        "image/webp" => img_parts::webp::WebP::from_bytes(input).ok().map(|mut w| {
            w.set_exif(None);
            w.remove_chunks_by_id(*b"XMP ");
            w.encoder().bytes()
        }),
        "image/gif" | "image/bmp" | "image/x-icon" | "image/vnd.microsoft.icon" | "image/svg+xml" => return Ok(bytes.to_vec()),
        m if !m.starts_with("image/") => return Ok(bytes.to_vec()),
        m => {
            let kind = m.trim_start_matches("image/").trim_start_matches("x-").to_ascii_uppercase();
            return Err(format!(
                "Blether cannot remove location and camera data from {kind} images. To send this one as it is, \
                 turn off “Remove location and camera data” in Settings."
            ));
        }
    };
    out.map(|b| b.to_vec()).ok_or_else(|| "This image could not be read, so its location and camera data could not be removed.".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file is uploaded once however often Upload is pressed, and Cancel ends an upload
    /// under way (here to a server that never answers); the file waits again after.
    #[tokio::test]
    async fn an_upload_is_started_once_and_cancel_ends_it() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let (accepted_tx, mut accepted) = tokio::sync::mpsc::channel(1);
        tokio::spawn(async move {
            let mut held = Vec::new();
            while let Ok((s, _)) = listener.accept().await {
                held.push(s);
                let _ = accepted_tx.send(()).await;
            }
        });
        let dir = tempfile::tempdir().unwrap();
        let uploads = Arc::new(Uploads::new(dir.path().join("uploads.json")));
        let cache = Arc::new(MediaCache::new(1 << 20));
        let prefs = Prefs { upload_up1_server: format!("http://{addr}/"), upload_history: false, ..Prefs::default() };
        let id = uploads.prepare(&cache, "a.txt", Some("text/plain"), b"hello".to_vec()).unwrap().id;

        let first = {
            let (uploads, cache, prefs, id) = (uploads.clone(), cache.clone(), prefs.clone(), id.clone());
            tokio::spawn(async move { uploads.start(&cache, &id, &prefs).await })
        };
        accepted.recv().await.unwrap();
        assert_eq!(uploads.start(&cache, &id, &prefs).await.unwrap_err(), "this file is being uploaded already");
        uploads.cancel(&cache, &id);
        let ended = tokio::time::timeout(Duration::from_secs(5), first).await.expect("ended at once").unwrap();
        assert_eq!(ended.unwrap_err(), "the upload was cancelled");
        assert!(uploads.start(&cache, &id, &prefs).await.unwrap_err().contains("no longer waiting"));
    }

    /// Delete keys are not written over: an `uploads.json` that cannot be read is kept aside.
    #[test]
    fn an_unreadable_upload_history_is_moved_aside() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("uploads.json");
        std::fs::write(&path, b"{ not json").unwrap();
        let history = History { path: path.clone(), lock: Mutex::new(()) };
        assert!(history.all().is_empty());
        assert!(!path.exists());
        let aside: Vec<_> = std::fs::read_dir(dir.path()).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        assert!(aside.len() == 1 && aside[0].starts_with("uploads.json.bad-"), "{aside:?}");
        assert_eq!(std::fs::read(dir.path().join(&aside[0])).unwrap(), b"{ not json");
    }

    #[test]
    fn files_waiting_too_long_or_too_many_are_let_go_oldest_first() {
        let start = Instant::now();
        let file = |secs: u64, len: usize| Pending {
            name: "f".into(),
            mime: "x/y".into(),
            bytes: Arc::new(vec![0; len]),
            added: start + Duration::from_secs(secs),
            uploading: None,
        };
        let mut pending: HashMap<String, Pending> = (0..10).map(|i| (format!("f{i}"), file(i, 10))).collect();
        let now = start + Duration::from_secs(60);
        // Ten waiting: the oldest goes for an eleventh.
        assert_eq!(let_go(&mut pending, 10, now), ["f0"]);
        assert_eq!(pending.len(), 9);
        // Too many bytes: the oldest go until it fits.
        assert_eq!(let_go(&mut pending, PENDING_BYTES - 50, now), ["f1", "f2", "f3", "f4"]);
        // Past the time kept, whatever the room.
        let later = start + PENDING_KEPT + Duration::from_secs(7);
        let mut gone = let_go(&mut pending, 0, later);
        gone.sort();
        assert_eq!(gone, ["f5", "f6"]);
        assert_eq!(pending.len(), 3);
    }

    #[test]
    fn names() {
        assert_eq!(display_name("/home/me/Pictures/cat.JPG"), "cat.JPG");
        assert_eq!(display_name("a\u{7}b\nc.png"), "abc.png");
        assert_eq!(display_name(""), "file");
        assert_eq!(upload_name("holiday at home.JPG", "image/jpeg", true), "upload.jpg");
        assert_eq!(upload_name("notes.md", "application/octet-stream", true), "upload.md");
        assert_eq!(upload_name("noext", "application/octet-stream", true), "upload");
        assert_eq!(upload_name("holiday.png", "image/png", false), "holiday.png");
        // Pasted text (G14).
        assert_eq!(upload_name("paste.txt", "text/plain; charset=utf-8", true), "upload.txt");
        assert_eq!(upload_name("paste.txt", "text/plain; charset=utf-8", false), "paste.txt");
    }

    /// A minimal TIFF/EXIF block with a GPS IFD (latitude reference "N").
    fn exif_with_gps() -> Vec<u8> {
        let mut t = b"II*\0".to_vec();
        t.extend(8u32.to_le_bytes()); // IFD0 at 8
        t.extend(1u16.to_le_bytes()); // one entry: GPSInfo → IFD at 26
        t.extend(0x8825u16.to_le_bytes());
        t.extend(4u16.to_le_bytes());
        t.extend(1u32.to_le_bytes());
        t.extend(26u32.to_le_bytes());
        t.extend(0u32.to_le_bytes()); // no next IFD
        t.extend(1u16.to_le_bytes()); // GPS IFD: GPSLatitudeRef = "N"
        t.extend(1u16.to_le_bytes());
        t.extend(2u16.to_le_bytes());
        t.extend(2u32.to_le_bytes());
        t.extend(*b"N\0\0\0");
        t.extend(0u32.to_le_bytes());
        t
    }

    #[test]
    fn jpeg_location_is_removed_without_touching_the_image() {
        let magick = ["magick", "convert"].into_iter().find(|c| std::process::Command::new(c).arg("-version").output().is_ok());
        if !weechat_testkit::require("ImageMagick (magick or convert)", magick.is_some()) {
            return;
        }
        let magick = magick.unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.jpg");
        let ok =
            std::process::Command::new(magick).args(["-size", "64x48", "gradient:red-blue", "-strip", "-quality", "80"]).arg(&path).status().unwrap();
        assert!(ok.success());
        let original = std::fs::read(&path).unwrap();
        let mut jpeg = img_parts::jpeg::Jpeg::from_bytes(original.clone().into()).unwrap();
        img_parts::ImageEXIF::set_exif(&mut jpeg, Some(exif_with_gps().into()));
        let with_gps = jpeg.encoder().bytes().to_vec();
        assert!(with_gps.windows(6).any(|w| w == b"Exif\0\0"), "test image has EXIF");

        let stripped = strip_metadata("image/jpeg", &with_gps).unwrap();
        assert!(!stripped.windows(4).any(|w| w == b"Exif"), "EXIF removed");
        assert_eq!(stripped, original, "everything else byte-identical");
        // Not an image: unchanged.
        assert_eq!(strip_metadata("text/plain", &with_gps).unwrap(), with_gps);
    }

    /// An image whose metadata cannot be removed is not sent with it.
    #[test]
    fn metadata_that_cannot_be_removed_is_an_error() {
        assert!(strip_metadata("image/jpeg", b"not a jpeg").unwrap_err().contains("could not be read"));
        assert!(strip_metadata("image/heic", b"....ftypheic").unwrap_err().contains("HEIC images"));
        assert!(strip_metadata("image/x-canon-cr2", b"II*").unwrap_err().contains("CANON-CR2"));
        assert_eq!(strip_metadata("image/gif", b"GIF89a").unwrap(), b"GIF89a");
        assert_eq!(strip_metadata("application/pdf", b"%PDF").unwrap(), b"%PDF");
    }

    #[test]
    fn png_text_chunks_are_removed() {
        let Some(magick) = ["magick", "convert"].into_iter().find(|c| std::process::Command::new(c).arg("-version").output().is_ok()) else {
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.png");
        std::process::Command::new(magick).args(["-size", "8x8", "xc:green", "-set", "comment", "taken at 51.5N 0.1W"]).arg(&path).status().unwrap();
        let png = std::fs::read(&path).unwrap();
        assert!(png.windows(4).any(|w| w == b"tEXt"), "magick wrote a text chunk");
        let stripped = strip_metadata("image/png", &png).unwrap();
        assert!(!stripped.windows(4).any(|w| w == b"tEXt") && !stripped.windows(4).any(|w| w == b"iTXt"));
        assert!(stripped.windows(4).any(|w| w == b"IDAT"));
    }

    #[test]
    fn history_is_private_and_expires() {
        let dir = tempfile::tempdir().unwrap();
        let u = Uploads::new(dir.path().join("uploads.json"));
        let rec = |ident: &str, time: u64| Record {
            ident: ident.into(),
            delkey: "k".into(),
            server: "https://x/".into(),
            name: "n".into(),
            link: "https://x/#s".into(),
            time,
        };
        let old = crate::util::now_ms() as u64 - KEEP.as_millis() as u64 - 1000;
        u.history.write(&[rec("old", old), rec("new", crate::util::now_ms() as u64)]).unwrap();
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(dir.path().join("uploads.json")).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        assert_eq!(u.history().iter().map(|r| r.ident.as_str()).collect::<Vec<_>>(), ["new"]);
        let shares = u.shares();
        assert_eq!(shares[0].delete_link.as_deref(), Some("https://x/del?delkey=k&ident=new"));
        assert_eq!(shares[0].expires, shares[0].record.time + KEEP.as_millis() as u64);
        let json = serde_json::to_value(&shares[0]).unwrap();
        assert_eq!((json["ident"].as_str(), json["link"].as_str()), (Some("new"), Some("https://x/#s")), "the record's fields, flattened");
        u.forget_all();
        assert!(!dir.path().join("uploads.json").exists());
    }

    #[test]
    fn uploads_remembered_at_once_are_all_kept() {
        let dir = tempfile::tempdir().unwrap();
        let u = std::sync::Arc::new(Uploads::new(dir.path().join("uploads.json")));
        let now = crate::util::now_ms() as u64;
        let threads: Vec<_> = (0..16)
            .map(|i| {
                let u = u.clone();
                std::thread::spawn(move || {
                    let record = Record {
                        ident: format!("u{i}"),
                        delkey: "k".into(),
                        server: "https://x/".into(),
                        name: "n".into(),
                        link: "https://x/#s".into(),
                        time: now + i,
                    };
                    u.history.add(record).unwrap();
                })
            })
            .collect();
        for t in threads {
            t.join().unwrap();
        }
        assert_eq!(u.history().len(), 16);
    }
}
