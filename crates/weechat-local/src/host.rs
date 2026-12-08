//! Programs that belong to the host system: `ssh`, `weechat-headless`, `systemctl`, sound players.
//!
//! Outside Flatpak these are started directly. Inside the Flatpak sandbox they are not
//! installed, so they are started on the host with `flatpak-spawn --host` (the manifest grants
//! `--talk-name=org.freedesktop.Flatpak`). `--watch-bus` makes the host process end if
//! Blether goes away without stopping it.
//!
//! `flatpak-spawn` passes catchable signals on to the host process, but cannot pass on
//! SIGKILL, so children started here are stopped with [`stop`] / [`start_stop`] (SIGTERM inside
//! Flatpak) and must not use `kill_on_drop` there ([`kill_on_drop`]).
//!
//! Paths given to host programs must exist on both sides: see [`crate::host_data_home`],
//! [`crate::host_config_home`] and [`crate::runtime_dir`].

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::Stdio;

/// Is this process running inside a Flatpak sandbox?
pub fn in_flatpak() -> bool {
    Path::new("/.flatpak-info").is_file()
}

/// The program to start and the arguments that go before the program's own.
pub fn argv(flatpak: bool, program: &OsStr) -> (OsString, Vec<OsString>) {
    if flatpak {
        ("flatpak-spawn".into(), vec!["--host".into(), "--watch-bus".into(), program.to_owned()])
    } else {
        (program.to_owned(), Vec::new())
    }
}

/// A [`tokio::process::Command`] for `program` on the host.
pub fn command(program: impl AsRef<OsStr>) -> tokio::process::Command {
    let (exe, pre) = argv(in_flatpak(), program.as_ref());
    let mut cmd = tokio::process::Command::new(exe);
    cmd.args(pre);
    cmd
}

/// A [`std::process::Command`] for `program` on the host.
pub fn std_command(program: impl AsRef<OsStr>) -> std::process::Command {
    let (exe, pre) = argv(in_flatpak(), program.as_ref());
    let mut cmd = std::process::Command::new(exe);
    cmd.args(pre);
    cmd
}

/// Whether to kill a host child when its handle is dropped: only outside Flatpak (see the
/// module docs); inside, `--watch-bus` and [`start_stop`] do it.
pub fn kill_on_drop() -> bool {
    !in_flatpak()
}

/// Ask a child started with [`command`] to stop, without waiting.
pub fn start_stop(child: &mut tokio::process::Child) {
    if in_flatpak() {
        if let Some(pid) = child.id().and_then(|p| i32::try_from(p).ok()) {
            // SAFETY: kill(2) on our own child's pid, which has not been reaped (`id()` is
            // Some until then).
            unsafe {
                libc::kill(pid, libc::SIGTERM);
            }
        }
    } else {
        let _ = child.start_kill();
    }
}

/// Stop a child started with [`command`] and wait for it.
pub async fn stop(child: &mut tokio::process::Child) {
    start_stop(child);
    let _ = child.wait().await;
}

/// Path of an executable in the host's `PATH`.
pub async fn which(name: &str) -> Option<PathBuf> {
    if !in_flatpak() {
        return local_which(name);
    }
    let out = command("sh")
        .args(["-c", "command -v \"$1\"", "sh", name])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .await
        .ok()?;
    let path = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    (out.status.success() && path.starts_with('/')).then(|| PathBuf::from(path))
}

fn local_which(name: &str) -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?).map(|d| d.join(name)).find(|p| p.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outside_flatpak_programs_run_directly() {
        assert_eq!(argv(false, OsStr::new("ssh")), (OsString::from("ssh"), vec![]));
    }

    #[test]
    fn inside_flatpak_programs_run_on_the_host() {
        let (exe, pre) = argv(true, OsStr::new("/usr/bin/weechat-headless"));
        assert_eq!(exe, "flatpak-spawn");
        assert_eq!(pre, ["--host", "--watch-bus", "/usr/bin/weechat-headless"]);
    }

    #[tokio::test]
    async fn which_finds_programs() {
        if in_flatpak() {
            return;
        }
        assert!(which("sh").await.is_some_and(|p| p.is_absolute()));
        assert!(which("no-such-program-blether").await.is_none());
    }
}
