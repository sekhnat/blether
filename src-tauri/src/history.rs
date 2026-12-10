//! The local history file (G19): `history.db` in the data directory, opened the first time
//! a profile that keeps its history connects (so no file exists until one does), and
//! trimmed to the days set in Settings when opened and once a day.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use blether_store::Store;

/// `$XDG_DATA_HOME/blether/history.db`.
pub fn path() -> PathBuf {
    weechat_local::data_home().join("blether/history.db")
}

pub struct History {
    path: PathBuf,
    store: Mutex<Option<Arc<Store>>>,
}

impl History {
    pub fn new(path: PathBuf) -> History {
        History { path, store: Mutex::new(None) }
    }

    /// The store, opened (and created) if needed; old lines are trimmed when it opens.
    pub fn open(&self, days: u32) -> Option<Arc<Store>> {
        let mut slot = self.store.lock().unwrap();
        if slot.is_none() {
            match Store::open(&self.path) {
                Ok(store) => {
                    let store = Arc::new(store);
                    purge_in_background(store.clone(), days);
                    *slot = Some(store);
                }
                Err(e) => tracing::warn!("history: {e}"),
            }
        }
        slot.clone()
    }

    /// The store if it is open or its file exists (never creates it).
    pub fn existing(&self, days: u32) -> Option<Arc<Store>> {
        if self.store.lock().unwrap().is_none() && !self.path.exists() {
            return None;
        }
        self.open(days)
    }

    /// Trim the open store to `days` (nothing if it is not open).
    pub fn purge(&self, days: u32) {
        if let Some(store) = self.store.lock().unwrap().clone() {
            purge_in_background(store, days);
        }
    }
}

fn purge_in_background(store: Arc<Store>, days: u32) {
    std::thread::spawn(move || {
        if let Err(e) = store.purge(days, chrono::Utc::now()) {
            tracing::warn!("history: trimming failed: {e}");
        }
    });
}
