//! Managing the rest of a connected WeeChat from Settings (filters, ignores, channels,
//! aliases, triggers, plugins, secured data, the relay, proxies): see [`crate::admin`].

use tauri::State;

use crate::App;
use crate::admin::{Filter, FilterAction, Filters};

#[tauri::command]
pub(crate) async fn filters(app: State<'_, App>, profile_id: String) -> Result<Filters, String> {
    app.core(&profile_id)?.filters().await
}

/// Add a filter, or save one edited (`old`: its name before).
#[tauri::command]
pub(crate) async fn save_filter(app: State<'_, App>, profile_id: String, filter: Filter, old: Option<String>) -> Result<(), String> {
    app.core(&profile_id)?.save_filter(&filter, old.as_deref()).await
}

#[tauri::command]
pub(crate) async fn filter_action(app: State<'_, App>, profile_id: String, action: FilterAction, name: String) -> Result<(), String> {
    app.core(&profile_id)?.filter_action(action, &name).await
}

#[tauri::command]
pub(crate) async fn set_filtering(app: State<'_, App>, profile_id: String, on: bool) -> Result<(), String> {
    app.core(&profile_id)?.set_filtering(on).await
}
