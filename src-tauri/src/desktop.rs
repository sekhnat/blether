//! The desktop shell (Linux): tray, close to tray, one instance per session, the window
//! frame, autostart, self-update, sounds, fonts, custom CSS editing and the managed local
//! WeeChat. Android has none of these (see `mobile.rs`).

use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use serde::Serialize;
use tauri::image::Image;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, State, Window, WindowEvent};
use tauri_plugin_opener::OpenerExt;
use weechat_local::headless::{self, Managed};
use weechat_model::Hotlist;

use crate::core::{Sound, UiEvent};
use crate::secrets::Kind;
use crate::settings::{self, Prefs, Profile, Settings, Target};
use crate::tray_badge::{self, TrayState};
use crate::{alerts, autostart, custom_css, irc_link, secrets, updates, App, TauriShell, show_main};

/// The tray icon and the badge it shows.
pub(crate) struct Tray {
    icon: Mutex<Option<TrayIcon>>,
    /// Badge shown on the tray icon; read and written on the main thread only.
    state: Arc<Mutex<TrayState>>,
}

impl Default for Tray {
    fn default() -> Self {
        Tray { icon: Mutex::new(None), state: Arc::new(Mutex::new(TrayState::Idle)) }
    }
}

impl Tray {
    /// Whether there is a tray icon (to bring a hidden window back).
    pub(crate) fn exists(&self) -> bool {
        self.icon.lock().unwrap().is_some()
    }
}

/// Unread counts changed: the window title and the tray icon's tooltip and badge.
pub(crate) fn unread_changed(shell: &TauriShell, total: Hotlist) {
    let on = *shell.indicators.lock().unwrap();
    let important = total.counts[1] + total.counts[2] + total.counts[3];
    let title = if on.title_count && important > 0 { format!("({important}) Blether") } else { "Blether".to_owned() };
    if let Some(w) = shell.app.get_webview_window("main") {
        let _ = w.set_title(&title);
    }
    // Tray setters called off the main thread post to it and wait for the result, so no
    // lock may be held across them: the main thread takes `tray` itself (close requests,
    // `save_prefs` → `refresh_unread`), and waiting on it while holding one deadlocks the
    // app. The update runs on the main thread instead, without waiting, in call order.
    let Some(tray) = shell.tray.icon.lock().unwrap().clone() else { return };
    let tip = match (on.tray_badge, total.counts[3] + total.counts[2], important) {
        (false, ..) | (true, 0, 0) => "Blether".to_owned(),
        (true, 0, n) => format!("Blether — {n} unread"),
        (true, h, n) => format!("Blether — {n} unread, {h} for you"),
    };
    let state = if on.tray_badge { TrayState::from_counts(total.counts) } else { TrayState::Idle };
    let last = shell.tray.state.clone();
    let _ = shell.app.run_on_main_thread(move || {
        let _ = tray.set_tooltip(Some(&tip));
        let mut last = last.lock().unwrap();
        if *last != state {
            let icon = tray_image();
            let rgba = tray_badge::with_badge(icon.rgba(), icon.width(), icon.height(), state);
            let _ = tray.set_icon(Some(Image::new_owned(rgba, icon.width(), icon.height())));
            *last = state;
        }
    });
}

/// Before the app's state exists: the main window (hidden when started in the tray). Returns
/// whether it was started in the tray.
pub(crate) fn create_window(handle: &AppHandle, settings: &Settings) -> tauri::Result<bool> {
    // Started at login with "Start in the tray" (G25): hidden until the tray icon is
    // clicked, or Blether is started again.
    let to_tray = std::env::args().skip(1).any(|a| a == autostart::TRAY_ARG);
    create_main_window(handle, !settings.prefs.frameless(), !to_tray)?;
    Ok(to_tray)
}

/// The tray icon, for the shell.
pub(crate) fn tray(handle: &AppHandle, to_tray: bool) -> Tray {
    let tray = Tray::default();
    match build_tray(handle) {
        Ok(icon) => *tray.icon.lock().unwrap() = Some(icon),
        Err(e) => {
            tracing::warn!("no system tray: {e}");
            // Never hidden with no tray icon to bring the window back.
            if to_tray {
                show_main(handle);
            }
        }
    }
    tray
}

/// Once the app's state exists: self-update and the autostart entry.
pub(crate) fn started(handle: &AppHandle) {
    updates::start(handle.clone(), update_prefs);
    tauri::async_runtime::spawn_blocking(|| {
        if let Err(e) = autostart::refresh() {
            tracing::warn!("autostart entry: {e}");
        }
    });
}

/// Closing the window: keep running in the tray, ask whether to, or quit.
pub(crate) fn on_window_event(window: &Window, event: &WindowEvent) {
    // Files dropped on the window count as chosen (the page then asks to upload one).
    if let WindowEvent::DragDrop(tauri::DragDropEvent::Drop { paths, .. }) = event
        && let Some(chosen) = window.app_handle().try_state::<crate::chosen::Chosen>()
    {
        for p in paths {
            chosen.allow(p.display().to_string());
        }
    }
    if let WindowEvent::CloseRequested { api, .. } = event {
        // Closed while still starting up: nothing to ask, just close.
        let Some(app) = window.app_handle().try_state::<App>() else { return };
        if !app.shell.tray.exists() {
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
}

/// Whether Blether starts at login, and whether in the tray (G25): read from the autostart
/// entry, which the desktop's own settings can change too.
#[tauri::command]
pub(crate) async fn autostart_status() -> autostart::Autostart {
    autostart::status()
}

#[tauri::command]
pub(crate) async fn set_autostart(enabled: bool, tray: bool) -> Result<autostart::Autostart, String> {
    autostart::set(enabled, tray).map_err(|e| format!("{}: {e}", autostart::path().display()))
}


/// The answer to [`UiEvent::CloseAsk`]: keep running in the tray (hide) or quit; `remember`
/// saves it as the `close_to_tray` setting. `None` (Esc) keeps the window open. Returns the
/// preferences as saved.
#[tauri::command]
pub(crate) async fn close_choice(handle: AppHandle, keep: Option<bool>, remember: bool) -> Result<Prefs, String> {
    let prefs = crate::commands::blocking(&handle, move |app| {
        app.asking_close.store(false, Ordering::SeqCst);
        let mut settings = app.settings.lock().unwrap();
        if let (Some(keep), true) = (keep, remember) {
            settings.prefs.close_to_tray = keep;
            settings.prefs.close_to_tray_asked = true;
            settings.save().map_err(|e| e.to_string())?;
        }
        Ok::<_, String>(settings.prefs.clone())
    })
    .await??;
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
pub(crate) fn update_status(handle: AppHandle, updates: State<'_, updates::Updates>) -> updates::Status {
    let (_, channel) = update_prefs(&handle);
    updates.status(&handle, channel.as_deref())
}

/// Checks the channel now (Settings → About → Check now): the version installed, or none
/// when up to date. Off the main thread: a check waits on the network.
#[tauri::command]
pub(crate) async fn update_check(handle: AppHandle) -> Result<Option<String>, String> {
    let (_, pref) = update_prefs(&handle);
    let updates = handle.state::<updates::Updates>();
    updates.check(&handle, updates.channel(pref.as_deref())).await
}

/// Restarts into the installed update.
#[tauri::command]
pub(crate) fn update_restart(handle: AppHandle) -> Result<(), String> {
    updates::restart(&handle)
}

/// Installed font families, for the font pickers.
#[tauri::command]
pub(crate) async fn list_fonts() -> Vec<String> {
    tauri::async_runtime::spawn_blocking(custom_css::list_fonts).await.unwrap_or_default()
}


/// Create `custom.css` from the template if needed and open it in the user's editor.
#[tauri::command]
pub(crate) fn edit_custom_css(handle: AppHandle) -> Result<String, String> {
    let path = custom_css::ensure(&custom_css::path()).map_err(|e| e.to_string())?;
    let shown = path.display().to_string();
    handle.opener().open_path(shown.clone(), None::<&str>).map_err(|e| e.to_string())?;
    Ok(shown)
}

/// Play the notification sound once (the settings' "Play" button).
#[tauri::command]
pub(crate) fn test_sound(mode: crate::settings::SoundMode, file: Option<String>) -> Result<(), String> {
    use crate::settings::SoundMode;
    let sound = match mode {
        SoundMode::Off => return Ok(()),
        SoundMode::Theme => Sound::Theme,
        SoundMode::File => Sound::File(file.filter(|f| !f.is_empty()).ok_or("choose a sound file first")?),
    };
    alerts::play_local(&sound).map_err(|e| format!("no sound player found (canberra-gtk-play, pw-play): {e}"))
}


#[derive(Serialize)]
pub(crate) struct ManagedStatus {
    /// `weechat-headless --version`: the version installed, which a restart runs.
    weechat_version: Option<String>,
    provisioned: bool,
    active: bool,
    /// Started at login (`systemctl --user is-enabled`).
    enabled: bool,
    /// When it last started (seconds since the epoch), while it runs.
    since: Option<i64>,
    dir: String,
    socket: String,
    unit: String,
    unit_installed: bool,
}

#[tauri::command]
pub(crate) async fn managed_status() -> ManagedStatus {
    let m = Managed::default_location();
    ManagedStatus {
        weechat_version: headless::installed_version().await,
        provisioned: m.is_provisioned(),
        active: m.is_active().await,
        enabled: m.is_enabled().await,
        since: m.active_since().await,
        dir: m.dir.display().to_string(),
        socket: m.socket_path().display().to_string(),
        unit: m.unit.clone(),
        unit_installed: m.unit_path().is_file(),
    }
}

/// Start, stop or restart the built-in WeeChat, or have it start at login or not. A restart
/// is WeeChat's `/upgrade` while Blether is connected to it (WeeChat runs the version installed
/// now and keeps its IRC connections), else systemd's. Blether disconnects before a stop (or
/// it would start WeeChat again to reconnect) and connects again after a start (the page).
#[tauri::command]
pub(crate) async fn managed_service(app: State<'_, App>, action: String) -> Result<ManagedStatus, String> {
    let m = Managed::default_location();
    match action.as_str() {
        "start" => m.start().await.map_err(|e| e.to_string())?,
        "stop" => m.stop().await.map_err(|e| e.to_string())?,
        "enable" => m.set_enabled(true).await.map_err(|e| e.to_string())?,
        "disable" => m.set_enabled(false).await.map_err(|e| e.to_string())?,
        "restart" => {
            let managed: Vec<String> = app
                .settings
                .lock()
                .unwrap()
                .profiles
                .iter()
                .filter(|p| matches!(p.target, Target::Managed { .. }))
                .map(|p| p.id.clone())
                .collect();
            let connected = managed
                .iter()
                .filter_map(|id| app.conns.get(id))
                .find(|c| c.status().state == crate::core::ConnState::Connected);
            match connected {
                Some(core) => core.run_commands("core.weechat", &["/upgrade".into()]).await?,
                None => m.restart().await.map_err(|e| e.to_string())?,
            }
        }
        other => return Err(format!("unknown action {other}")),
    }
    Ok(managed_status().await)
}

/// The last lines of the built-in WeeChat's journal.
#[tauri::command]
pub(crate) async fn managed_log() -> Result<String, String> {
    Managed::default_location().journal(200).await.map_err(|e| e.to_string())
}

/// Create (or reuse) the managed local WeeChat and a profile for it.
#[tauri::command]
pub(crate) async fn managed_setup(handle: AppHandle, app: State<'_, App>, autostart: bool) -> Result<Profile, String> {
    let m = Managed::default_location();
    let existing = app.settings.lock().unwrap().profiles.iter().find(|p| matches!(p.target, Target::Managed { .. })).cloned();
    let id = existing.as_ref().map_or_else(|| settings::random_token(9), |p| p.id.clone());
    // The keyring may wait for an unlock: not on an async worker.
    let key = id.clone();
    let have_password = tauri::async_runtime::spawn_blocking(move || secrets::get(&key, Kind::Password).is_some()).await.map_err(|e| e.to_string())?;
    if !m.is_provisioned() || !have_password {
        if m.is_active().await {
            m.stop().await.map_err(|e| e.to_string())?;
        }
        let password = settings::random_token(24);
        m.provision(&password).await.map_err(|e| e.to_string())?;
        let key = id.clone();
        tauri::async_runtime::spawn_blocking(move || secrets::set(&key, Kind::Password, &password)).await.map_err(|e| e.to_string())??;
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
        has_secure_passphrase: existing.as_ref().is_some_and(|p| p.has_secure_passphrase),
        name: existing.map_or_else(|| "Built-in WeeChat".to_owned(), |p| p.name),
        target: Target::Managed { dir: None },
        has_totp_secret: false,
        remember_password: true,
        has_ssh_secret: false,
    };
    let saved = profile.clone();
    crate::commands::blocking(&handle, move |app| {
        let mut settings = app.settings.lock().unwrap();
        settings.upsert(saved);
        settings.save().map_err(|e| e.to_string())
    })
    .await??;
    Ok(profile)
}

/// A second launch shows this window instead, and opens the `irc://` link it was given.
/// `BLETHER_INSTANCE` gives a separate instance name (tests run next to the user's own Blether).
pub(crate) fn single_instance() -> tauri::plugin::TauriPlugin<tauri::Wry> {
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
    let builder = TrayIconBuilder::with_id("main")
        .title("Blether")
        .tooltip("Blether")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "show" => show_main(app),
            // On the main thread here: the work goes to the async runtime.
            "mark-all-read" => {
                if let Some(state) = app.try_state::<App>() {
                    let conns = state.conns.clone();
                    tauri::async_runtime::spawn(async move {
                        if let Err(e) = conns.mark_all_read().await {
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
    builder.icon(tray_image()).build(app)
}

/// The tray's icon: the app icon's bolder small variant (assets/icon-small.svg, rendered
/// by scripts/icons.sh), which stays legible at panel sizes.
fn tray_image() -> Image<'static> {
    Image::from_bytes(include_bytes!("../icons/tray.png")).expect("icons/tray.png is a PNG")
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


#[cfg(test)]
mod tests {
    #[test]
    fn tray_image_decodes() {
        let icon = super::tray_image();
        assert_eq!((icon.width(), icon.height()), (64, 64));
        assert_eq!(icon.rgba().len(), 64 * 64 * 4);
    }
}
