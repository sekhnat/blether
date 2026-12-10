//! Blether — Tauri shell around [`core::Core`].

mod alerts;
mod autostart;
pub mod core;
mod custom_css;
pub mod drafts;
pub mod history;
pub mod irc_link;
pub mod irc_setup;
pub mod media;
pub mod mentions;
pub mod upload;
pub mod watch;
pub mod secrets;
pub mod settings;
pub mod settings_io;
pub mod ssh_login;
mod tray_badge;
mod updates;

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::path::PathBuf;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::ipc::Channel;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use tauri::image::Image;
use tauri::{AppHandle, Emitter, Manager, State, WindowEvent};
use tauri_plugin_opener::OpenerExt;
use weechat_api::{BufferId, Completion};
use weechat_local::headless::{self, Managed};
use weechat_model::Hotlist;

use crate::alerts::Alerter;
use crate::core::{Alert, ConnectionInfo, Core, Problem, Shell, Sound, Status, UiEvent};
use crate::secrets::Kind;
use crate::settings::{NotifyOverride, Prefs, Profile, Settings, Target};
use crate::tray_badge::TrayState;

/// Window-layer implementation of [`Shell`].
struct TauriShell {
    app: AppHandle,
    channel: Mutex<Option<Channel<UiEvent>>>,
    tray: Mutex<Option<TrayIcon>>,
    /// Badge shown on the tray icon; read and written on the main thread only.
    tray_state: Arc<Mutex<TrayState>>,
    indicators: Mutex<Indicators>,
    alerter: Arc<Alerter>,
    /// Mention history (`mentions.jsonl`), written while `mentions_history` is on.
    mentions: Arc<mentions::Mentions>,
    mentions_on: AtomicBool,
}

/// Which unread indicators are on (preferences `tray_badge`, `title_unread_count`).
#[derive(Clone, Copy, PartialEq, Eq)]
struct Indicators {
    tray_badge: bool,
    title_count: bool,
}

impl From<&Prefs> for Indicators {
    fn from(p: &Prefs) -> Self {
        Indicators { tray_badge: p.tray_badge, title_count: p.title_unread_count }
    }
}

impl Shell for TauriShell {
    fn emit(&self, event: UiEvent) {
        if let Some(ch) = self.channel.lock().unwrap().as_ref() {
            let _ = ch.send(event);
        }
    }

    fn alert(&self, alert: Alert) {
        // D-Bus calls and process spawning block: keep them off the core's tasks. The thread
        // also waits for the notification's buttons; it holds no lock meanwhile.
        let alerter = self.alerter.clone();
        let app = self.app.clone();
        let buffer_id = alert.buffer_id;
        std::thread::spawn(move || alerter.alert(&alert, |action| notification_action(&app, buffer_id, action)));
    }

    fn unread_changed(&self, total: Hotlist) {
        let on = *self.indicators.lock().unwrap();
        let important = total.counts[1] + total.counts[2] + total.counts[3];
        let title = if on.title_count && important > 0 { format!("({important}) Blether") } else { "Blether".to_owned() };
        if let Some(w) = self.app.get_webview_window("main") {
            let _ = w.set_title(&title);
        }
        // Tray setters called off the main thread post to it and wait for the result, so no
        // lock may be held across them: the main thread takes `tray` itself (close requests,
        // `save_prefs` → `refresh_unread`), and waiting on it while holding one deadlocks the
        // app. The update runs on the main thread instead, without waiting, in call order.
        let Some(tray) = self.tray.lock().unwrap().clone() else { return };
        let tip = match (on.tray_badge, total.counts[3] + total.counts[2], important) {
            (false, ..) | (true, 0, 0) => "Blether".to_owned(),
            (true, 0, n) => format!("Blether — {n} unread"),
            (true, h, n) => format!("Blether — {n} unread, {h} for you"),
        };
        let state = if on.tray_badge { TrayState::from_counts(total.counts) } else { TrayState::Idle };
        let last = self.tray_state.clone();
        let app = self.app.clone();
        let _ = self.app.run_on_main_thread(move || {
            let _ = tray.set_tooltip(Some(&tip));
            let mut last = last.lock().unwrap();
            if *last != state {
                if let Some(icon) = app.default_window_icon() {
                    let rgba = tray_badge::with_badge(icon.rgba(), icon.width(), icon.height(), state);
                    let _ = tray.set_icon(Some(Image::new_owned(rgba, icon.width(), icon.height())));
                }
                *last = state;
            }
        });
    }

    fn mention(&self, mention: core::Mention) {
        if !self.mentions_on.load(Ordering::Relaxed) {
            return;
        }
        let log = self.mentions.clone();
        tauri::async_runtime::spawn_blocking(move || {
            if let Err(e) = log.append(&mention) {
                tracing::warn!("cannot keep a mention: {e}");
            }
        });
    }

    fn ssh_secret_saved(&self, profile_id: &str, saved: bool) {
        let Some(app) = self.app.try_state::<App>() else { return };
        let profile = {
            let mut settings = app.settings.lock().unwrap();
            let Some(p) = settings.profiles.iter_mut().find(|p| p.id == profile_id) else { return };
            if p.has_ssh_secret == saved {
                return;
            }
            p.has_ssh_secret = saved;
            let p = p.clone();
            if let Err(e) = settings.save() {
                tracing::warn!("saving settings failed: {e}");
            }
            p
        };
        self.emit(UiEvent::Profile { profile });
    }
}

/// The user chose an action in a notification (on the alert's thread).
fn notification_action(app: &AppHandle, buffer_id: BufferId, action: alerts::Action) {
    let Some(state) = app.try_state::<App>() else { return };
    match action {
        alerts::Action::Open => {
            state.shell.emit(UiEvent::OpenBuffer { buffer_id });
            show_main(app);
        }
        alerts::Action::MarkRead => {
            // Done here, so it works with the window hidden in the tray.
            let core = state.core.clone();
            let shell = state.shell.clone();
            tauri::async_runtime::spawn(async move {
                core.mark_read(buffer_id).await;
                core.reconcile_hotlist_soon();
                shell.emit(UiEvent::MarkRead { buffer_id });
            });
        }
    }
}

struct App {
    core: Arc<Core>,
    shell: Arc<TauriShell>,
    settings: Mutex<Settings>,
    /// Password typed for a profile that does not remember it: (profile id, password).
    /// Kept in memory for automatic reconnects; cleared on disconnect and gone on quit.
    session_password: Mutex<Option<(String, String)>>,
    /// Generation of the pending debounced settings save (see [`App::save_soon`]).
    save_generation: Arc<AtomicU64>,
    /// Watches `custom.css` while custom CSS is on.
    css_watcher: Mutex<Option<custom_css::Watcher>>,
    uploads: upload::Uploads,
    /// The UI is asking whether closing should keep Blether in the tray.
    asking_close: AtomicBool,
    /// Unsent text and sent lines per buffer (`drafts.json`).
    drafts: Arc<drafts::Drafts>,
    /// An `irc://` link Blether was started with, for the UI once it attaches.
    pending_link: Mutex<Option<irc_link::IrcLink>>,
    /// The local history file (G19).
    history: Arc<history::History>,
}

/// The history store a profile writes to when it connects: open if it keeps its history.
fn history_for(history: &history::History, profile: &Profile, days: u32) -> Option<Arc<blether_store::Store>> {
    if profile.history { history.open(days) } else { None }
}

/// Uploads are on (the commands refuse otherwise).
fn uploads_on(app: &App) -> Result<Prefs, String> {
    let prefs = app.settings.lock().unwrap().prefs.clone();
    if prefs.upload_target == crate::settings::UploadTarget::Off {
        return Err("uploads are turned off".into());
    }
    Ok(prefs)
}

/// `%XX` decoding (file names come percent-encoded in a header).
fn percent_decode(s: &str) -> String {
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
fn upload_prepare(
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

/// Hold a dropped or chosen file for upload.
#[tauri::command]
async fn upload_prepare_path(
    app: State<'_, App>,
    cache: State<'_, Arc<media::MediaCache>>,
    path: String,
) -> Result<upload::Prepared, String> {
    uploads_on(&app)?;
    let size = std::fs::metadata(&path).map_err(|e| format!("{path}: {e}"))?.len();
    if size > up1::MAX_BYTES as u64 {
        return Err(format!("the file is larger than {} MB", up1::MAX_BYTES / 1_000_000));
    }
    let bytes = tokio::fs::read(&path).await.map_err(|e| format!("{path}: {e}"))?;
    app.uploads.prepare(&cache, &path, None, bytes)
}

#[tauri::command]
fn upload_cancel(app: State<'_, App>, cache: State<'_, Arc<media::MediaCache>>, id: String) {
    app.uploads.cancel(&cache, &id);
}

#[tauri::command]
async fn upload_start(
    app: State<'_, App>,
    cache: State<'_, Arc<media::MediaCache>>,
    id: String,
) -> Result<upload::Uploaded, String> {
    let prefs = uploads_on(&app)?;
    app.uploads.start(&cache, &id, &prefs).await
}

#[tauri::command]
fn upload_history(app: State<'_, App>) -> Vec<upload::Record> {
    app.uploads.history()
}

#[tauri::command]
async fn upload_delete(app: State<'_, App>, ident: String) -> Result<(), String> {
    app.uploads.delete(&ident).await
}

/// Whether previews are on in a buffer (its override, else the global mode).
fn previews_on(settings: &Settings, profile: Option<&str>, buffer: &str) -> bool {
    let over = profile.and_then(|p| settings.media_overrides.get(p)).and_then(|m| m.get(buffer)).copied();
    over.unwrap_or(settings.prefs.media_previews != crate::settings::MediaMode::Off)
}

/// Fetch a preview the user asked for (or automatic mode did), for a link in `buffer`.
#[tauri::command]
async fn media_preview(
    app: State<'_, App>,
    media: State<'_, Arc<media::Media>>,
    buffer: String,
    kind: String,
    src: String,
) -> Result<media::Preview, String> {
    let profile = app.core.status().profile_id;
    let (max, own) = {
        let s = app.settings.lock().unwrap();
        if !previews_on(&s, profile.as_deref(), &buffer) {
            return Err("previews are off here".into());
        }
        (u64::from(s.prefs.media_max_mb) * 1_000_000, up1::Server::new(&s.prefs.upload_up1_server, &s.prefs.upload_up1_api_key))
    };
    media.preview(&kind, &src, max, &own).await
}

/// The bytes of an audio/video preview, for a `blob:` URL (WebKitGTK plays no custom
/// schemes). Raw response: an ArrayBuffer in the page.
#[tauri::command]
fn media_bytes(media: State<'_, Arc<media::Media>>, src: String) -> Result<tauri::ipc::Response, String> {
    let (_, bytes) = media.bytes(&src).ok_or("preview no longer cached")?;
    Ok(tauri::ipc::Response::new(bytes.to_vec()))
}

/// Previews on, off or as the global setting (`None`) in one buffer.
#[tauri::command]
fn set_media_override(app: State<'_, App>, profile_id: String, buffer: String, on: Option<bool>) -> Result<(), String> {
    let mut settings = app.settings.lock().unwrap();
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
}

/// Milliseconds since the Unix epoch.
fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

/// The mention history of a profile, oldest first (empty while it is not kept).
#[tauri::command]
async fn mentions(app: State<'_, App>, profile_id: String) -> Result<Vec<core::Mention>, String> {
    let (on, days) = {
        let p = &app.settings.lock().unwrap().prefs;
        (p.mentions_history, p.mentions_history_days)
    };
    if !on {
        return Ok(Vec::new());
    }
    let log = app.shell.mentions.clone();
    tauri::async_runtime::spawn_blocking(move || log.load(&profile_id, days, now_ms()))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

/// Delete a profile's mention history.
#[tauri::command]
async fn clear_mentions(app: State<'_, App>, profile_id: String) -> Result<(), String> {
    let log = app.shell.mentions.clone();
    tauri::async_runtime::spawn_blocking(move || log.clear(&profile_id)).await.map_err(|e| e.to_string())?.map_err(|e| e.to_string())
}

/// What the "Set up your IRC" form offers (G18): the networks, and the nick to suggest.
#[derive(serde::Serialize)]
struct IrcSetupInfo {
    presets: Vec<serde_json::Value>,
    nick: String,
}

#[tauri::command]
fn irc_setup_info() -> IrcSetupInfo {
    let presets = irc_setup::PRESETS
        .iter()
        .map(|p| serde_json::json!({ "key": p.key, "label": p.label, "host": p.host, "port": p.port }))
        .collect();
    let user = std::env::var("USER").unwrap_or_default();
    let nick: String = user.chars().filter(|c| c.is_ascii_alphanumeric() || "-_[]{}|^`".contains(*c)).take(16).collect();
    IrcSetupInfo { presets, nick }
}

/// Add or update an IRC network in the connected WeeChat and connect to it (G18). Returns the
/// server buffer's full name, whose welcome line (`irc_001`) the UI waits for.
#[tauri::command]
async fn setup_irc(app: State<'_, App>, form: irc_setup::IrcSetup) -> Result<String, String> {
    let server = format!("irc.server.{}", form.name);
    let commands = irc_setup::setup_commands(&form, app.core.has_buffer(&server))?;
    app.core.run_commands("core.weechat", &commands).await?;
    Ok(server)
}

/// Keep, or stop keeping, a profile's history on this computer (G19). Turning it off keeps
/// what is stored; [`delete_history`] deletes it.
#[tauri::command]
fn set_history(app: State<'_, App>, profile_id: String, on: bool) -> Result<Profile, String> {
    let (profile, days) = {
        let mut settings = app.settings.lock().unwrap();
        let p = settings.profiles.iter_mut().find(|p| p.id == profile_id).ok_or("no such profile")?;
        p.history = on;
        let profile = p.clone();
        settings.save().map_err(|e| e.to_string())?;
        (profile, settings.prefs.history_days)
    };
    if app.core.status().profile_id.as_deref() == Some(&profile_id) {
        app.core.set_history(history_for(&app.history, &profile, days));
    }
    Ok(profile)
}

/// Delete everything the history holds for a profile.
#[tauri::command]
async fn delete_history(app: State<'_, App>, profile_id: String) -> Result<(), String> {
    let days = app.settings.lock().unwrap().prefs.history_days;
    let Some(store) = app.history.existing(days) else { return Ok(()) };
    tauri::async_runtime::spawn_blocking(move || store.delete_profile(&profile_id))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

/// Write the profiles, pins, overrides, watched nicks and preferences to a file (G22),
/// never a secret.
#[tauri::command]
async fn export_settings(app: State<'_, App>, path: PathBuf) -> Result<(), String> {
    let file = settings_io::exported(&app.settings.lock().unwrap());
    let bytes = serde_json::to_vec_pretty(&file).map_err(|e| e.to_string())?;
    tauri::async_runtime::spawn_blocking(move || drafts::write_private(&path, &bytes))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

/// Whether Blether starts at login, and whether in the tray (G25): read from the autostart
/// entry, which the desktop's own settings can change too.
#[tauri::command]
async fn autostart_status() -> autostart::Autostart {
    autostart::status()
}

#[tauri::command]
async fn set_autostart(enabled: bool, tray: bool) -> Result<autostart::Autostart, String> {
    autostart::set(enabled, tray).map_err(|e| format!("{}: {e}", autostart::path().display()))
}

/// The profiles of a settings file, and which exist here, before importing it.
#[tauri::command]
fn import_preview(app: State<'_, App>, path: PathBuf) -> Result<Vec<settings_io::ImportProfile>, String> {
    let file = settings_io::read(&path)?;
    Ok(settings_io::preview(&app.settings.lock().unwrap(), &file))
}

/// Import a settings file (G22): new profiles are added, those in `replace` replaced, the
/// others kept; the preferences are replaced when `prefs`. Returns the settings now in use.
#[tauri::command]
fn import_settings(handle: AppHandle, app: State<'_, App>, path: PathBuf, replace: Vec<String>, prefs: bool) -> Result<Settings, String> {
    let file = settings_io::read(&path)?;
    let new_prefs = {
        let mut settings = app.settings.lock().unwrap();
        settings_io::merge(&mut settings, file, &replace, prefs);
        settings.save().map_err(|e| e.to_string())?;
        app.core.set_watch(settings.watch.clone());
        app.core.set_notify_overrides(settings.notify_overrides.clone());
        settings.prefs.clone()
    };
    if prefs {
        // As if chosen in Settings: the tray, sounds, CSS and the rest follow.
        save_prefs(handle, app.clone(), new_prefs)?;
    }
    Ok(app.settings.lock().unwrap().clone())
}

/// "This computer" was set up from Blether, or the offer skipped: don't offer it again.
#[tauri::command]
fn set_onboarded(app: State<'_, App>, profile_id: String) -> Result<Profile, String> {
    let mut settings = app.settings.lock().unwrap();
    let p = settings.profiles.iter_mut().find(|p| p.id == profile_id).ok_or("no such profile")?;
    p.onboarded = true;
    let profile = p.clone();
    settings.save().map_err(|e| e.to_string())?;
    Ok(profile)
}

/// The watched nicks of a profile (G17).
#[tauri::command]
fn set_watch(app: State<'_, App>, profile_id: String, nicks: Vec<String>) -> Result<(), String> {
    let all = {
        let mut settings = app.settings.lock().unwrap();
        let mut nicks: Vec<String> = nicks.into_iter().map(|n| n.trim().to_owned()).filter(|n| !n.is_empty()).collect();
        nicks.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
        if nicks.is_empty() {
            settings.watch.remove(&profile_id);
        } else {
            settings.watch.insert(profile_id, nicks);
        }
        settings.save().map_err(|e| e.to_string())?;
        settings.watch.clone()
    };
    app.core.set_watch(all);
    Ok(())
}

/// The Mentions view was opened: what came before is seen.
#[tauri::command]
fn set_mentions_seen(app: State<'_, App>, profile_id: String, date: i64) -> Result<(), String> {
    let mut settings = app.settings.lock().unwrap();
    settings.mentions_seen.insert(profile_id, date);
    settings.save().map_err(|e| e.to_string())
}

/// Notifications muted, always on, or as the global setting (`None`) in one buffer.
#[tauri::command]
fn set_notify_override(app: State<'_, App>, profile_id: String, buffer: String, value: Option<NotifyOverride>) -> Result<(), String> {
    let all = {
        let mut settings = app.settings.lock().unwrap();
        let map = settings.notify_overrides.entry(profile_id.clone()).or_default();
        match value {
            Some(v) => {
                map.insert(buffer, v);
            }
            None => {
                map.remove(&buffer);
            }
        }
        if map.is_empty() {
            settings.notify_overrides.remove(&profile_id);
        }
        settings.save().map_err(|e| e.to_string())?;
        settings.notify_overrides.clone()
    };
    app.core.set_notify_overrides(all);
    Ok(())
}

/// Start or stop watching `custom.css` to match the preference. The UI gets its contents as
/// the `custom-css` event on every change.
fn sync_css_watcher(handle: &AppHandle, slot: &Mutex<Option<custom_css::Watcher>>, on: bool) {
    let mut w = slot.lock().unwrap();
    if !on || custom_css::disabled_by_env() {
        *w = None;
    } else if w.is_none() {
        let h = handle.clone();
        match custom_css::Watcher::start(custom_css::path(), move |css| {
            let _ = h.emit("custom-css", css);
        }) {
            Ok(watcher) => *w = Some(watcher),
            Err(e) => tracing::warn!("cannot watch {}: {e}", custom_css::path().display()),
        }
    }
}

impl App {
    /// Save settings after 2 s without further changes (for frequent updates like the
    /// last viewed buffer).
    fn save_soon(&self, handle: AppHandle) {
        let generation = self.save_generation.fetch_add(1, Ordering::SeqCst) + 1;
        let current = self.save_generation.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(Duration::from_secs(2)).await;
            if current.load(Ordering::SeqCst) == generation {
                let app = handle.state::<App>();
                let settings = app.settings.lock().unwrap().clone();
                if let Err(e) = settings.save() {
                    tracing::warn!("saving settings failed: {e}");
                }
            }
        });
    }
}

/// The password to connect a profile with: typed now, typed earlier this session, or
/// remembered in the keyring. `None` means it must be asked for.
fn resolve_password(profile: &Profile, typed: Option<String>, session: &Mutex<Option<(String, String)>>) -> Option<String> {
    if let Some(pw) = typed.filter(|p| !p.is_empty()) {
        if remembers_password(profile) {
            if let Err(e) = secrets::set(&profile.id, Kind::Password, &pw) {
                tracing::warn!("cannot store password: {e}");
            }
        } else {
            *session.lock().unwrap() = Some((profile.id.clone(), pw.clone()));
        }
        return Some(pw);
    }
    if let Some((id, pw)) = session.lock().unwrap().as_ref()
        && *id == profile.id
    {
        return Some(pw.clone());
    }
    if remembers_password(profile) { secrets::get(&profile.id, Kind::Password) } else { None }
}

/// "This computer" passwords are generated by Blether and always kept.
fn remembers_password(profile: &Profile) -> bool {
    profile.remember_password || matches!(profile.target, Target::Managed { .. })
}

/// Buffers of a profile whose lines are fetched with the sync besides the first ones
/// (G24): the pinned ones and the one to reopen.
fn eager_names(settings: &Settings, profile_id: &str) -> Vec<String> {
    let mut names = settings.pins.get(profile_id).cloned().unwrap_or_default();
    if settings.prefs.restore_last_buffer
        && let Some(last) = settings.last_buffer.get(profile_id)
    {
        names.push(last.clone());
    }
    names
}

async fn connect_profile(core: &Arc<Core>, profile: &Profile, password: Option<String>, totp_code: Option<String>) -> Result<(), String> {
    match password {
        Some(pw) => core.connect(profile, core::credentials(profile, pw, totp_code)).await,
        None => {
            core.disconnect().await;
            core.fail(&profile.id, Problem::PasswordRequired);
            Ok(())
        }
    }
}

#[derive(Serialize)]
struct AttachInfo {
    status: Status,
    settings: Settings,
    /// An `irc://` link Blether was started with (given once).
    irc_link: Option<irc_link::IrcLink>,
}

#[tauri::command]
fn attach(app: State<'_, App>, channel: Channel<UiEvent>) -> AttachInfo {
    let status = app.core.status();
    let _ = channel.send(UiEvent::Status { status: status.clone() });
    let _ = channel.send(UiEvent::Delta { delta: app.core.snapshot() });
    for prompt in app.core.ssh_prompts() {
        let _ = channel.send(UiEvent::SshPrompt { prompt });
    }
    *app.shell.channel.lock().unwrap() = Some(channel);
    let irc_link = app.pending_link.lock().unwrap().take();
    AttachInfo { status, settings: app.settings.lock().unwrap().clone(), irc_link }
}

#[derive(Deserialize)]
struct ProfileInput {
    id: Option<String>,
    name: String,
    target: Target,
    #[serde(default = "yes")]
    remember_password: bool,
}

fn yes() -> bool {
    true
}

/// Keyring calls (D-Bus) can wait for the user to unlock the wallet: these commands run off
/// the main thread (`async`), and never hold the settings lock while they do.
#[tauri::command]
async fn save_profile(
    app: State<'_, App>,
    profile: ProfileInput,
    password: Option<String>,
    totp_secret: Option<String>,
    forget_ssh_secret: Option<bool>,
) -> Result<Profile, String> {
    let (id, existing) = {
        let settings = app.settings.lock().unwrap();
        let id = profile.id.unwrap_or_else(|| settings::random_token(9));
        let existing = settings.profile(&id).cloned();
        (id, existing)
    };
    let mut p = Profile {
        id: id.clone(),
        name: profile.name.trim().to_owned(),
        target: profile.target,
        has_totp_secret: existing.as_ref().is_some_and(|e| e.has_totp_secret),
        remember_password: profile.remember_password,
        has_ssh_secret: existing.as_ref().is_some_and(|e| e.has_ssh_secret),
        onboarded: existing.as_ref().is_some_and(|e| e.onboarded),
        history: existing.as_ref().is_some_and(|e| e.history),
    };
    // A proxy is checked here, so a typo shows in the form (empty: none).
    if let Target::Remote { proxy, .. } = &mut p.target {
        *proxy = proxy.as_deref().map(str::trim).filter(|x| !x.is_empty()).map(str::to_owned);
        if let Some(x) = proxy.as_deref() {
            weechat_api::Proxy::parse(x)?;
        }
    }
    // Keep a pinned certificate when the URL did not change.
    if let (Some(Profile { target: Target::Remote { url: old_url, pinned_cert: Some(pin), .. }, .. }), Target::Remote { url, pinned_cert, .. }) =
        (&existing, &mut p.target)
        && old_url == url
        && pinned_cert.is_none()
    {
        *pinned_cert = Some(pin.clone());
    }
    if !remembers_password(&p) {
        // Never written; any password stored earlier is removed.
        secrets::delete_kind(&id, Kind::Password);
    } else if let Some(pw) = password.filter(|p| !p.is_empty()) {
        secrets::set(&id, Kind::Password, &pw)?;
    }
    match totp_secret.as_deref().map(str::trim) {
        Some("") => {
            secrets::delete_kind(&id, Kind::TotpSecret);
            p.has_totp_secret = false;
        }
        Some(secret) => {
            weechat_api::auth::totp_code(secret, 0).map_err(|e| e.to_string())?;
            secrets::set(&id, Kind::TotpSecret, secret)?;
            p.has_totp_secret = true;
        }
        None => {}
    }
    if p.has_ssh_secret && (forget_ssh_secret == Some(true) || !matches!(p.target, Target::Ssh { .. })) {
        secrets::delete_kind(&id, Kind::SshPassword);
        secrets::delete_kind(&id, Kind::SshPassphrase);
        p.has_ssh_secret = false;
    }
    let mut settings = app.settings.lock().unwrap();
    // An SSH secret saved meanwhile (a connection in progress) stays known.
    if let Some(now) = settings.profile(&id)
        && !matches!(forget_ssh_secret, Some(true))
        && matches!(p.target, Target::Ssh { .. })
    {
        p.has_ssh_secret |= now.has_ssh_secret;
    }
    settings.upsert(p.clone());
    settings.save().map_err(|e| e.to_string())?;
    Ok(p)
}

#[tauri::command]
async fn delete_profile(app: State<'_, App>, id: String) -> Result<(), String> {
    {
        let mut settings = app.settings.lock().unwrap();
        settings.profiles.retain(|p| p.id != id);
        if settings.last_profile.as_deref() == Some(&id) {
            settings.last_profile = None;
        }
        settings.save().map_err(|e| e.to_string())?;
    }
    secrets::delete(&id);
    let days = app.settings.lock().unwrap().prefs.history_days;
    if let Some(store) = app.history.existing(days) {
        let _ = tauri::async_runtime::spawn_blocking(move || store.delete_profile(&id)).await;
    }
    Ok(())
}

/// The answer to [`UiEvent::CloseAsk`]: keep running in the tray (hide) or quit; `remember`
/// saves it as the `close_to_tray` setting. `None` (Esc) keeps the window open. Returns the
/// preferences as saved.
#[tauri::command]
fn close_choice(handle: AppHandle, app: State<'_, App>, keep: Option<bool>, remember: bool) -> Result<Prefs, String> {
    app.asking_close.store(false, Ordering::SeqCst);
    let prefs = {
        let mut settings = app.settings.lock().unwrap();
        if let (Some(keep), true) = (keep, remember) {
            settings.prefs.close_to_tray = keep;
            settings.prefs.close_to_tray_asked = true;
            settings.save().map_err(|e| e.to_string())?;
        }
        settings.prefs.clone()
    };
    match keep {
        Some(true) => {
            if let Some(w) = handle.get_webview_window("main") {
                let _ = w.hide();
            }
        }
        Some(false) => handle.exit(0),
        None => {}
    }
    Ok(prefs)
}

#[tauri::command]
fn save_prefs(handle: AppHandle, app: State<'_, App>, mut prefs: Prefs) -> Result<(), String> {
    {
        let stored = &app.settings.lock().unwrap().prefs;
        // A choice made in Settings, or one made earlier, means no need to ask on close.
        prefs.close_to_tray_asked |= stored.close_to_tray_asked || prefs.close_to_tray != stored.close_to_tray;
    }
    // Settings save on every change (each step of a slider): only touch the tray and the
    // title when what they show changed.
    let update_changed = {
        let stored = &app.settings.lock().unwrap().prefs;
        (stored.update_automatically, &stored.update_channel) != (prefs.update_automatically, &prefs.update_channel)
    };
    let indicators = Indicators::from(&prefs);
    let indicators_changed = std::mem::replace(&mut *app.shell.indicators.lock().unwrap(), indicators) != indicators;
    sync_css_watcher(&handle, &app.css_watcher, prefs.custom_css);
    if !prefs.upload_history {
        app.uploads.forget_all();
    }
    app.shell.mentions_on.store(prefs.mentions_history, Ordering::Relaxed);
    if app.settings.lock().unwrap().prefs.history_days != prefs.history_days {
        app.history.purge(prefs.history_days);
    }
    app.core.set_prefs(prefs.clone());
    if indicators_changed {
        app.core.refresh_unread();
    }
    let saved = {
        let mut settings = app.settings.lock().unwrap();
        settings.prefs = prefs;
        settings.save().map_err(|e| e.to_string())
    };
    if update_changed {
        updates::nudge(&handle);
    }
    saved
}

/// Whether to update, and the `update_channel` preference: copied out of the settings, whose
/// lock is never held while an update is checked or installed.
fn update_prefs(handle: &AppHandle) -> (bool, Option<String>) {
    let app = handle.state::<App>();
    let settings = app.settings.lock().unwrap();
    (settings.prefs.update_automatically, settings.prefs.update_channel.clone())
}

/// Self-update (updates.rs): how Blether was installed, its version and channel, and a
/// version waiting for a restart.
#[tauri::command]
fn update_status(handle: AppHandle, updates: State<'_, updates::Updates>) -> updates::Status {
    let (_, channel) = update_prefs(&handle);
    updates.status(&handle, channel.as_deref())
}

/// Checks the channel now (Settings → About → Check now): the version installed, or none
/// when up to date. Off the main thread: a check waits on the network.
#[tauri::command]
async fn update_check(handle: AppHandle) -> Result<Option<String>, String> {
    let (_, pref) = update_prefs(&handle);
    let updates = handle.state::<updates::Updates>();
    updates.check(&handle, updates.channel(pref.as_deref())).await
}

/// Restarts into the installed update.
#[tauri::command]
fn update_restart(handle: AppHandle) -> Result<(), String> {
    updates::restart(&handle)
}

/// Installed font families, for the font pickers.
#[tauri::command]
async fn list_fonts() -> Vec<String> {
    tauri::async_runtime::spawn_blocking(custom_css::list_fonts).await.unwrap_or_default()
}

#[derive(Serialize)]
struct CustomCss {
    /// Ignored for this run (`BLETHER_NO_CUSTOM_CSS`, `--no-custom-css`).
    disabled_by_env: bool,
    /// The style sheet, if it exists (and is not ignored).
    css: Option<String>,
}

/// The style sheet, for the UI to apply when custom CSS is on (it asks only then; the
/// preference may not be saved yet when it does).
#[tauri::command]
fn custom_css() -> CustomCss {
    let disabled_by_env = custom_css::disabled_by_env();
    CustomCss { disabled_by_env, css: (!disabled_by_env).then(|| custom_css::read(&custom_css::path())).flatten() }
}

/// Create `custom.css` from the template if needed and open it in the user's editor.
#[tauri::command]
fn edit_custom_css(handle: AppHandle) -> Result<String, String> {
    let path = custom_css::ensure(&custom_css::path()).map_err(|e| e.to_string())?;
    let shown = path.display().to_string();
    handle.opener().open_path(shown.clone(), None::<&str>).map_err(|e| e.to_string())?;
    Ok(shown)
}

/// Play the notification sound once (the settings' "Play" button).
#[tauri::command]
fn test_sound(mode: crate::settings::SoundMode, file: Option<String>) -> Result<(), String> {
    use crate::settings::SoundMode;
    let sound = match mode {
        SoundMode::Off => return Ok(()),
        SoundMode::Theme => Sound::Theme,
        SoundMode::File => Sound::File(file.filter(|f| !f.is_empty()).ok_or("choose a sound file first")?),
    };
    alerts::play_local(&sound).map_err(|e| format!("no sound player found (canberra-gtk-play, pw-play): {e}"))
}

/// Saved drafts and sent lines of a profile, by buffer full name (none while keeping them is
/// off).
#[tauri::command]
fn drafts(app: State<'_, App>, profile_id: String) -> drafts::ProfileDrafts {
    if !app.settings.lock().unwrap().prefs.keep_drafts {
        return drafts::ProfileDrafts::new();
    }
    app.drafts.get(&profile_id)
}

/// Replace a profile's saved drafts and sent lines (nothing is written while keeping them is
/// off). Off the main thread: it writes the file.
#[tauri::command]
async fn save_drafts(app: State<'_, App>, profile_id: String, entries: drafts::ProfileDrafts) -> Result<(), String> {
    if !app.settings.lock().unwrap().prefs.keep_drafts {
        return Ok(());
    }
    let d = app.drafts.clone();
    tauri::async_runtime::spawn_blocking(move || d.set(&profile_id, entries)).await.map_err(|e| e.to_string())?.map_err(|e| e.to_string())
}

/// Delete `drafts.json` (Settings → Messages).
#[tauri::command]
async fn delete_drafts(app: State<'_, App>) -> Result<(), String> {
    let d = app.drafts.clone();
    tauri::async_runtime::spawn_blocking(move || d.delete()).await.map_err(|e| e.to_string())?.map_err(|e| e.to_string())
}

/// Replace the pinned buffers (full names) of a profile.
#[tauri::command]
fn set_pins(app: State<'_, App>, profile_id: String, names: Vec<String>) -> Result<(), String> {
    let mut settings = app.settings.lock().unwrap();
    if names.is_empty() {
        settings.pins.remove(&profile_id);
    } else {
        settings.pins.insert(profile_id, names);
    }
    settings.save().map_err(|e| e.to_string())
}

#[tauri::command]
async fn connect(
    app: State<'_, App>,
    profile_id: String,
    totp_code: Option<String>,
    password: Option<String>,
) -> Result<(), String> {
    let profile = {
        let mut settings = app.settings.lock().unwrap();
        let p = settings.profile(&profile_id).cloned().ok_or("unknown profile")?;
        settings.last_profile = Some(profile_id.clone());
        let _ = settings.save();
        app.core.set_eager_names(eager_names(&settings, &profile_id));
        app.core.set_history(history_for(&app.history, &p, settings.prefs.history_days));
        p
    };
    let password = resolve_password(&profile, password, &app.session_password);
    connect_profile(&app.core, &profile, password, totp_code).await
}

/// The user's answer to an SSH password or passphrase pop-up; no `secret` cancels it.
#[tauri::command]
fn answer_ssh_prompt(app: State<'_, App>, id: u64, secret: Option<String>, save: bool) {
    app.core.answer_ssh_prompt(id, secret.map(|secret| ssh_login::SshAnswer { secret, save }));
}

#[tauri::command]
async fn disconnect(app: State<'_, App>) -> Result<(), String> {
    *app.session_password.lock().unwrap() = None;
    app.core.disconnect().await;
    Ok(())
}

/// Versions and scripts of the connected WeeChat (Settings → Connection).
#[tauri::command]
async fn connection_info(app: State<'_, App>) -> Result<ConnectionInfo, String> {
    app.core.connection_info().await
}

/// Reconnecting: try again now ("Reconnect now").
#[tauri::command]
async fn retry_now(app: State<'_, App>) -> Result<(), String> {
    app.core.retry_now().await;
    Ok(())
}

#[tauri::command]
async fn mark_all_read(app: State<'_, App>) -> Result<(), String> {
    app.core.mark_all_read().await
}

#[tauri::command]
async fn trust_certificate(app: State<'_, App>, profile_id: String, fingerprint: String) -> Result<(), String> {
    {
        let mut settings = app.settings.lock().unwrap();
        let p = settings.profiles.iter_mut().find(|p| p.id == profile_id).ok_or("unknown profile")?;
        match &mut p.target {
            Target::Remote { pinned_cert, .. } => *pinned_cert = Some(fingerprint),
            _ => return Err("not a TLS profile".into()),
        }
        settings.save().map_err(|e| e.to_string())?;
    }
    connect(app, profile_id, None, None).await
}

#[tauri::command]
async fn send_input(app: State<'_, App>, buffer_id: BufferId, text: String) -> Result<(), String> {
    app.core.send_input(buffer_id, &text).await
}

#[tauri::command]
async fn complete(app: State<'_, App>, buffer_id: BufferId, text: String, position: usize) -> Result<Completion, String> {
    app.core.complete(buffer_id, &text, position).await
}

#[tauri::command]
async fn load_more(app: State<'_, App>, buffer_id: BufferId) -> Result<bool, String> {
    app.core.load_more(buffer_id).await
}

/// Message search (G15) in one buffer or several.
#[tauri::command]
async fn search(app: State<'_, App>, buffer_ids: Vec<BufferId>, query: core::SearchQuery) -> Result<core::SearchResults, String> {
    app.core.search(buffer_ids, query).await
}

#[tauri::command]
async fn set_view(handle: AppHandle, app: State<'_, App>, buffer_id: Option<BufferId>, focused: bool) -> Result<(), String> {
    app.core.set_view(buffer_id, focused).await;
    // Remember the buffer for "Reopen last buffer", by full name (ids change on restart).
    let name = buffer_id.and_then(|id| app.core.buffer_name(id));
    if let (Some(name), Some(profile)) = (name, app.core.status().profile_id) {
        let changed = {
            let mut settings = app.settings.lock().unwrap();
            if settings.prefs.restore_last_buffer && settings.last_buffer.get(&profile) != Some(&name) {
                settings.last_buffer.insert(profile, name);
                true
            } else {
                false
            }
        };
        if changed {
            app.save_soon(handle);
        }
    }
    Ok(())
}

#[derive(Serialize)]
struct ManagedStatus {
    weechat_version: Option<String>,
    provisioned: bool,
    active: bool,
    dir: String,
    socket: String,
    unit_installed: bool,
}

#[tauri::command]
async fn managed_status() -> ManagedStatus {
    let m = Managed::default_location();
    ManagedStatus {
        weechat_version: headless::installed_version().await,
        provisioned: m.is_provisioned(),
        active: m.is_active().await,
        dir: m.dir.display().to_string(),
        socket: m.socket_path().display().to_string(),
        unit_installed: m.unit_path().is_file(),
    }
}

/// Create (or reuse) the managed local WeeChat and a profile for it.
#[tauri::command]
async fn managed_setup(app: State<'_, App>, autostart: bool) -> Result<Profile, String> {
    let m = Managed::default_location();
    let existing = app.settings.lock().unwrap().profiles.iter().find(|p| matches!(p.target, Target::Managed { .. })).cloned();
    let id = existing.as_ref().map_or_else(|| settings::random_token(9), |p| p.id.clone());
    let have_password = secrets::get(&id, Kind::Password).is_some();
    if !m.is_provisioned() || !have_password {
        if m.is_active().await {
            m.stop().await.map_err(|e| e.to_string())?;
        }
        let password = settings::random_token(24);
        m.provision(&password).await.map_err(|e| e.to_string())?;
        secrets::set(&id, Kind::Password, &password)?;
    }
    m.install_unit().await.map_err(|e| e.to_string())?;
    if autostart {
        m.enable_now().await.map_err(|e| e.to_string())?;
    } else {
        m.start().await.map_err(|e| e.to_string())?;
    }
    let profile = Profile {
        id,
        onboarded: existing.as_ref().is_some_and(|p| p.onboarded),
        history: existing.as_ref().is_some_and(|p| p.history),
        name: existing.map_or_else(|| "Local WeeChat".to_owned(), |p| p.name),
        target: Target::Managed { dir: None },
        has_totp_secret: false,
        remember_password: true,
        has_ssh_secret: false,
    };
    let mut settings = app.settings.lock().unwrap();
    settings.upsert(profile.clone());
    settings.save().map_err(|e| e.to_string())?;
    Ok(profile)
}

/// A second launch shows this window instead, and opens the `irc://` link it was given.
/// `BLETHER_INSTANCE` gives a separate instance name (tests run next to the user's own Blether).
fn single_instance() -> tauri::plugin::TauriPlugin<tauri::Wry> {
    let builder = tauri_plugin_single_instance::Builder::new().callback(|app, args, _cwd| {
        if let Some(link) = irc_link::link_in_args(args.iter().skip(1))
            && let Some(state) = app.try_state::<App>()
        {
            // Not attached yet (starting up): kept for the UI, as at a cold start.
            if state.shell.channel.lock().unwrap().is_some() {
                state.shell.emit(UiEvent::IrcLink { link });
            } else {
                *state.pending_link.lock().unwrap() = Some(link);
            }
        }
        show_main(app)
    });
    match std::env::var("BLETHER_INSTANCE").ok().filter(|i| !i.is_empty() && i.chars().all(|c| c.is_ascii_alphanumeric())) {
        Some(instance) => builder.dbus_id(format!("io.github.sekhnat.Blether.{instance}")).build(),
        None => builder.build(),
    }
}

fn build_tray(app: &AppHandle) -> tauri::Result<TrayIcon> {
    let show = MenuItem::with_id(app, "show", "Show Blether", true, None::<&str>)?;
    let read = MenuItem::with_id(app, "mark-all-read", "Mark all as read", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &read, &quit])?;
    let mut builder = TrayIconBuilder::with_id("main")
        .title("Blether")
        .tooltip("Blether")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "show" => show_main(app),
            // On the main thread here: the work goes to the async runtime.
            "mark-all-read" => {
                if let Some(state) = app.try_state::<App>() {
                    let core = state.core.clone();
                    tauri::async_runtime::spawn(async move {
                        if let Err(e) = core.mark_all_read().await {
                            tracing::warn!("mark all as read: {e}");
                        }
                    });
                }
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            // Left click (StatusNotifierItem Activate) toggles the window; right click is the menu.
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                let app = tray.app_handle();
                match app.get_webview_window("main") {
                    Some(w) if w.is_visible().unwrap_or(false) && w.is_focused().unwrap_or(false) => {
                        let _ = w.hide();
                    }
                    _ => show_main(app),
                }
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)
}

fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

/// The main window, created here rather than from the config so it gets a new-window
/// handler: links that embedded players open (target=_blank, window.open) go to the system
/// browser instead of nowhere. (No navigation filter: WebKitGTK reports the players' own
/// frame navigations to it too, and the app's links never navigate the main frame.)
/// `decorated` is false when the Cyber theme's window buttons replace the title bar, so the
/// title bar does not flash at startup. `visible` is false when started in the tray.
fn create_main_window(app: &AppHandle, decorated: bool, visible: bool) -> tauri::Result<()> {
    let config = app.config().app.windows.iter().find(|w| w.label == "main").cloned().expect("main window in tauri.conf.json");
    let opener = app.clone();
    tauri::WebviewWindowBuilder::from_config(app, &config)?
        .decorations(decorated)
        .visible(visible)
        .on_new_window(move |url, _features| {
            if matches!(url.scheme(), "http" | "https") {
                let _ = opener.opener().open_url(url.as_str(), None::<&str>);
            }
            tauri::webview::NewWindowResponse::Deny
        })
        .build()?;
    Ok(())
}

pub fn run() {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();

    let media_cache = Arc::new(media::MediaCache::default());
    tauri::Builder::default()
        .plugin(single_instance())
        .plugin(tauri_plugin_dialog::init())
        .manage(media_cache.clone())
        .manage(Arc::new(media::Media::new(media_cache, blether_net::Net::guarded())))
        // Media held or proxied by Blether (previews, upload thumbnails).
        .register_asynchronous_uri_scheme_protocol(media::SCHEME, |ctx, request, responder| {
            let media = ctx.app_handle().state::<Arc<media::Media>>();
            let range = request.headers().get("range").and_then(|v| v.to_str().ok());
            responder.respond(media.respond(request.uri().path(), range));
        })
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(updates::Updates::default())
        .setup(|app| {
            let handle = app.handle().clone();
            let settings = Settings::load();
            // Started at login with "Start in the tray" (G25): hidden until the tray icon is
            // clicked, or Blether is started again.
            let to_tray = std::env::args().skip(1).any(|a| a == autostart::TRAY_ARG);
            create_main_window(&handle, !settings.prefs.frameless(), !to_tray)?;
            let shell = Arc::new(TauriShell {
                app: handle.clone(),
                channel: Mutex::new(None),
                tray: Mutex::new(None),
                tray_state: Arc::new(Mutex::new(TrayState::Idle)),
                indicators: Mutex::new(Indicators::from(&settings.prefs)),
                alerter: Arc::new(Alerter::default()),
                mentions: Arc::new(mentions::Mentions::open(mentions::path(), settings.prefs.mentions_history_days, now_ms())),
                mentions_on: AtomicBool::new(settings.prefs.mentions_history),
            });
            match build_tray(&handle) {
                Ok(tray) => *shell.tray.lock().unwrap() = Some(tray),
                Err(e) => {
                    tracing::warn!("no system tray: {e}");
                    // Never hidden with no tray icon to bring the window back.
                    if to_tray {
                        show_main(&handle);
                    }
                }
            }
            let core = Core::new(shell.clone(), settings.prefs.clone());
            core.set_notify_overrides(settings.notify_overrides.clone());
            core.set_watch(settings.watch.clone());

            // Connect to the last used profile on startup, unless turned off. A profile that
            // does not remember its password is never connected automatically: its password
            // prompt is shown instead.
            let last = settings.last_profile.as_ref().and_then(|id| settings.profile(id)).cloned();
            let history = Arc::new(history::History::new(history::path()));
            if let Some(profile) = last.filter(|_| settings.prefs.connect_on_launch) {
                core.set_eager_names(eager_names(&settings, &profile.id));
                core.set_history(history_for(&history, &profile, settings.prefs.history_days));
                let core = core.clone();
                tauri::async_runtime::spawn(async move {
                    let password = if remembers_password(&profile) { secrets::get(&profile.id, Kind::Password) } else { None };
                    let _ = connect_profile(&core, &profile, password, None).await;
                });
            }
            app.manage(App {
                core,
                shell,
                settings: Mutex::new(settings),
                session_password: Mutex::new(None),
                save_generation: Arc::new(AtomicU64::new(0)),
                css_watcher: Mutex::new(None),
                uploads: upload::Uploads::new(settings::dir().join("uploads.json")),
                asking_close: AtomicBool::new(false),
                drafts: Arc::new(drafts::Drafts::load(drafts::path())),
                pending_link: Mutex::new(irc_link::link_in_args(std::env::args().skip(1))),
                history,
            });
            // Old lines leave the history once a day too, for sessions that last.
            let daily = handle.clone();
            tauri::async_runtime::spawn(async move {
                loop {
                    tokio::time::sleep(Duration::from_secs(24 * 3600)).await;
                    let app = daily.state::<App>();
                    let days = app.settings.lock().unwrap().prefs.history_days;
                    app.history.purge(days);
                }
            });
            let app_state = app.state::<App>();
            let css_on = app_state.settings.lock().unwrap().prefs.custom_css;
            sync_css_watcher(&handle, &app_state.css_watcher, css_on);
            updates::start(handle.clone(), update_prefs);
            tauri::async_runtime::spawn_blocking(|| {
                if let Err(e) = autostart::refresh() {
                    tracing::warn!("autostart entry: {e}");
                }
            });
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                // Closed while still starting up: nothing to ask, just close.
                let Some(app) = window.app_handle().try_state::<App>() else { return };
                if app.shell.tray.lock().unwrap().is_none() {
                    return;
                }
                let (to_tray, asked) = {
                    let prefs = &app.settings.lock().unwrap().prefs;
                    (prefs.close_to_tray, prefs.close_to_tray_asked)
                };
                if to_tray {
                    api.prevent_close();
                    let _ = window.hide();
                } else if !asked
                    && app.shell.channel.lock().unwrap().is_some()
                    // Closing again while asked quits: a stuck UI never keeps the window open.
                    && !app.asking_close.swap(true, Ordering::SeqCst)
                {
                    api.prevent_close();
                    app.shell.emit(UiEvent::CloseAsk);
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            attach,
            update_status,
            update_check,
            update_restart,
            save_profile,
            delete_profile,
            save_prefs,
            close_choice,
            set_pins,
            drafts,
            save_drafts,
            delete_drafts,
            test_sound,
            list_fonts,
            custom_css,
            edit_custom_css,
            upload_prepare,
            upload_prepare_path,
            upload_cancel,
            upload_start,
            upload_history,
            upload_delete,
            media_preview,
            media_bytes,
            set_media_override,
            set_notify_override,
            mentions,
            clear_mentions,
            search,
            set_watch,
            irc_setup_info,
            setup_irc,
            set_onboarded,
            set_history,
            delete_history,
            export_settings,
            import_preview,
            import_settings,
            autostart_status,
            set_autostart,
            set_mentions_seen,
            connect,
            disconnect,
            connection_info,
            retry_now,
            answer_ssh_prompt,
            trust_certificate,
            send_input,
            complete,
            load_more,
            set_view,
            mark_all_read,
            managed_status,
            managed_setup,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Blether");
}
