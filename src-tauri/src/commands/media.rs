//! Commands about media previews.

use crate::commands::blocking;
use crate::*;

/// Whether previews are on in a buffer (its override, else the global mode).
pub(crate) fn previews_on(settings: &Settings, profile: Option<&str>, buffer: &str) -> bool {
    let over = profile.and_then(|p| settings.media_overrides.get(p)).and_then(|m| m.get(buffer)).copied();
    over.unwrap_or(settings.prefs.media_previews != crate::settings::MediaMode::Off)
}

/// Fetch a preview the user asked for (or automatic mode did), for a link in `buffer`.
#[tauri::command]
pub(crate) async fn media_preview(
    app: State<'_, App>,
    media: State<'_, Arc<media::Media>>,
    profile_id: Option<String>,
    buffer: String,
    kind: String,
    src: String,
) -> Result<media::Preview, String> {
    let profile = profile_id;
    let (max, own) = {
        let s = app.settings.lock();
        if !previews_on(&s, profile.as_deref(), &buffer) {
            return Err("previews are off here".into());
        }
        (
            u64::from(s.prefs.media_max_mb) * 1_000_000,
            up1::Server::new(&s.prefs.upload_up1_server, &s.prefs.upload_up1_api_key).unwrap_or_else(|_| up1::Server::riseup()),
        )
    };
    media.preview(&kind, &src, max, &own).await
}

/// The bytes of an audio/video preview, for a `blob:` URL (WebKitGTK plays no custom
/// schemes). Raw response: an ArrayBuffer in the page. Async, so the copy (up to the
/// preview size limit) is not made on the main thread. Previews are checked again: turned
/// off since the preview was fetched, its bytes are not given.
#[tauri::command]
pub(crate) async fn media_bytes(
    app: State<'_, App>,
    media: State<'_, Arc<media::Media>>,
    profile_id: Option<String>,
    buffer: String,
    src: String,
) -> Result<tauri::ipc::Response, String> {
    if !previews_on(&app.settings.lock(), profile_id.as_deref(), &buffer) {
        return Err("previews are off here".into());
    }
    let (_, bytes) = media.bytes(&src).ok_or("preview no longer cached")?;
    Ok(tauri::ipc::Response::new(bytes.to_vec()))
}

/// Previews on, off or as the global setting (`None`) in one buffer.
#[tauri::command]
pub(crate) async fn set_media_override(handle: AppHandle, profile_id: String, buffer: String, on: Option<bool>) -> Result<(), String> {
    blocking(&handle, move |app| {
        let mut settings = app.settings.lock();
        let map = settings.media_overrides.entry(profile_id.clone()).or_default();
        match on {
            Some(v) => {
                map.insert(buffer, v);
            }
            None => {
                map.remove(&buffer);
            }
        }
        if map.is_empty() {
            settings.media_overrides.remove(&profile_id);
        }
        settings.save().map_err(|e| e.to_string())
    })
    .await?
}
