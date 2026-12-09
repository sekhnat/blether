//! Self-update, for the two ways of installing Blether that can replace themselves: the
//! AppImage, and the per-user install made by `scripts/install.sh` (a `.blether-install` file
//! beside the program). Packages (.deb, rpm) are left to the package manager.
//!
//! Soon after start, then every six hours (and soon after the channel or the toggle changes),
//! the channel's `latest.json` is fetched:
//! - Releases: the latest GitHub release.
//! - Main: the `latest-main` prerelease, rebuilt from every push to main, versioned
//!   `<next patch>-main.<n>` so semver orders it between the releases.
//!
//! A newer version is downloaded and checked against the public key in `tauri.conf.json`
//! (`plugins.updater`). The AppImage is replaced by the updater plugin; a script install
//! unpacks the `blether-x86_64.tar.gz` (key `linux-x86_64-tarball` in `latest.json`) and runs
//! the `install.sh` inside it, which installs that copy as the original install did. Either
//! takes effect on the next start; the window offers to restart now.
//!
//! Turned off by Settings → About → Update automatically, or `BLETHER_NO_UPDATE=1`.
//! `BLETHER_UPDATE_URL` replaces the channel's `latest.json` (tests; `{channel}` in it becomes
//! `releases` or `main`); the signature is still checked against the built-in key.

use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, Url};
use tauri_plugin_updater::UpdaterExt;

/// Emitted with the installed version once an update is installed.
pub const EVENT: &str = "update-installed";
const FIRST_CHECK: Duration = Duration::from_secs(20);
const EVERY: Duration = Duration::from_secs(6 * 60 * 60);
/// After the channel or the toggle changed: a short wait, so a quick back-and-forth checks once.
const NUDGED: Duration = Duration::from_secs(3);
const RELEASES_URL: &str = "https://github.com/sekhnat/blether/releases/latest/download/latest.json";
const MAIN_URL: &str = "https://github.com/sekhnat/blether/releases/download/latest-main/latest.json";
/// The `latest.json` entry for the tarball that script installs update from.
const TARBALL_TARGET: &str = "linux-x86_64-tarball";
/// Written by scripts/install.sh beside the program: `prefix=` and `channel=` lines.
const MARKER: &str = ".blether-install";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Channel {
    Releases,
    Main,
}

impl Channel {
    fn parse(s: &str) -> Option<Channel> {
        match s.trim() {
            "releases" => Some(Channel::Releases),
            "main" => Some(Channel::Main),
            _ => None,
        }
    }

    fn url(self) -> &'static str {
        match self {
            Channel::Releases => RELEASES_URL,
            Channel::Main => MAIN_URL,
        }
    }
}

/// How this Blether was installed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    AppImage(PathBuf),
    /// By scripts/install.sh: `binary` is `<prefix>/lib/blether/blether`.
    Script { prefix: PathBuf, binary: PathBuf, channel: Option<Channel> },
    /// From a package (a program under /usr), updated by the package manager.
    Package,
    /// Anything else, e.g. `cargo run`.
    Dev,
}

impl Kind {
    pub fn detect() -> Kind {
        if let Some(path) = appimage() {
            return Kind::AppImage(path);
        }
        match std::env::current_exe() {
            Ok(exe) => Kind::of_program(&exe),
            Err(_) => Kind::Dev,
        }
    }

    /// The kind of an install from its program's path, as `current_exe` gives it: after the
    /// file was replaced by an update, Linux appends " (deleted)".
    fn of_program(exe: &Path) -> Kind {
        let exe = match exe.to_str().and_then(|s| s.strip_suffix(" (deleted)")) {
            Some(s) => PathBuf::from(s),
            None => exe.to_path_buf(),
        };
        if let Some(dir) = exe.parent()
            && let Ok(marker) = std::fs::read_to_string(dir.join(MARKER))
        {
            let value = |key: &str| marker.lines().find_map(|l| l.strip_prefix(key)).map(str::to_owned);
            let prefix = value("prefix=").map(PathBuf::from).unwrap_or_else(|| dir.join("../.."));
            return Kind::Script { prefix, binary: dir.join("blether"), channel: value("channel=").as_deref().and_then(Channel::parse) };
        }
        if exe.starts_with("/usr") || exe.starts_with("/opt") { Kind::Package } else { Kind::Dev }
    }

    fn supported(&self) -> bool {
        matches!(self, Kind::AppImage(_) | Kind::Script { .. })
    }

    /// The file to start after an update (never `current_exe`, which is the replaced file).
    fn program(&self) -> Option<&Path> {
        match self {
            Kind::AppImage(path) => Some(path),
            Kind::Script { binary, .. } => Some(binary),
            _ => None,
        }
    }

    fn name(&self) -> &'static str {
        match self {
            Kind::AppImage(_) => "appimage",
            Kind::Script { .. } => "script",
            Kind::Package => "package",
            Kind::Dev => "dev",
        }
    }
}

pub struct Updates {
    kind: Kind,
    /// The version installed while this one runs.
    installed: Mutex<Option<String>>,
    /// One check or install at a time (the background loop and "Check now").
    busy: tokio::sync::Mutex<()>,
    /// Wakes the background loop for a check soon.
    nudge: tokio::sync::Notify,
}

impl Default for Updates {
    fn default() -> Self {
        Updates { kind: Kind::detect(), installed: Mutex::default(), busy: tokio::sync::Mutex::new(()), nudge: tokio::sync::Notify::new() }
    }
}

#[derive(Serialize)]
pub struct Status {
    /// This install updates itself (AppImage or install script).
    pub supported: bool,
    /// `appimage`, `script`, `package` or `dev`.
    pub kind: &'static str,
    /// Where a script install is (its prefix), or the AppImage file.
    pub location: Option<String>,
    pub version: String,
    /// The channel followed: the preference, else the one chosen at install, else releases.
    pub channel: Channel,
    /// A newer version is installed and waits for a restart.
    pub installed: Option<String>,
}

impl Updates {
    /// The channel to follow, from the `update_channel` preference (unknown values: releases).
    pub fn channel(&self, pref: Option<&str>) -> Channel {
        match pref {
            Some(p) => Channel::parse(p).unwrap_or(Channel::Releases),
            None => match &self.kind {
                Kind::Script { channel: Some(c), .. } => *c,
                _ => Channel::Releases,
            },
        }
    }

    pub fn status(&self, app: &AppHandle, pref: Option<&str>) -> Status {
        let location = match &self.kind {
            Kind::AppImage(path) => Some(path.display().to_string()),
            Kind::Script { prefix, .. } => Some(prefix.display().to_string()),
            _ => None,
        };
        Status {
            supported: self.kind.supported(),
            kind: self.kind.name(),
            location,
            version: app.package_info().version.to_string(),
            channel: self.channel(pref),
            installed: self.installed.lock().unwrap().clone(),
        }
    }

    /// Checks the channel now and installs a newer version: `Some(version)` once installed
    /// (also when one was installed earlier and waits for a restart), `None` when up to date.
    pub async fn check(&self, app: &AppHandle, channel: Channel) -> Result<Option<String>, String> {
        if !self.kind.supported() {
            return Err("this Blether is updated by the package manager".into());
        }
        let _one = self.busy.lock().await;
        if let Some(v) = self.installed.lock().unwrap().clone() {
            return Ok(Some(v));
        }
        let url = match std::env::var("BLETHER_UPDATE_URL").ok().filter(|u| !u.is_empty()) {
            Some(url) => url.replace("{channel}", if channel == Channel::Main { "main" } else { "releases" }),
            None => channel.url().into(),
        };
        let url = Url::parse(&url).map_err(|e| format!("bad update URL {url}: {e}"))?;
        let mut builder = app.updater_builder().endpoints(vec![url]).map_err(|e| e.to_string())?;
        if matches!(self.kind, Kind::Script { .. }) {
            builder = builder.target(TARBALL_TARGET);
        }
        let update = match builder.build().map_err(|e| e.to_string())?.check().await {
            Ok(Some(update)) => update,
            Ok(None) => return Ok(None),
            // A release made before script installs existed has no tarball: nothing to install.
            Err(tauri_plugin_updater::Error::TargetNotFound(_)) => return Ok(None),
            Err(e) => return Err(e.to_string()),
        };
        tracing::info!("downloading update {} (running {}, {channel:?})", update.version, update.current_version);
        match &self.kind {
            Kind::AppImage(_) => update.download_and_install(|_, _| {}, || {}).await.map_err(|e| e.to_string())?,
            Kind::Script { prefix, .. } => {
                // Checked against the public key before it is returned.
                let bytes = update.download(|_, _| {}, || {}).await.map_err(|e| e.to_string())?;
                let prefix = prefix.clone();
                tauri::async_runtime::spawn_blocking(move || install_tarball(&bytes, &prefix))
                    .await
                    .map_err(|e| e.to_string())??;
            }
            Kind::Package | Kind::Dev => unreachable!("checked above"),
        }
        tracing::info!("update {} installed; it starts with the next launch", update.version);
        *self.installed.lock().unwrap() = Some(update.version.clone());
        let _ = app.emit(EVENT, update.version.clone());
        Ok(Some(update.version))
    }
}

/// The AppImage this process runs from.
pub fn appimage() -> Option<PathBuf> {
    std::env::var_os("APPIMAGE").map(PathBuf::from).filter(|p| p.is_file())
}

/// Wakes the background loop for a check soon (the channel or the toggle changed).
pub fn nudge(app: &AppHandle) {
    app.state::<Updates>().nudge.notify_one();
}

/// Checks now and then in the background, while `prefs` (whether to update, and the
/// `update_channel` preference) says so. `prefs` only copies the values out of the settings.
pub fn start(app: AppHandle, prefs: fn(&AppHandle) -> (bool, Option<String>)) {
    if !app.state::<Updates>().kind.supported() || std::env::var_os("BLETHER_NO_UPDATE").is_some_and(|v| !v.is_empty()) {
        return;
    }
    tauri::async_runtime::spawn(async move {
        let updates = app.state::<Updates>();
        // After start-up and the first connection.
        tokio::time::sleep(FIRST_CHECK).await;
        loop {
            let (enabled, pref) = prefs(&app);
            if enabled && updates.installed.lock().unwrap().is_none() {
                match updates.check(&app, updates.channel(pref.as_deref())).await {
                    Ok(Some(_)) => {}
                    Ok(None) => tracing::debug!("no update"),
                    Err(e) => tracing::warn!("update check failed: {e}"),
                }
            }
            tokio::select! {
                _ = tokio::time::sleep(EVERY) => {}
                _ = updates.nudge.notified() => tokio::time::sleep(NUDGED).await,
            }
        }
    });
}

/// Installs a downloaded (and verified) `blether-x86_64.tar.gz` over the script install in
/// `prefix`: unpacked into `<prefix>/lib/blether/.update`, then installed by its own install.sh.
fn install_tarball(bytes: &[u8], prefix: &Path) -> Result<(), String> {
    let stage = prefix.join("lib/blether/.update");
    let _ = std::fs::remove_dir_all(&stage);
    std::fs::create_dir_all(&stage).map_err(|e| format!("cannot create {}: {e}", stage.display()))?;
    let result = unpack(bytes, &stage).and_then(|()| {
        let dir = stage.join("blether");
        let out = std::process::Command::new("sh")
            .arg(dir.join("install.sh"))
            .arg("--from-dir")
            .arg(&dir)
            .arg("--prefix")
            .arg(prefix)
            .arg("--quiet")
            .stdin(std::process::Stdio::null())
            .output()
            .map_err(|e| format!("cannot run install.sh: {e}"))?;
        if out.status.success() {
            Ok(())
        } else {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_owned();
            Err(if err.is_empty() { format!("install.sh failed ({})", out.status) } else { err })
        }
    });
    let _ = std::fs::remove_dir_all(&stage);
    result
}

/// Unpacks the tarball into `dir`; every entry must lie under `blether/`.
fn unpack(bytes: &[u8], dir: &Path) -> Result<(), String> {
    let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(bytes));
    for entry in archive.entries().map_err(|e| format!("not a Blether archive: {e}"))? {
        let mut entry = entry.map_err(|e| format!("damaged archive: {e}"))?;
        let path = entry.path().map_err(|e| e.to_string())?.into_owned();
        let mut parts = path.components();
        let inside = parts.next() == Some(Component::Normal("blether".as_ref())) && parts.all(|c| matches!(c, Component::Normal(_)));
        if !inside {
            return Err(format!("unexpected path in the archive: {}", path.display()));
        }
        entry.unpack_in(dir).map_err(|e| format!("cannot unpack {}: {e}", path.display()))?;
    }
    if !dir.join("blether/install.sh").is_file() || !dir.join("blether/blether").is_file() {
        return Err("the archive holds no Blether".into());
    }
    Ok(())
}

/// Starts the updated Blether once this process has exited, then exits. Waiting matters:
/// until then this process holds the single-instance name, and a new one started earlier
/// would hand over to it and quit.
pub fn restart(app: &AppHandle) -> Result<(), String> {
    let path = app.state::<Updates>().kind.program().ok_or("this Blether does not update itself")?.to_path_buf();
    std::process::Command::new("sh")
        .args(["-c", r#"while kill -0 "$1" 2>/dev/null; do sleep 0.2; done; exec "$0""#])
        .arg(&path)
        .arg(std::process::id().to_string())
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| format!("cannot start {}: {e}", path.display()))?;
    app.exit(0);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn script_install(channel: &str) -> (tempfile::TempDir, PathBuf) {
        let prefix = tempfile::tempdir().unwrap();
        let lib = prefix.path().join("lib/blether");
        std::fs::create_dir_all(&lib).unwrap();
        std::fs::write(lib.join(MARKER), format!("prefix={}\nchannel={channel}\n", prefix.path().display())).unwrap();
        (prefix, lib.join("blether"))
    }

    #[test]
    fn a_script_install_is_found_by_its_marker() {
        let (prefix, binary) = script_install("main");
        let want = Kind::Script { prefix: prefix.path().to_path_buf(), binary: binary.clone(), channel: Some(Channel::Main) };
        assert_eq!(Kind::of_program(&binary), want);
        // After an update replaced the running file.
        assert_eq!(Kind::of_program(Path::new(&format!("{} (deleted)", binary.display()))), want);
        assert_eq!(Kind::of_program(Path::new("/usr/bin/blether")), Kind::Package);
        assert_eq!(Kind::of_program(Path::new("/home/me/src/blether/target/release/blether")), Kind::Dev);
    }

    #[test]
    fn the_channel_comes_from_the_preference_then_the_install() {
        let (_prefix, binary) = script_install("main");
        let updates = Updates { kind: Kind::of_program(&binary), ..Updates::default() };
        assert_eq!(updates.channel(None), Channel::Main);
        assert_eq!(updates.channel(Some("releases")), Channel::Releases);
        // A value from a newer Blether.
        assert_eq!(updates.channel(Some("nightly")), Channel::Releases);
        let dev = Updates { kind: Kind::Dev, ..Updates::default() };
        assert_eq!(dev.channel(None), Channel::Releases);
        assert_eq!(Channel::Main.url(), MAIN_URL);
        assert_eq!(Channel::Releases.url(), RELEASES_URL);
    }

    fn tarball(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut builder = tar::Builder::new(flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast()));
        for (path, data) in entries {
            let mut header = tar::Header::new_gnu();
            header.set_size(data.len() as u64);
            header.set_mode(0o755);
            // set_path refuses "..": write the name the way a hostile archive would.
            header.as_gnu_mut().unwrap().name[..path.len()].copy_from_slice(path.as_bytes());
            header.set_cksum();
            builder.append(&header, *data).unwrap();
        }
        builder.into_inner().unwrap().finish().unwrap()
    }

    #[test]
    fn unpack_takes_only_a_blether_directory() {
        let dir = tempfile::tempdir().unwrap();
        let good = tarball(&[("blether/blether", b"\x7fELF"), ("blether/install.sh", b"exit 0")]);
        unpack(&good, dir.path()).unwrap();
        assert!(dir.path().join("blether/install.sh").is_file());

        for bad in [
            tarball(&[("blether/../../escape", b"x")]),
            tarball(&[("other/blether", b"x")]),
            tarball(&[("blether/blether", b"\x7fELF")]),
        ] {
            let dir = tempfile::tempdir().unwrap();
            assert!(unpack(&bad, dir.path()).is_err());
            assert!(!dir.path().parent().unwrap().join("escape").exists());
        }
    }

    #[test]
    fn an_update_installs_with_the_archives_own_script() {
        let (prefix, _binary) = script_install("releases");
        let script = b"#!/bin/sh\nwhile [ $# -gt 0 ]; do [ \"$1\" = --prefix ] && p=$2; shift; done\necho new > \"$p/lib/blether/VERSION\"\n";
        install_tarball(&tarball(&[("blether/blether", b"\x7fELF"), ("blether/install.sh", script)]), prefix.path()).unwrap();
        assert_eq!(std::fs::read_to_string(prefix.path().join("lib/blether/VERSION")).unwrap(), "new\n");
        assert!(!prefix.path().join("lib/blether/.update").exists(), "the unpacked copy is removed");

        let failing = b"#!/bin/sh\necho 'these libraries are missing' >&2\nexit 1\n";
        let err = install_tarball(&tarball(&[("blether/blether", b"\x7fELF"), ("blether/install.sh", failing)]), prefix.path()).unwrap_err();
        assert!(err.contains("libraries are missing"), "{err}");
    }
}
