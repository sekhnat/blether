//! Linux integration that is not UI:
//!
//! * [`headless`] — provision and run a dedicated `weechat-headless` as a systemd user
//!   service, exposing the relay api on a UNIX socket.
//! * [`ssh`] — forward a remote relay (UNIX socket or TCP port) to a local UNIX socket
//!   with the system `ssh` client, so `~/.ssh/config`, agents and ProxyJump just work.
//! * [`host`] — start those programs on the host, also from inside a Flatpak.

pub mod headless;
pub mod host;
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

/// The host's `$XDG_DATA_HOME`: [`data_home`], except inside Flatpak, where `XDG_DATA_HOME`
/// is the app's private directory and the host's value is in `HOST_XDG_DATA_HOME`.
/// For files that host programs use, such as the managed WeeChat's home.
pub fn host_data_home() -> PathBuf {
    if host::in_flatpak() { host_dir(std::env::var_os("HOST_XDG_DATA_HOME"), &home(), ".local/share") } else { data_home() }
}

/// The host's `$XDG_CONFIG_HOME` (see [`host_data_home`]). For systemd user units.
pub fn host_config_home() -> PathBuf {
    if host::in_flatpak() { host_dir(std::env::var_os("HOST_XDG_CONFIG_HOME"), &home(), ".config") } else { config_home() }
}

fn host_dir(var: Option<std::ffi::OsString>, home: &std::path::Path, default: &str) -> PathBuf {
    var.map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| home.join(default))
}

/// `$XDG_RUNTIME_DIR`, falling back to a private directory under `/tmp`. Inside Flatpak,
/// `$XDG_RUNTIME_DIR/app/<app id>`: the part of it that the host also sees, so that sockets
/// made by host programs (SSH tunnels) and files read by the desktop (tray icons) work.
pub fn runtime_dir() -> PathBuf {
    runtime_dir_from(
        std::env::var_os("XDG_RUNTIME_DIR"),
        host::in_flatpak().then(|| std::env::var_os("FLATPAK_ID")).flatten(),
    )
}

fn runtime_dir_from(xdg: Option<std::ffi::OsString>, flatpak_id: Option<std::ffi::OsString>) -> PathBuf {
    let base = xdg.map(PathBuf::from).unwrap_or_else(|| std::env::temp_dir().join(format!("blether-{}", uid_hint())));
    match flatpak_id {
        Some(id) if !id.is_empty() => base.join("app").join(id),
        _ => base,
    }
}

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/"))
}

fn uid_hint() -> String {
    std::env::var("UID").unwrap_or_else(|_| "user".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn host_dirs_follow_the_host_variables() {
        let home = Path::new("/home/u");
        assert_eq!(host_dir(None, home, ".local/share"), Path::new("/home/u/.local/share"));
        assert_eq!(host_dir(Some("/data".into()), home, ".local/share"), Path::new("/data"));
        assert_eq!(host_dir(Some("relative".into()), home, ".config"), Path::new("/home/u/.config"));
    }

    #[test]
    fn flatpak_runtime_dir_is_the_shared_app_directory() {
        assert_eq!(runtime_dir_from(Some("/run/user/1000".into()), None), Path::new("/run/user/1000"));
        assert_eq!(
            runtime_dir_from(Some("/run/user/1000".into()), Some("io.github.sekhnat.Blether".into())),
            Path::new("/run/user/1000/app/io.github.sekhnat.Blether")
        );
    }
}
