//! Managing the rest of a connected WeeChat from Settings (filters, ignores, channels,
//! aliases, triggers, plugins, secured data, the relay, proxies): see [`crate::admin`].

use tauri::State;

use crate::App;
use crate::admin::{Filter, FilterAction, Filters, Ignore};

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

#[tauri::command]
pub(crate) async fn ignores(app: State<'_, App>, profile_id: String) -> Result<Vec<Ignore>, String> {
    app.core(&profile_id)?.ignores().await
}

/// Ignore a nick, host or mask (`re:` and a regular expression), on a network and a channel or
/// everywhere.
#[tauri::command]
pub(crate) async fn add_ignore(app: State<'_, App>, profile_id: String, mask: String, server: Option<String>, channel: Option<String>) -> Result<(), String> {
    app.core(&profile_id)?.add_ignore(&mask, server.as_deref(), channel.as_deref()).await
}

#[tauri::command]
pub(crate) async fn delete_ignore(app: State<'_, App>, profile_id: String, ignore: Ignore) -> Result<(), String> {
    app.core(&profile_id)?.delete_ignore(&ignore).await
}
