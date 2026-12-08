//! Self-update of the AppImage. Soon after start and then every six hours, the latest GitHub
//! release's `latest.json` is fetched; a newer version is downloaded, checked against the
//! public key in `tauri.conf.json` (`plugins.updater`) and installed over the AppImage file.
//! It takes effect on the next start; the window offers to restart now.
//!
//! Only when running as an AppImage (`$APPIMAGE`): the .deb is updated by the package manager.
//! Turned off by Settings → Connection → Update automatically, or `BLETHER_NO_UPDATE=1`.

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_updater::UpdaterExt;

/// Emitted with the installed version once an update is installed.
pub const EVENT: &str = "update-installed";
const FIRST_CHECK: Duration = Duration::from_secs(20);
const EVERY: Duration = Duration::from_secs(6 * 60 * 60);

#[derive(Default)]
pub struct Updates {
    /// The version installed over the AppImage while this one runs.
    installed: Mutex<Option<String>>,
}

#[derive(Serialize)]
pub struct Status {
    /// Running as an AppImage, which updates itself.
    pub supported: bool,
    /// A newer version is installed and waits for a restart.
    pub installed: Option<String>,
}

impl Updates {
    pub fn status(&self) -> Status {
        Status { supported: appimage().is_some(), installed: self.installed.lock().unwrap().clone() }
    }
}

/// The AppImage this process runs from.
pub fn appimage() -> Option<PathBuf> {
    std::env::var_os("APPIMAGE").map(PathBuf::from).filter(|p| p.is_file())
}

/// Checks now and then in the background, while `enabled` says so.
pub fn start(app: AppHandle, enabled: fn(&AppHandle) -> bool) {
    if appimage().is_none() || std::env::var_os("BLETHER_NO_UPDATE").is_some_and(|v| !v.is_empty()) {
        return;
    }
    tauri::async_runtime::spawn(async move {
        // After start-up and the first connection.
        tokio::time::sleep(FIRST_CHECK).await;
        loop {
            let pending = app.state::<Updates>().installed.lock().unwrap().is_some();
            if enabled(&app) && !pending {
                match check_and_install(&app).await {
                    Ok(Some(version)) => {
                        tracing::info!("update {version} installed; it starts with the next launch");
                        *app.state::<Updates>().installed.lock().unwrap() = Some(version.clone());
                        let _ = app.emit(EVENT, version);
                    }
                    Ok(None) => tracing::debug!("no update"),
                    Err(e) => tracing::warn!("update check failed: {e}"),
                }
            }
            tokio::time::sleep(EVERY).await;
        }
    });
}

async fn check_and_install(app: &AppHandle) -> tauri_plugin_updater::Result<Option<String>> {
    let Some(update) = app.updater()?.check().await? else {
        return Ok(None);
    };
    tracing::info!("downloading update {} (running {})", update.version, update.current_version);
    update.download_and_install(|_, _| {}, || {}).await?;
    Ok(Some(update.version))
}

/// Starts the (updated) AppImage once this process has exited, then exits. Waiting matters:
/// until then this process holds the single-instance name, and a new one started earlier
/// would hand over to it and quit.
pub fn restart(app: &AppHandle) -> Result<(), String> {
    let path = appimage().ok_or("not running as an AppImage")?;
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
