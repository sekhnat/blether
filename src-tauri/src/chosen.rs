//! The files the person chose: paths (on Android, document URIs) returned by Blether's own
//! file dialogs, and files dropped on the window. [`crate::read_chosen`] and
//! [`crate::write_chosen`] refuse any other path, so the page cannot have a file of its own
//! choosing read or written, only one the person picked in the last few minutes.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Deserialize;
use tauri::{AppHandle, Manager, State};

/// How long a choice may be used (a settings import reads its file twice: preview, then import).
const KEEP: Duration = Duration::from_secs(10 * 60);

#[derive(Default)]
pub struct Chosen(Mutex<HashMap<String, Instant>>);

impl Chosen {
    /// The person chose `path` now.
    pub fn allow(&self, path: impl Into<String>) {
        let mut chosen = self.0.lock().unwrap();
        chosen.retain(|_, at| at.elapsed() < KEEP);
        chosen.insert(path.into(), Instant::now());
    }

    /// Whether `path` was chosen in the last [`KEEP`].
    pub fn contains(&self, path: &str) -> bool {
        self.0.lock().unwrap().get(path).is_some_and(|at| at.elapsed() < KEEP)
    }
}

/// `Ok` if the person chose `path`.
pub(crate) fn check(handle: &AppHandle, path: &str) -> Result<(), String> {
    if handle.try_state::<Chosen>().is_some_and(|c| c.contains(path)) {
        Ok(())
    } else {
        Err("This file was not chosen in Blether.".into())
    }
}

/// A file type offered by a dialog.
#[derive(Debug, Deserialize)]
pub(crate) struct Filter {
    name: String,
    extensions: Vec<String>,
}

fn dialog(window: &tauri::Window, title: String, filters: &[Filter]) -> tauri_plugin_dialog::FileDialogBuilder<tauri::Wry> {
    use tauri_plugin_dialog::DialogExt;
    let mut builder = window.dialog().file().set_title(title);
    #[cfg(desktop)]
    {
        builder = builder.set_parent(window);
    }
    for f in filters {
        let extensions: Vec<&str> = f.extensions.iter().map(String::as_str).collect();
        builder = builder.add_filter(&f.name, &extensions);
    }
    builder
}

/// What a dialog returned, remembered as chosen.
async fn chosen_from(
    chosen: &Chosen,
    pick: impl FnOnce(Box<dyn FnOnce(Option<tauri_plugin_dialog::FilePath>) + Send>),
) -> Result<Option<String>, String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    pick(Box::new(move |p| {
        let _ = tx.send(p);
    }));
    let picked = rx.await.map_err(|e| e.to_string())?.map(|p| p.to_string());
    if let Some(p) = &picked {
        chosen.allow(p.clone());
    }
    Ok(picked)
}

/// Choose a file to read (the system's dialog); `None` if cancelled.
#[tauri::command]
pub(crate) async fn choose_open(window: tauri::Window, chosen: State<'_, Chosen>, title: String, filters: Vec<Filter>) -> Result<Option<String>, String> {
    let builder = dialog(&window, title, &filters);
    chosen_from(&chosen, |done| builder.pick_file(done)).await
}

/// Choose a file to write, suggesting `default_path` (a file name, or a path); `None` if cancelled.
#[tauri::command]
pub(crate) async fn choose_save(
    window: tauri::Window,
    chosen: State<'_, Chosen>,
    title: String,
    default_path: String,
    filters: Vec<Filter>,
) -> Result<Option<String>, String> {
    let mut builder = dialog(&window, title, &filters);
    let default_path = PathBuf::from(default_path);
    if let Some(dir) = default_path.parent().filter(|d| d.components().count() > 0) {
        builder = builder.set_directory(dir);
    }
    if let Some(name) = default_path.file_name() {
        builder = builder.set_file_name(name.to_string_lossy());
    }
    chosen_from(&chosen, |done| builder.save_file(done)).await
}

/// The end-to-end tests cannot drive the system's dialog: in a `test-hooks` build, the answer
/// they queue counts as chosen. Refused in any other build.
#[tauri::command]
pub(crate) fn choose_answered(chosen: State<'_, Chosen>, path: String) -> Result<String, String> {
    if !cfg!(feature = "test-hooks") {
        return Err("not in this build".into());
    }
    chosen.allow(path.clone());
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_chosen_paths_are_known() {
        let c = Chosen::default();
        assert!(!c.contains("/home/me/.ssh/id_ed25519"));
        c.allow("/home/me/settings.json");
        assert!(c.contains("/home/me/settings.json"));
        assert!(c.contains("/home/me/settings.json"), "usable more than once while fresh");
        assert!(!c.contains("/home/me/settings.json.bak"));
        c.0.lock().unwrap().insert("/old".into(), Instant::now() - KEEP);
        assert!(!c.contains("/old"), "expired");
    }
}
