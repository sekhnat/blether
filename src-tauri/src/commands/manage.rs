//! Managing the rest of a connected WeeChat from Settings (filters, ignores, channels,
//! aliases, triggers, plugins, secured data, the relay, proxies): see [`crate::admin`].

use tauri::State;

use crate::App;
use crate::admin::{AccountAction, Alias, ChannelChange, ChannelInfo, Filter, FilterAction, Filters, Ignore, ListEntry, ListMode, PluginAction, Plugins, SecuredData, SignInResult, Trigger, TriggerAction, Triggers};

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

#[tauri::command]
pub(crate) async fn channel_info(app: State<'_, App>, profile_id: String, server: String, channel: String) -> Result<ChannelInfo, String> {
    app.core(&profile_id)?.channel_info(&server, &channel).await
}

/// Bans, exceptions or invite exceptions of a channel.
#[tauri::command]
pub(crate) async fn channel_mode_list(app: State<'_, App>, profile_id: String, server: String, channel: String, mode: ListMode) -> Result<Vec<ListEntry>, String> {
    app.core(&profile_id)?.channel_mode_list(&server, &channel, mode).await
}

/// Change a channel (`key`: its key now, to remove it).
#[tauri::command]
pub(crate) async fn change_channel(app: State<'_, App>, profile_id: String, server: String, channel: String, change: ChannelChange, key: Option<String>) -> Result<(), String> {
    app.core(&profile_id)?.change_channel(&server, &channel, &change, key.as_deref()).await
}

/// Ask NickServ (identify, register, ghost) on a network: what it answered.
#[tauri::command]
pub(crate) async fn account_action(app: State<'_, App>, profile_id: String, server: String, action: AccountAction) -> Result<SignInResult, String> {
    app.core(&profile_id)?.account_action(&server, &action).await
}

/// Reconnect a network and tell how its sign-in went.
#[tauri::command]
pub(crate) async fn test_sign_in(app: State<'_, App>, profile_id: String, server: String) -> Result<SignInResult, String> {
    app.core(&profile_id)?.test_sign_in(&server).await
}

#[tauri::command]
pub(crate) async fn reconnect_all(app: State<'_, App>, profile_id: String) -> Result<(), String> {
    app.core(&profile_id)?.reconnect_all().await
}

#[tauri::command]
pub(crate) async fn aliases(app: State<'_, App>, profile_id: String) -> Result<Vec<Alias>, String> {
    app.core(&profile_id)?.aliases().await
}

/// Add an alias, or save one edited (`old`: its name before).
#[tauri::command]
pub(crate) async fn save_alias(app: State<'_, App>, profile_id: String, alias: Alias, old: Option<String>) -> Result<(), String> {
    app.core(&profile_id)?.save_alias(&alias, old.as_deref()).await
}

#[tauri::command]
pub(crate) async fn delete_alias(app: State<'_, App>, profile_id: String, name: String) -> Result<(), String> {
    app.core(&profile_id)?.delete_alias(&name).await
}

#[tauri::command]
pub(crate) async fn restore_aliases(app: State<'_, App>, profile_id: String) -> Result<(), String> {
    app.core(&profile_id)?.restore_aliases().await
}

#[tauri::command]
pub(crate) async fn triggers(app: State<'_, App>, profile_id: String) -> Result<Triggers, String> {
    app.core(&profile_id)?.triggers().await
}

/// Add a trigger (`old` null), or save one edited (`old`: its name before).
#[tauri::command]
pub(crate) async fn save_trigger(app: State<'_, App>, profile_id: String, trigger: Trigger, old: Option<String>) -> Result<(), String> {
    app.core(&profile_id)?.save_trigger(&trigger, old.as_deref()).await
}

#[tauri::command]
pub(crate) async fn trigger_action(app: State<'_, App>, profile_id: String, action: TriggerAction, name: String) -> Result<(), String> {
    app.core(&profile_id)?.trigger_action(action, &name).await
}

#[tauri::command]
pub(crate) async fn plugins(app: State<'_, App>, profile_id: String) -> Result<Plugins, String> {
    app.core(&profile_id)?.plugins().await
}

#[tauri::command]
pub(crate) async fn plugin_action(app: State<'_, App>, profile_id: String, action: PluginAction, name: String) -> Result<(), String> {
    app.core(&profile_id)?.plugin_action(action, &name).await
}

#[tauri::command]
pub(crate) async fn set_plugin_autoload(app: State<'_, App>, profile_id: String, name: String, on: bool) -> Result<(), String> {
    app.core(&profile_id)?.set_plugin_autoload(&name, on).await
}

#[tauri::command]
pub(crate) async fn secured_data(app: State<'_, App>, profile_id: String) -> Result<SecuredData, String> {
    app.core(&profile_id)?.secured_data().await
}

#[tauri::command]
pub(crate) async fn set_secured(app: State<'_, App>, profile_id: String, name: String, value: String) -> Result<(), String> {
    app.core(&profile_id)?.set_secured(&name, &value).await
}

#[tauri::command]
pub(crate) async fn delete_secured(app: State<'_, App>, profile_id: String, name: String) -> Result<(), String> {
    app.core(&profile_id)?.delete_secured(&name).await
}

/// The options that use a secured data.
#[tauri::command]
pub(crate) async fn secured_usage(app: State<'_, App>, profile_id: String, name: String) -> Result<Vec<String>, String> {
    app.core(&profile_id)?.secured_usage(&name).await
}

/// Set, change or remove (null) WeeChat's passphrase; `remember`: Blether keeps it.
#[tauri::command]
pub(crate) async fn set_passphrase(app: State<'_, App>, profile_id: String, passphrase: Option<String>, remember: bool) -> Result<(), String> {
    app.core(&profile_id)?.set_passphrase(passphrase.as_deref(), remember).await
}
