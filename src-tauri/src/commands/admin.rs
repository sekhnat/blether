//! Managing a connected WeeChat from Settings (Networks, WeeChat options, Scripts) and joining
//! channels: see [`crate::admin`].

use std::io::Read as _;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use tauri::State;

use crate::App;
use crate::admin::{ChannelList, Network, OptionHelp, OptionValue, RepoScript, ScriptAction, Scripts};

#[tauri::command]
pub(crate) async fn option_names(app: State<'_, App>, profile_id: String, prefix: String) -> Result<Vec<String>, String> {
    app.core(&profile_id)?.option_names(&prefix).await
}

#[tauri::command]
pub(crate) async fn option_values(app: State<'_, App>, profile_id: String, names: Vec<String>) -> Result<Vec<OptionValue>, String> {
    app.core(&profile_id)?.options(&names).await
}

/// Give an option a value, or (`value` null) set it back to its default.
#[tauri::command]
pub(crate) async fn set_option(app: State<'_, App>, profile_id: String, name: String, value: Option<String>) -> Result<OptionValue, String> {
    app.core(&profile_id)?.set_option(&name, value.as_deref()).await
}

#[tauri::command]
pub(crate) async fn option_help(app: State<'_, App>, profile_id: String, name: String) -> Result<OptionHelp, String> {
    app.core(&profile_id)?.option_help(&name).await
}

#[tauri::command]
pub(crate) async fn networks(app: State<'_, App>, profile_id: String) -> Result<Vec<Network>, String> {
    app.core(&profile_id)?.networks().await
}

#[tauri::command]
pub(crate) async fn connect_network(app: State<'_, App>, profile_id: String, name: String, connect: bool) -> Result<(), String> {
    app.core(&profile_id)?.connect_network(&name, connect).await
}

#[tauri::command]
pub(crate) async fn remove_network(app: State<'_, App>, profile_id: String, name: String) -> Result<(), String> {
    app.core(&profile_id)?.remove_network(&name).await
}

#[tauri::command]
pub(crate) async fn join_channel(app: State<'_, App>, profile_id: String, server: String, channel: String, key: Option<String>) -> Result<(), String> {
    app.core(&profile_id)?.join_channel(&server, &channel, key.as_deref()).await
}

#[tauri::command]
pub(crate) async fn channel_list(app: State<'_, App>, profile_id: String, server: String, filter: String, refresh: bool) -> Result<ChannelList, String> {
    app.core(&profile_id)?.channel_list(&server, &filter, refresh).await
}

#[tauri::command]
pub(crate) async fn close_channel_list(app: State<'_, App>, profile_id: String, server: String) -> Result<(), String> {
    app.core(&profile_id)?.close_channel_list(&server).await
}

#[tauri::command]
pub(crate) async fn scripts(app: State<'_, App>, profile_id: String) -> Result<Scripts, String> {
    app.core(&profile_id)?.scripts().await
}

#[tauri::command]
pub(crate) async fn script_action(app: State<'_, App>, profile_id: String, action: ScriptAction, name: String) -> Result<(), String> {
    app.core(&profile_id)?.script_action(action, &name).await
}

#[tauri::command]
pub(crate) async fn enable_script_downloads(app: State<'_, App>, profile_id: String) -> Result<(), String> {
    app.core(&profile_id)?.enable_script_downloads().await
}

/// The repository's scripts, kept for an hour per address.
static REPOSITORY: Mutex<Option<(String, Instant, Vec<RepoScript>)>> = Mutex::new(None);
const REPOSITORY_KEPT: Duration = Duration::from_secs(3600);
/// The list is about 0.5 MB once unpacked.
const REPOSITORY_MAX: u64 = 32 << 20;

/// The scripts WeeChat can install: Blether downloads the list from WeeChat's own repository
/// address (`script.scripts.url`, weechat.org unless changed), through the connection's proxy
/// as link previews do.
#[tauri::command]
pub(crate) async fn script_repository(app: State<'_, App>, profile_id: String) -> Result<Vec<RepoScript>, String> {
    let url = app.core(&profile_id)?.scripts_url().await?;
    if let Some((u, at, scripts)) = REPOSITORY.lock().unwrap().as_ref()
        && *u == url
        && at.elapsed() < REPOSITORY_KEPT
    {
        return Ok(scripts.clone());
    }
    let net = blether_net::Net::trusted();
    let response = net.get(&url).map_err(|e| e.to_string())?.send().await.map_err(|e| format!("cannot download the list of scripts: {e}"))?;
    if !response.status().is_success() {
        return Err(format!("cannot download the list of scripts: {} answered {}", url, response.status()));
    }
    let bytes = response.bytes().await.map_err(|e| format!("cannot download the list of scripts: {e}"))?;
    let xml = tokio::task::spawn_blocking(move || -> Result<String, String> {
        let mut text = String::new();
        if bytes.starts_with(&[0x1f, 0x8b]) {
            flate2::read::GzDecoder::new(&bytes[..]).take(REPOSITORY_MAX).read_to_string(&mut text).map_err(|e| format!("the list of scripts is damaged: {e}"))?;
        } else {
            text = String::from_utf8_lossy(&bytes).into_owned();
        }
        Ok(text)
    })
    .await
    .map_err(|e| e.to_string())??;
    let scripts = crate::admin::parse_plugins_xml(&xml);
    if scripts.is_empty() {
        return Err("the list of scripts is empty".into());
    }
    *REPOSITORY.lock().unwrap() = Some((url, Instant::now(), scripts.clone()));
    Ok(scripts)
}
