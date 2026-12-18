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

/// `$XDG_RUNTIME_DIR`, falling back to `blether-<uid>` under `/tmp` (or the directory given
/// to [`set_dirs`]). Make directories in it with [`private_dir`].
pub fn runtime_dir() -> PathBuf {
    if let Some(d) = DIRS.get() {
        return d.runtime.clone();
    }
    std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(fallback_runtime_dir)
}

/// The runtime directory without `$XDG_RUNTIME_DIR`: in the shared `/tmp`, so another user
/// may have made it first ([`private_dir`] refuses it then).
fn fallback_runtime_dir() -> PathBuf {
    std::env::temp_dir().join(format!("blether-{}", uid()))
}

/// Make `dir` (and its missing parents) a directory only this user can open, for sockets:
/// created 0700, or narrowed to 0700 if it exists open to others. Refused if it is a symbolic
/// link or belongs to another user. Under the `/tmp` fallback of [`runtime_dir`], that
/// directory is checked the same way, as whoever owns it could replace what is inside.
pub fn private_dir(dir: &std::path::Path) -> std::io::Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
    let base = fallback_runtime_dir();
    if DIRS.get().is_none() && std::env::var_os("XDG_RUNTIME_DIR").is_none() && dir.starts_with(&base) && dir != base {
        make_private(&base)?;
    }
    make_private(dir)
}

fn make_private(dir: &std::path::Path) -> std::io::Result<()> {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let meta = std::fs::symlink_metadata(dir)?;
    if !meta.is_dir() {
        return Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied, format!("{} is not a directory", dir.display())));
    }
    if meta.uid() != uid() {
        return Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied, format!("{} belongs to another user", dir.display())));
    }
    if meta.mode() & 0o077 != 0 {
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/"))
}

/// This process's user id: the owner of `/proc/self` (`$UID` is a shell variable, rarely
/// exported).
fn uid() -> u32 {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata("/proc/self").map(|m| m.uid()).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{MetadataExt, PermissionsExt};

    #[test]
    fn the_uid_is_this_process_s() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(uid(), std::fs::metadata(dir.path()).unwrap().uid());
        assert!(fallback_runtime_dir().ends_with(format!("blether-{}", uid())));
    }

    #[test]
    fn private_dirs_are_made_or_narrowed_to_0700() {
        let tmp = tempfile::tempdir().unwrap();
        let mode = |p: &std::path::Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        let made = tmp.path().join("a/b");
        private_dir(&made).unwrap();
        assert_eq!(mode(&made), 0o700);
        let open = tmp.path().join("open");
        std::fs::create_dir(&open).unwrap();
        std::fs::set_permissions(&open, std::fs::Permissions::from_mode(0o755)).unwrap();
        private_dir(&open).unwrap();
        assert_eq!(mode(&open), 0o700);
    }

    #[test]
    fn a_link_or_a_file_is_refused() {
        let tmp = tempfile::tempdir().unwrap();
        let target = tmp.path().join("elsewhere");
        std::fs::create_dir(&target).unwrap();
        let link = tmp.path().join("link");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        assert_eq!(private_dir(&link).unwrap_err().kind(), std::io::ErrorKind::PermissionDenied);
        let file = tmp.path().join("file");
        std::fs::write(&file, "").unwrap();
        assert!(private_dir(&file).is_err());
    }

    #[test]
    fn a_directory_of_another_user_is_refused() {
        // `/` belongs to root: only meaningful when the tests do not run as root.
        if uid() != 0 {
            let e = make_private(std::path::Path::new("/")).unwrap_err();
            assert!(e.to_string().contains("another user"), "{e}");
        }
    }
}
