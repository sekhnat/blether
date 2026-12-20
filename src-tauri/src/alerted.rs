//! What Blether has already told about (A1): per profile, the date of the newest line a
//! connection to it has seen, in `alerted.json` in Blether's data directory. A sync off screen
//! notifies the lines after it, which arrived while Blether was disconnected.

use parking_lot::Mutex;
use std::collections::HashMap;
use std::path::PathBuf;

/// `$XDG_DATA_HOME/blether/alerted.json`.
pub fn path() -> PathBuf {
    weechat_local::data_home().join("blether").join("alerted.json")
}

pub struct Alerted {
    path: PathBuf,
    /// Profile id → milliseconds since the Unix epoch (WeeChat's clock).
    all: Mutex<HashMap<String, i64>>,
    /// Held while the file is written, so that writes land in order without holding `all`.
    writing: Mutex<()>,
}

impl Alerted {
    /// Read the file; a missing or unreadable one is empty.
    pub fn open(path: PathBuf) -> Alerted {
        let all = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Alerted { path, all: Mutex::new(all), writing: Mutex::new(()) }
    }

    pub fn get(&self, profile_id: &str) -> Option<i64> {
        self.all.lock().get(profile_id).copied()
    }

    /// Set a profile's date and write the file when it changed.
    #[cfg(test)]
    pub fn set(&self, profile_id: &str, date: i64) {
        if self.remember(profile_id, date) {
            self.write();
        }
    }

    /// Set a profile's date in memory. Returns whether it changed (and needs a [`Alerted::write`]).
    pub fn remember(&self, profile_id: &str, date: i64) -> bool {
        self.all.lock().insert(profile_id.to_owned(), date) != Some(date)
    }

    /// Write the dates as they are now; a blocking call (it syncs the file). Two writes at
    /// once land in order: each copies the dates once it is the one writing.
    pub fn write(&self) {
        let _writing = self.writing.lock();
        let bytes = serde_json::to_vec(&*self.all.lock()).unwrap_or_default();
        if let Err(e) = crate::drafts::write_private(&self.path, &bytes) {
            tracing::warn!("could not write {}: {e}", self.path.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kept_per_profile_across_opens() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("blether/alerted.json");
        let a = Alerted::open(path.clone());
        assert_eq!(a.get("home"), None);
        a.set("home", 1_000);
        a.set("work", 2_000);
        a.set("home", 3_000);
        let b = Alerted::open(path.clone());
        assert_eq!((b.get("home"), b.get("work"), b.get("other")), (Some(3_000), Some(2_000), None));

        std::fs::write(&path, b"not json").unwrap();
        assert_eq!(Alerted::open(path).get("home"), None);
    }
}
