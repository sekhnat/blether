//! Managing a connected WeeChat from Settings (Networks, WeeChat options, Scripts) and joining
//! channels: see [`crate::admin`].

use parking_lot::Mutex;
use std::io::Read as _;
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
pub(crate) async fn join_channel(
    app: State<'_, App>,
    profile_id: String,
    server: String,
    channel: String,
    key: Option<String>,
) -> Result<(), String> {
    app.core(&profile_id)?.join_channel(&server, &channel, key.as_deref()).await
}

#[tauri::command]
pub(crate) async fn channel_list(
    app: State<'_, App>,
    profile_id: String,
    server: String,
    filter: String,
    refresh: bool,
) -> Result<ChannelList, String> {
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

/// The repository's scripts, kept for an hour per address, for the last few addresses (each
/// connection can name its own: two of them no longer take turns downloading).
static REPOSITORY: Mutex<Vec<(String, Instant, Vec<RepoScript>)>> = Mutex::new(Vec::new());
const REPOSITORY_KEPT: Duration = Duration::from_secs(3600);
const REPOSITORIES_KEPT: usize = 4;
/// The list is about 0.5 MB once unpacked (and about 150 KB as downloaded).
const REPOSITORY_MAX: u64 = 32 << 20;
const REPOSITORY_DOWNLOAD_MAX: u64 = 8 << 20;

/// The scripts WeeChat can install: Blether downloads the list from WeeChat's own repository
/// address (`script.scripts.url`, weechat.org unless changed), through the connection's proxy
/// as link previews do. The address comes from the relay, so as for link previews only public
/// addresses are fetched, and the list is refused past a size, never cut short.
#[tauri::command]
pub(crate) async fn script_repository(app: State<'_, App>, profile_id: String) -> Result<Vec<RepoScript>, String> {
    let url = app.core(&profile_id)?.scripts_url().await?;
    if let Some((_, _, scripts)) = REPOSITORY.lock().iter().find(|(u, at, _)| *u == url && at.elapsed() < REPOSITORY_KEPT) {
        return Ok(scripts.clone());
    }
    let net = blether_net::Net::guarded();
    let response = net
        .get(&url)
        .map_err(|e| format!("cannot download the list of scripts: {e}"))?
        .send()
        .await
        .map_err(|e| format!("cannot download the list of scripts: {e}"))?;
    if !response.status().is_success() {
        return Err(format!("cannot download the list of scripts: {} answered {}", url, response.status()));
    }
    let bytes = blether_net::read_capped(response, REPOSITORY_DOWNLOAD_MAX).await.map_err(|e| format!("cannot download the list of scripts: {e}"))?;
    let xml = tokio::task::spawn_blocking(move || unpack_repository(&bytes)).await.map_err(|e| e.to_string())??;
    let scripts = crate::admin::parse_plugins_xml(&xml);
    if scripts.is_empty() {
        return Err("the list of scripts is empty".into());
    }
    keep_repository(&mut REPOSITORY.lock(), url, Instant::now(), scripts.clone());
    Ok(scripts)
}

/// Keep a repository's list, in place of what was kept for its address; past
/// [`REPOSITORIES_KEPT`] addresses, the one downloaded longest ago goes.
fn keep_repository(kept: &mut Vec<(String, Instant, Vec<RepoScript>)>, url: String, at: Instant, scripts: Vec<RepoScript>) {
    kept.retain(|(u, _, _)| *u != url);
    if kept.len() >= REPOSITORIES_KEPT
        && let Some(oldest) = kept.iter().enumerate().min_by_key(|(_, (_, at, _))| *at).map(|(i, _)| i)
    {
        kept.remove(oldest);
    }
    kept.push((url, at, scripts));
}

/// The repository's XML, gzipped or not; refused past [`REPOSITORY_MAX`] once unpacked.
fn unpack_repository(bytes: &[u8]) -> Result<String, String> {
    if !bytes.starts_with(&[0x1f, 0x8b]) {
        return Ok(String::from_utf8_lossy(bytes).into_owned());
    }
    let mut text = String::new();
    flate2::read::GzDecoder::new(bytes)
        .take(REPOSITORY_MAX + 1)
        .read_to_string(&mut text)
        .map_err(|e| format!("the list of scripts is damaged: {e}"))?;
    if text.len() as u64 > REPOSITORY_MAX {
        return Err(format!("the list of scripts is larger than {} MB", REPOSITORY_MAX >> 20));
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;

    #[test]
    fn repositories_are_kept_per_address_the_oldest_let_go() {
        let start = Instant::now();
        let mut kept = Vec::new();
        for i in 0..5u64 {
            keep_repository(&mut kept, format!("https://r{i}/"), start + Duration::from_secs(i), vec![]);
        }
        let urls = |k: &Vec<(String, Instant, Vec<RepoScript>)>| k.iter().map(|(u, _, _)| u.clone()).collect::<Vec<_>>();
        assert_eq!(urls(&kept), ["https://r1/", "https://r2/", "https://r3/", "https://r4/"]);
        // Downloaded again: replaced, not kept twice.
        keep_repository(&mut kept, "https://r1/".into(), start + Duration::from_secs(9), vec![]);
        assert_eq!(urls(&kept), ["https://r2/", "https://r3/", "https://r4/", "https://r1/"]);
    }

    fn gzip(bytes: &[u8]) -> Vec<u8> {
        let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        e.write_all(bytes).unwrap();
        e.finish().unwrap()
    }

    #[test]
    fn repository_lists_are_unpacked_whole_or_refused() {
        assert_eq!(unpack_repository(b"<plugins/>").unwrap(), "<plugins/>");
        assert_eq!(unpack_repository(&gzip(b"<plugins/>")).unwrap(), "<plugins/>");
        let at_limit = vec![b' '; REPOSITORY_MAX as usize];
        assert_eq!(unpack_repository(&gzip(&at_limit)).unwrap().len(), at_limit.len());
        // One byte more is refused, not cut short and kept.
        let over = vec![b' '; REPOSITORY_MAX as usize + 1];
        assert!(unpack_repository(&gzip(&over)).unwrap_err().contains("larger than"));
    }
}
