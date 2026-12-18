//! The commands the page calls (`invoke`), by subject; registered in `run` (`commands!`).

pub(crate) mod admin;
pub(crate) mod connection;
pub(crate) mod manage;
pub(crate) mod media;
pub(crate) mod settings;
pub(crate) mod uploads;

use tauri::{AppHandle, Manager as _};

use crate::App;

/// Run `f` with the app's state on a blocking thread. For commands that write files (settings
/// are saved at once, with an fsync) or open databases: a command that is not `async` runs on
/// the main thread, where that would hold up the window.
pub(crate) async fn blocking<T: Send + 'static>(handle: &AppHandle, f: impl FnOnce(&App) -> T + Send + 'static) -> Result<T, String> {
    let handle = handle.clone();
    tauri::async_runtime::spawn_blocking(move || f(&handle.state::<App>())).await.map_err(|e| e.to_string())
}
