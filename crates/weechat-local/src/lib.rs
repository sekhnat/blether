//! Linux integration that is not UI:
//!
//! * [`headless`] — provision and run a dedicated `weechat-headless` as a systemd user
//!   service, exposing the relay api on a UNIX socket.
//! * [`ssh`] — forward a remote relay (UNIX socket or TCP port) to a local UNIX socket
//!   with the system `ssh` client, so `~/.ssh/config`, agents and ProxyJump just work.

pub mod headless;
pub mod ssh;

use std::path::PathBuf;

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

/// `$XDG_DATA_HOME` or `~/.local/share`.
pub fn data_home() -> PathBuf {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| home().join(".local/share"))
}

/// `$XDG_CONFIG_HOME` or `~/.config`.
pub fn config_home() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| home().join(".config"))
}

/// `$XDG_RUNTIME_DIR`, falling back to a private directory under `/tmp`.
pub fn runtime_dir() -> PathBuf {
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
