//! Blether — Tauri shell around [`core::Core`].

pub mod core;
pub mod secrets;
pub mod settings;
mod tray_badge;

use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use tauri::ipc::Channel;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use tauri::image::Image;
use tauri::{AppHandle, Manager, State, WindowEvent};
use tauri_plugin_notification::NotificationExt;
use weechat_api::{BufferId, Completion};
use weechat_local::headless::{self, Managed};
use weechat_model::Hotlist;

use crate::core::{Core, Shell, Status, UiEvent};
use crate::secrets::Kind;
use crate::settings::{Prefs, Profile, Settings, Target};
use crate::tray_badge::TrayState;

/// Window-layer implementation of [`Shell`].
struct TauriShell {
    app: AppHandle,
    channel: Mutex<Option<Channel<UiEvent>>>,
    tray: Mutex<Option<TrayIcon>>,
    tray_state: Mutex<TrayState>,
}

impl Shell for TauriShell {
    fn emit(&self, event: UiEvent) {
        if let Some(ch) = self.channel.lock().unwrap().as_ref() {
            let _ = ch.send(event);
        }
    }

    fn notify(&self, title: &str, body: &str, _buffer_id: BufferId) {
        if let Err(e) = self.app.notification().builder().title(title).body(body).show() {
            tracing::warn!("notification failed: {e}");
        }
    }

    fn unread_changed(&self, total: Hotlist) {
        let important = total.counts[1] + total.counts[2] + total.counts[3];
        let title = if important > 0 { format!("({important}) Blether") } else { "Blether".to_owned() };
        if let Some(w) = self.app.get_webview_window("main") {
            let _ = w.set_title(&title);
        }
        if let Some(tray) = self.tray.lock().unwrap().as_ref() {
            let tip = match (total.counts[3] + total.counts[2], important) {
                (0, 0) => "Blether".to_owned(),
                (0, n) => format!("Blether — {n} unread"),
                (h, n) => format!("Blether — {n} unread, {h} for you"),
            };
            let _ = tray.set_tooltip(Some(&tip));
            let state = TrayState::from_counts(total.counts);
            let mut last = self.tray_state.lock().unwrap();
            if *last != state {
                if let Some(icon) = self.app.default_window_icon() {
                    let rgba = tray_badge::with_badge(icon.rgba(), icon.width(), icon.height(), state);
                    let _ = tray.set_icon(Some(Image::new_owned(rgba, icon.width(), icon.height())));
                }
                *last = state;
            }
        }
    }
}

struct App {
    core: Arc<Core>,
    shell: Arc<TauriShell>,
    settings: Mutex<Settings>,
}

#[derive(Serialize)]
struct AttachInfo {
    status: Status,
    settings: Settings,
}

#[tauri::command]
fn attach(app: State<'_, App>, channel: Channel<UiEvent>) -> AttachInfo {
    let status = app.core.status();
    let _ = channel.send(UiEvent::Status { status: status.clone() });
    let _ = channel.send(UiEvent::Delta { delta: app.core.snapshot() });
    *app.shell.channel.lock().unwrap() = Some(channel);
    AttachInfo { status, settings: app.settings.lock().unwrap().clone() }
}

#[derive(Deserialize)]
struct ProfileInput {
    id: Option<String>,
    name: String,
    target: Target,
}

#[tauri::command]
fn save_profile(
    app: State<'_, App>,
    profile: ProfileInput,
    password: Option<String>,
    totp_secret: Option<String>,
) -> Result<Profile, String> {
    let mut settings = app.settings.lock().unwrap();
    let id = profile.id.unwrap_or_else(|| settings::random_token(9));
    let existing = settings.profile(&id).cloned();
    let mut p = Profile {
        id: id.clone(),
        name: profile.name.trim().to_owned(),
        target: profile.target,
        has_totp_secret: existing.as_ref().is_some_and(|e| e.has_totp_secret),
    };
    // Keep a pinned certificate when the URL did not change.
    if let (Some(Profile { target: Target::Remote { url: old_url, pinned_cert: Some(pin) }, .. }), Target::Remote { url, pinned_cert }) =
        (&existing, &mut p.target)
        && old_url == url
        && pinned_cert.is_none()
    {
        *pinned_cert = Some(pin.clone());
    }
    if let Some(pw) = password.filter(|p| !p.is_empty()) {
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
    settings.upsert(p.clone());
    settings.save().map_err(|e| e.to_string())?;
    Ok(p)
}

#[tauri::command]
fn delete_profile(app: State<'_, App>, id: String) -> Result<(), String> {
    let mut settings = app.settings.lock().unwrap();
    settings.profiles.retain(|p| p.id != id);
    if settings.last_profile.as_deref() == Some(&id) {
        settings.last_profile = None;
    }
    secrets::delete(&id);
    settings.save().map_err(|e| e.to_string())
}

#[tauri::command]
fn save_prefs(app: State<'_, App>, prefs: Prefs) -> Result<(), String> {
    app.core.set_prefs(prefs.clone());
    let mut settings = app.settings.lock().unwrap();
    settings.prefs = prefs;
    settings.save().map_err(|e| e.to_string())
}

#[tauri::command]
async fn connect(app: State<'_, App>, profile_id: String, totp_code: Option<String>) -> Result<(), String> {
    let profile = {
        let mut settings = app.settings.lock().unwrap();
        let p = settings.profile(&profile_id).cloned().ok_or("unknown profile")?;
        settings.last_profile = Some(profile_id.clone());
        let _ = settings.save();
        p
    };
    let password = secrets::get(&profile.id, Kind::Password).unwrap_or_default();
    app.core.connect(&profile, core::credentials(&profile, password, totp_code)).await
}

#[tauri::command]
async fn disconnect(app: State<'_, App>) -> Result<(), String> {
    app.core.disconnect().await;
    Ok(())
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
    connect(app, profile_id, None).await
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

#[tauri::command]
async fn set_view(app: State<'_, App>, buffer_id: Option<BufferId>, focused: bool) -> Result<(), String> {
    app.core.set_view(buffer_id, focused).await;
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
        name: existing.map_or_else(|| "Local WeeChat".to_owned(), |p| p.name),
        target: Target::Managed { dir: None },
        has_totp_secret: false,
    };
    let mut settings = app.settings.lock().unwrap();
    settings.upsert(profile.clone());
    settings.save().map_err(|e| e.to_string())?;
    Ok(profile)
}

fn build_tray(app: &AppHandle) -> tauri::Result<TrayIcon> {
    let show = MenuItem::with_id(app, "show", "Show Blether", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &quit])?;
    let mut builder = TrayIconBuilder::with_id("main")
        .tooltip("Blether")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "show" => show_main(app),
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                show_main(tray.app_handle());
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

pub fn run() {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();

    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| show_main(app)))
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let handle = app.handle().clone();
            let settings = Settings::load();
            let shell = Arc::new(TauriShell {
                app: handle.clone(),
                channel: Mutex::new(None),
                tray: Mutex::new(None),
                tray_state: Mutex::new(TrayState::Idle),
            });
            match build_tray(&handle) {
                Ok(tray) => *shell.tray.lock().unwrap() = Some(tray),
                Err(e) => tracing::warn!("no system tray: {e}"),
            }
            let core = Core::new(shell.clone(), settings.prefs.clone());

            // Reconnect to the last used profile on startup.
            if let Some(profile) = settings.last_profile.as_ref().and_then(|id| settings.profile(id)).cloned() {
                let core = core.clone();
                tauri::async_runtime::spawn(async move {
                    let password = secrets::get(&profile.id, Kind::Password).unwrap_or_default();
                    let _ = core.connect(&profile, core::credentials(&profile, password, None)).await;
                });
            }
            app.manage(App { core, shell, settings: Mutex::new(settings) });
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                let app = window.app_handle().state::<App>();
                let to_tray = app.settings.lock().unwrap().prefs.close_to_tray && app.shell.tray.lock().unwrap().is_some();
                if to_tray {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            attach,
            save_profile,
            delete_profile,
            save_prefs,
            connect,
            disconnect,
            trust_certificate,
            send_input,
            complete,
            load_more,
            set_view,
            managed_status,
            managed_setup,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Blether");
}
