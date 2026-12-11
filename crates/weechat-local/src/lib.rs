//! Linux integration that is not UI:
//!
//! * [`headless`] — provision and run a dedicated `weechat-headless` as a systemd user
//!   service, exposing the relay api on a UNIX socket.
//! * [`ssh`] — forward a remote relay (UNIX socket or TCP port) to a local UNIX socket
//!   with the system `ssh` client, so `~/.ssh/config`, agents and ProxyJump just work.

pub mod headless;
pub mod ssh;

use std::path::PathBuf;
use std::sync::OnceLock;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("{0} not found in PATH")]
    NotInstalled(&'static str),
    #[error("{0}")]
    Failed(String),
    #[error("timed out: {0}")]
    Timeout(String),
}

pub type Result<T> = std::result::Result<T, Error>;

/// Directories set by the app, replacing the XDG ones (Android, where apps have no
/// `$HOME` and get private directories from the system instead).
#[derive(Debug, Clone)]
pub struct Dirs {
    /// Replaces `$XDG_CONFIG_HOME`: `blether/` is created inside it.
    pub config: PathBuf,
    /// Replaces `$XDG_DATA_HOME`.
    pub data: PathBuf,
    /// Replaces `$XDG_RUNTIME_DIR` (sockets).
    pub runtime: PathBuf,
}

static DIRS: OnceLock<Dirs> = OnceLock::new();

/// Use these directories instead of the XDG ones, for the rest of the process. Call it before
/// anything reads a path; only the first call counts (returns false for later ones).
pub fn set_dirs(dirs: Dirs) -> bool {
    DIRS.set(dirs).is_ok()
}

/// `$XDG_DATA_HOME` or `~/.local/share` (or the directory given to [`set_dirs`]).
pub fn data_home() -> PathBuf {
    if let Some(d) = DIRS.get() {
        return d.data.clone();
    }
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| home().join(".local/share"))
}

/// `$XDG_CONFIG_HOME` or `~/.config` (or the directory given to [`set_dirs`]).
pub fn config_home() -> PathBuf {
    if let Some(d) = DIRS.get() {
        return d.config.clone();
    }
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| home().join(".config"))
}

/// `$XDG_RUNTIME_DIR`, falling back to a private directory under `/tmp` (or the directory
/// given to [`set_dirs`]).
pub fn runtime_dir() -> PathBuf {
    if let Some(d) = DIRS.get() {
        return d.runtime.clone();
    }
    std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join(format!("blether-{}", uid_hint())))
}

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/"))
}

fn uid_hint() -> String {
    std::env::var("UID").unwrap_or_else(|_| "user".into())
}
