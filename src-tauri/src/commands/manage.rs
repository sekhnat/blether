//! Managing the rest of a connected WeeChat from Settings (filters, ignores, channels,
//! aliases, triggers, plugins, secured data, the relay, proxies): see [`crate::admin`].

use tauri::State;

use crate::App;
use crate::admin::{
    AccountAction, Alias, ChannelChange, ChannelInfo, Filter, FilterAction, Filters, Ignore, ListEntry, ListMode, NewRelayPort, OurRelay,
    PluginAction, Plugins, Proxies, ProxyForm, Relay, SecuredData, SignInResult, Trigger, TriggerAction, Triggers,
};
use crate::commands::connection::remembers_password;
use crate::secrets::{self, Kind};
use crate::settings::{Profile, Target};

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
pub(crate) async fn add_ignore(
    app: State<'_, App>,
    profile_id: String,
    mask: String,
    server: Option<String>,
    channel: Option<String>,
) -> Result<(), String> {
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
pub(crate) async fn channel_mode_list(
    app: State<'_, App>,
    profile_id: String,
    server: String,
    channel: String,
    mode: ListMode,
) -> Result<Vec<ListEntry>, String> {
    app.core(&profile_id)?.channel_mode_list(&server, &channel, mode).await
}

/// Change a channel (`key`: its key now, to remove it).
#[tauri::command]
pub(crate) async fn change_channel(
    app: State<'_, App>,
    profile_id: String,
    server: String,
    channel: String,
    change: ChannelChange,
    key: Option<String>,
) -> Result<(), String> {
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

/// How a profile reaches its WeeChat's relay.
fn our_relay(profile: &Profile) -> OurRelay {
    match &profile.target {
        Target::Remote { url, .. } => {
            let port = match weechat_api::Endpoint::parse(url) {
                // Behind a reverse proxy (a path), the URL's port is the proxy's.
                Ok(weechat_api::Endpoint::Tcp { port, base_path, .. }) if base_path.is_empty() => Some(port),
                _ => None,
            };
            OurRelay { port, ..Default::default() }
        }
        Target::Unix { path } => OurRelay { path: Some(path.clone()), ..Default::default() },
        Target::Ssh { remote_socket: Some(s), .. } if !s.is_empty() => OurRelay { path: Some(s.clone()), ..Default::default() },
        Target::Ssh { remote_port, .. } => OurRelay { port: *remote_port, ..Default::default() },
        Target::Managed { .. } => OurRelay { any_unix: true, ..Default::default() },
    }
}

fn profile(app: &App, profile_id: &str) -> Result<Profile, String> {
    app.settings.lock().profile(profile_id).cloned().ok_or_else(|| "unknown connection".to_owned())
}

#[tauri::command]
pub(crate) async fn relay(app: State<'_, App>, profile_id: String) -> Result<Relay, String> {
    let ours = our_relay(&profile(&app, &profile_id)?);
    app.core(&profile_id)?.relay(&ours).await
}

#[tauri::command]
pub(crate) async fn add_relay_port(app: State<'_, App>, profile_id: String, port: NewRelayPort) -> Result<(), String> {
    app.core(&profile_id)?.add_relay_port(&port).await
}

#[tauri::command]
pub(crate) async fn delete_relay_port(app: State<'_, App>, profile_id: String, name: String) -> Result<(), String> {
    let ours = our_relay(&profile(&app, &profile_id)?);
    app.core(&profile_id)?.delete_relay_port(&name, &ours).await
}

/// Change the relay's password: the connection's own (kept in the keyring, or for this session)
/// first, so Blether still gets in when it reconnects; put back if WeeChat's change fails.
#[tauri::command]
pub(crate) async fn set_relay_password(app: State<'_, App>, profile_id: String, password: String) -> Result<(), String> {
    let p = profile(&app, &profile_id)?;
    let core = app.core(&profile_id)?;
    let id = profile_id.clone();
    let keep = remembers_password(&p);
    let old = if keep {
        let (id, pw) = (id.clone(), password.clone());
        tauri::async_runtime::spawn_blocking(move || secrets::replace(&id, Kind::Password, &pw)).await.map_err(|e| e.to_string())??
    } else {
        app.session_password.lock().insert(id.clone(), password.clone())
    };
    if let Err(e) = core.set_relay_password(&password).await {
        if keep {
            let _ = tauri::async_runtime::spawn_blocking(move || secrets::restore(&id, Kind::Password, old)).await;
        } else {
            // None before: none again, or the refused password would be used to reconnect.
            let mut session = app.session_password.lock();
            match old {
                Some(old) => session.insert(id, old),
                None => session.remove(&id),
            };
        }
        return Err(e);
    }
    Ok(())
}

/// Turn the relay's TOTP on (a new secret, kept by Blether to make the codes itself, and
/// returned to be added to an authenticator for other clients) or off.
#[tauri::command]
pub(crate) async fn set_relay_totp(app: State<'_, App>, profile_id: String, on: bool) -> Result<Option<String>, String> {
    let core = app.core(&profile_id)?;
    let id = profile_id.clone();
    if on {
        // Saved first, so a reconnect right after WeeChat's change has the codes; put back
        // as it was if WeeChat refuses the change.
        let secret = crate::admin::new_totp_secret()?;
        let (key, s) = (id.clone(), secret.clone());
        let old = tauri::async_runtime::spawn_blocking(move || secrets::replace(&key, Kind::TotpSecret, &s)).await.map_err(|e| e.to_string())??;
        let had = app.settings.lock().profile(&id).is_some_and(|p| p.has_totp_secret);
        app.shell.profile_flag(&id, |p| &mut p.has_totp_secret, true);
        if let Err(e) = core.set_relay_totp(Some(&secret)).await {
            let key = id.clone();
            let _ = tauri::async_runtime::spawn_blocking(move || secrets::restore(&key, Kind::TotpSecret, old)).await;
            app.shell.profile_flag(&id, |p| &mut p.has_totp_secret, had);
            return Err(e);
        }
        Ok(Some(secret))
    } else {
        core.set_relay_totp(None).await?;
        tauri::async_runtime::spawn_blocking(move || secrets::delete_kind(&id, Kind::TotpSecret)).await.map_err(|e| e.to_string())?;
        app.shell.profile_flag(&profile_id, |p| &mut p.has_totp_secret, false);
        Ok(None)
    }
}

#[tauri::command]
pub(crate) async fn reload_relay_certificate(app: State<'_, App>, profile_id: String) -> Result<(), String> {
    app.core(&profile_id)?.reload_relay_certificate().await
}

#[tauri::command]
pub(crate) async fn proxies(app: State<'_, App>, profile_id: String) -> Result<Proxies, String> {
    app.core(&profile_id)?.proxies().await
}

#[tauri::command]
pub(crate) async fn save_proxy(app: State<'_, App>, profile_id: String, proxy: ProxyForm) -> Result<(), String> {
    app.core(&profile_id)?.save_proxy(&proxy).await
}

#[tauri::command]
pub(crate) async fn delete_proxy(app: State<'_, App>, profile_id: String, name: String) -> Result<(), String> {
    app.core(&profile_id)?.delete_proxy(&name).await
}

/// A network's proxy (`proxy` null: as the default; empty: none).
#[tauri::command]
pub(crate) async fn set_network_proxy(app: State<'_, App>, profile_id: String, network: String, proxy: Option<String>) -> Result<(), String> {
    app.core(&profile_id)?.set_network_proxy(&network, proxy.as_deref()).await
}

/// Write every option to WeeChat's files (`/save`).
#[tauri::command]
pub(crate) async fn save_config(app: State<'_, App>, profile_id: String) -> Result<(), String> {
    app.core(&profile_id)?.save_config().await
}

/// Read WeeChat's files again (`/reload`).
#[tauri::command]
pub(crate) async fn reload_config(app: State<'_, App>, profile_id: String) -> Result<(), String> {
    app.core(&profile_id)?.reload_config().await
}

/// How much of a buffer WeeChat logs (`level` null: as the buffers around it).
#[tauri::command]
pub(crate) async fn set_log_level(app: State<'_, App>, profile_id: String, buffer: String, level: Option<u8>) -> Result<(), String> {
    app.core(&profile_id)?.set_log_level(&buffer, level).await
}

/// The built-in WeeChat's log folder, opened in the file manager.
#[cfg(desktop)]
#[tauri::command]
pub(crate) async fn open_log_folder(handle: tauri::AppHandle, app: State<'_, App>, profile_id: String) -> Result<String, String> {
    use tauri_plugin_opener::OpenerExt;
    let home = match profile(&app, &profile_id)?.target {
        Target::Managed { dir: Some(d) } => std::path::PathBuf::from(d),
        Target::Managed { dir: None } => weechat_local::headless::Managed::default_location().dir,
        _ => return Err("only the built-in WeeChat's logs are on this computer".into()),
    };
    let path = app.core(&profile_id)?.options(&["logger.file.path".into()]).await?.pop().and_then(|o| o.value).unwrap_or_default();
    let folder = crate::admin::log_folder(&path, &home).ok_or_else(|| format!("Blether cannot tell where {path} is"))?;
    let made = folder.clone();
    tauri::async_runtime::spawn_blocking(move || std::fs::create_dir_all(&made))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("{}: {e}", folder.display()))?;
    let shown = folder.display().to_string();
    handle.opener().open_path(shown.clone(), None::<&str>).map_err(|e| e.to_string())?;
    Ok(shown)
}
