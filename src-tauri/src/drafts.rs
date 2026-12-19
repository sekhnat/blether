//! Unsent text and sent lines per buffer, kept across restarts (spec ergonomics-and-history
//! G8): `drafts.json` in Blether's data directory, private to the user (0600, directory 0700).
//!
//! Per profile id, by buffer full name (stable across WeeChat restarts, unlike buffer ids).

use std::collections::BTreeMap;
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use parking_lot::Mutex;

use serde::{Deserialize, Serialize};

/// Sent lines kept per buffer.
pub const HISTORY_MAX: usize = 200;

/// What is kept for one buffer.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Entry {
    /// Text typed and not sent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub draft: Option<String>,
    /// Lines sent, oldest first.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub history: Vec<String>,
}

impl Entry {
    fn is_empty(&self) -> bool {
        self.draft.as_deref().is_none_or(|d| d.trim().is_empty()) && self.history.is_empty()
    }
}

/// Buffer full name → entry.
pub type ProfileDrafts = BTreeMap<String, Entry>;

/// `$XDG_DATA_HOME/blether/drafts.json`.
pub fn path() -> PathBuf {
    weechat_local::data_home().join("blether").join("drafts.json")
}

/// The file's contents in memory; every change is written at once.
pub struct Drafts {
    path: PathBuf,
    all: Mutex<BTreeMap<String, ProfileDrafts>>,
    /// Held while the file is written, so that a reader never waits for the disk.
    writing: Mutex<()>,
}

impl Drafts {
    /// Read the file (a missing or unreadable one counts as empty).
    pub fn load(path: PathBuf) -> Drafts {
        let all = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Drafts { path, all: Mutex::new(all), writing: Mutex::new(()) }
    }

    pub fn get(&self, profile_id: &str) -> ProfileDrafts {
        self.all.lock().get(profile_id).cloned().unwrap_or_default()
    }

    /// Replace a profile's entries (empty ones are dropped, histories cut to [`HISTORY_MAX`])
    /// and write the file.
    pub fn set(&self, profile_id: &str, entries: ProfileDrafts) -> io::Result<()> {
        // Taken first and held to the end: two changes at once land in the order they were
        // made, while `all` is held only to change and copy it.
        let _writing = self.writing.lock();
        let entries: ProfileDrafts = entries
            .into_iter()
            .map(|(name, mut e)| {
                if e.draft.as_deref().is_some_and(|d| d.trim().is_empty()) {
                    e.draft = None;
                }
                let extra = e.history.len().saturating_sub(HISTORY_MAX);
                e.history.drain(..extra);
                (name, e)
            })
            .filter(|(_, e)| !e.is_empty())
            .collect();
        let bytes = {
            let mut all = self.all.lock();
            if entries.is_empty() {
                all.remove(profile_id);
            } else {
                all.insert(profile_id.to_owned(), entries);
            }
            serde_json::to_vec_pretty(&*all)?
        };
        write_private(&self.path, &bytes)
    }

    /// Forget everything and remove the file.
    pub fn delete(&self) -> io::Result<()> {
        let _writing = self.writing.lock();
        self.all.lock().clear();
        match std::fs::remove_file(&self.path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }
}

/// Write a file only the user can read (0600, its directory 0700), atomically: to a temporary
/// file of its own beside it, renamed over it. Two writes at once never share a temporary
/// file; one that fails leaves none behind.
pub fn write_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
    }
    let tmp = temp_path(path);
    let written = (|| {
        // A new file, never one already there (or a link someone put in its place).
        let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        std::fs::rename(&tmp, path)
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    written
}

/// `.<name>.<pid>.<n>.tmp` beside `path`: its own for each write.
fn temp_path(path: &Path) -> PathBuf {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    path.with_file_name(format!(".{name}.{}.{n}.tmp", std::process::id()))
}

/// Make `dir` (and its missing parents) a directory only the user can open: created 0700, or
/// narrowed to 0700 if it exists open to others (`DirBuilder::mode` leaves an existing one as
/// it is). Only for Blether's own directories, never for one the user chose.
pub fn private_dir(dir: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
    let mut perms = std::fs::metadata(dir)?.permissions();
    if perms.mode() & 0o077 != 0 {
        perms.set_mode(perms.mode() & 0o700);
        std::fs::set_permissions(dir, perms)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    #[test]
    fn writes_at_once_each_land_whole_and_leave_no_temporary_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("f.json");
        let writers: Vec<_> = (0..16)
            .map(|i| {
                let path = path.clone();
                std::thread::spawn(move || {
                    for j in 0..20 {
                        write_private(&path, format!("[{i},{j},\"{}\"]", "x".repeat(i * 1000)).as_bytes()).unwrap();
                    }
                })
            })
            .collect();
        for w in writers {
            w.join().unwrap();
        }
        let last: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).expect("one write, whole");
        assert_eq!(last[1], 19);
        let names: Vec<_> = std::fs::read_dir(dir.path()).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(names, ["f.json"], "temporary files left behind");
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
    }

    fn entry(draft: Option<&str>, history: &[&str]) -> Entry {
        Entry { draft: draft.map(str::to_owned), history: history.iter().map(|s| (*s).to_owned()).collect() }
    }

    #[test]
    fn round_trip_private_and_pruned() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("blether/drafts.json");
        let d = Drafts::load(path.clone());
        assert!(d.get("p").is_empty());

        let mut e = ProfileDrafts::new();
        e.insert("irc.libera.#a".into(), entry(Some("half a thought"), &["hi"]));
        e.insert("irc.libera.#b".into(), entry(Some("   "), &[]));
        let long: Vec<String> = (0..250).map(|i| i.to_string()).collect();
        e.insert("irc.libera.#c".into(), Entry { draft: None, history: long });
        d.set("p", e).unwrap();

        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&path), 0o600);
        assert_eq!(mode(path.parent().unwrap()), 0o700);

        let again = Drafts::load(path.clone()).get("p");
        assert_eq!(again.len(), 2, "the empty entry is dropped");
        assert_eq!(again["irc.libera.#a"], entry(Some("half a thought"), &["hi"]));
        let c = &again["irc.libera.#c"].history;
        assert_eq!((c.len(), c[0].as_str(), c[199].as_str()), (HISTORY_MAX, "50", "249"));

        // Emptying a profile removes it; deleting removes the file.
        d.set("p", ProfileDrafts::new()).unwrap();
        assert!(Drafts::load(path.clone()).get("p").is_empty());
        d.delete().unwrap();
        assert!(!path.exists());
        d.delete().unwrap();
    }

    #[test]
    fn private_dir_narrows_an_open_directory() {
        let root = tempfile::tempdir().unwrap();
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        let made = root.path().join("new/blether");
        private_dir(&made).unwrap();
        assert_eq!(mode(&made), 0o700);
        let open = root.path().join("open");
        std::fs::create_dir(&open).unwrap();
        std::fs::set_permissions(&open, std::fs::Permissions::from_mode(0o755)).unwrap();
        private_dir(&open).unwrap();
        assert_eq!(mode(&open), 0o700);
    }
}
