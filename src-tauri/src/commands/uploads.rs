//! Commands about uploads, and reading and writing the files a person chose.

#[cfg(desktop)]
use std::path::PathBuf;

use crate::*;

/// Uploads are on (the commands refuse otherwise).
pub(crate) fn uploads_on(app: &App) -> Result<Prefs, String> {
    let prefs = app.settings.lock().unwrap().prefs.clone();
    if prefs.upload_target == crate::settings::UploadTarget::Off {
        return Err("uploads are turned off".into());
    }
    Ok(prefs)
}

/// `%XX` decoding (file names come percent-encoded in a header).
pub(crate) fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && let Some(v) = s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())
        {
            out.push(v);
            i += 3;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Hold pasted bytes (raw invoke body; name and type in `x-name`/`x-mime`) for upload.
#[tauri::command]
pub(crate) fn upload_prepare(
    request: tauri::ipc::Request<'_>,
    app: State<'_, App>,
    cache: State<'_, Arc<media::MediaCache>>,
) -> Result<upload::Prepared, String> {
    uploads_on(&app)?;
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else { return Err("expected the file's bytes".into()) };
    let header = |h: &str| request.headers().get(h).and_then(|v| v.to_str().ok()).map(percent_decode);
    let name = header("x-name").unwrap_or_else(|| "pasted".into());
    app.uploads.prepare(&cache, &name, header("x-mime").as_deref(), bytes.clone())
}

/// A file the user chose with the system's dialog: a path on the desktop, on Android a
/// `content://` URI of the document picker, which only the fs plugin can open.
#[cfg(mobile)]
pub(crate) fn chosen_file(chosen: &str) -> tauri_plugin_fs::FilePath {
    match chosen.parse() {
        Ok(p) => p,
        Err(never) => match never {},
    }
}

/// The contents of a file the person chose ([`crate::chosen`]); any other path is refused.
pub(crate) async fn read_chosen(handle: &AppHandle, chosen: &str) -> Result<Vec<u8>, String> {
    crate::chosen::check(handle, chosen)?;
    #[cfg(desktop)]
    {
        let _ = handle;
        tokio::fs::read(chosen).await.map_err(|e| format!("{chosen}: {e}"))
    }
    #[cfg(mobile)]
    {
        use tauri_plugin_fs::FsExt;
        let (h, file) = (handle.clone(), chosen_file(chosen));
        tauri::async_runtime::spawn_blocking(move || h.fs().read(file)).await.map_err(|e| e.to_string())?.map_err(|e| e.to_string())
    }
}

/// Write a file the person chose ([`crate::chosen`]; any other path is refused), on the
/// desktop readable only by the user, as the files Blether keeps.
pub(crate) async fn write_chosen(handle: &AppHandle, chosen: &str, bytes: Vec<u8>) -> Result<(), String> {
    crate::chosen::check(handle, chosen)?;
    #[cfg(desktop)]
    {
        let _ = handle;
        let path = PathBuf::from(chosen);
        tauri::async_runtime::spawn_blocking(move || drafts::write_private(&path, &bytes))
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())
    }
    #[cfg(mobile)]
    {
        use std::io::Write;
        use tauri_plugin_fs::FsExt;
        let (h, file) = (handle.clone(), chosen_file(chosen));
        tauri::async_runtime::spawn_blocking(move || {
            let mut opts = tauri_plugin_fs::OpenOptions::new();
            opts.write(true).create(true).truncate(true);
            h.fs().open(file, opts)?.write_all(&bytes)
        })
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
    }
}

/// The name to show for a chosen file: its file name, or the last part of a document URI
/// (`…/document/image%3A1234` gives `image-1234`, `…/primary%3ADownload%2Fnotes.txt`
/// `notes.txt`).
#[cfg(any(mobile, test))]
pub(crate) fn chosen_name(chosen: &str) -> String {
    let decoded = percent_decode(chosen);
    let name = decoded.rsplit('/').next().unwrap_or(&decoded).replace(':', "-");
    if name.is_empty() { "upload".into() } else { name }
}

/// Hold a dropped or chosen file for upload.
#[tauri::command]
pub(crate) async fn upload_prepare_path(
    handle: AppHandle,
    app: State<'_, App>,
    cache: State<'_, Arc<media::MediaCache>>,
    path: String,
) -> Result<upload::Prepared, String> {
    uploads_on(&app)?;
    let too_big = || format!("the file is larger than {} MB", up1::MAX_BYTES / 1_000_000);
    #[cfg(desktop)]
    if std::fs::metadata(&path).map_err(|e| format!("{path}: {e}"))?.len() > up1::MAX_BYTES as u64 {
        return Err(too_big());
    }
    let bytes = read_chosen(&handle, &path).await?;
    if bytes.len() > up1::MAX_BYTES {
        return Err(too_big());
    }
    #[cfg(desktop)]
    let name = path;
    #[cfg(mobile)]
    let name = chosen_name(&path);
    app.uploads.prepare(&cache, &name, None, bytes)
}

#[tauri::command]
pub(crate) fn upload_cancel(app: State<'_, App>, cache: State<'_, Arc<media::MediaCache>>, id: String) {
    app.uploads.cancel(&cache, &id);
}

#[tauri::command]
pub(crate) async fn upload_start(
    app: State<'_, App>,
    cache: State<'_, Arc<media::MediaCache>>,
    id: String,
) -> Result<upload::Uploaded, String> {
    let prefs = uploads_on(&app)?;
    app.uploads.start(&cache, &id, &prefs).await
}

#[tauri::command]
pub(crate) fn upload_history(app: State<'_, App>) -> Vec<upload::Share> {
    app.uploads.shares()
}

#[tauri::command]
pub(crate) async fn upload_delete(app: State<'_, App>, ident: String) -> Result<(), String> {
    app.uploads.delete(&ident).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_of_chosen_files() {
        assert_eq!(chosen_name("/home/me/Pictures/cat.png"), "cat.png");
        assert_eq!(chosen_name("content://com.android.providers.media.documents/document/image%3A1234"), "image-1234");
        assert_eq!(chosen_name("content://com.android.externalstorage.documents/document/primary%3ADownload%2Fnotes.txt"), "notes.txt");
    }
}
