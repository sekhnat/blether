pub mod admin;
pub mod alerted;
mod alerts;
#[cfg(desktop)]
mod autostart;
#[cfg(any(mobile, test))]
mod bounded;
mod chosen;
mod commands;
pub mod connections;
pub mod core;
mod custom_css;
#[cfg(desktop)]
mod desktop;
pub mod drafts;
pub mod history;
pub mod irc_link;
pub mod irc_setup;
pub mod media;
pub mod mentions;
#[cfg(mobile)]
mod mobile;
#[cfg(any(mobile, test))]
mod off_screen;
#[cfg(any(mobile, test))]
mod ordered;
pub mod push;
#[cfg(any(mobile, test))]
mod read_notices;
#[cfg(any(mobile, test))]
mod runtime;
pub mod saved;
pub mod upload;
mod util;
use util::now_ms;
pub mod profiles;
pub mod secrets;
pub mod settings;
pub mod settings_io;
pub mod ssh_login;
#[cfg(desktop)]
mod tray_badge;
mod update_channel;
#[cfg(desktop)]
mod updates;
pub mod watch;

use parking_lot::Mutex;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use serde::Serialize;
use tauri::ipc::Channel;
use tauri::{AppHandle, Emitter, Manager, State};
use weechat_api::{BufferId, Completion};
use weechat_model::Hotlist;

#[cfg(desktop)]
use crate::alerts::Alerter;
use crate::commands::{admin::*, connection::*, manage::*, media::*, settings::*, uploads::*};
use crate::connections::{Connections, Hub};
use crate::core::{Alert, ConnectionInfo, Core, PageEvent, Problem, Status, UiEvent};
use crate::secrets::Kind;
use crate::settings::{NotifyOverride, Prefs, Profile, Settings, Target};

/// The window layer, which every connection reports to ([`Hub`]).
struct TauriShell {
    #[cfg(desktop)]
    app: AppHandle,
    /// Set once Tauri runs: on Android the core may start before it, when the phone starts
    /// (connect on boot, [`mobile::boot_connect`]).
    #[cfg(mobile)]
    app: std::sync::OnceLock<AppHandle>,
    channel: Mutex<Option<Channel<PageEvent>>>,
    #[cfg(desktop)]
    tray: desktop::Tray,
    #[cfg_attr(mobile, allow(dead_code))]
    indicators: Mutex<Indicators>,
    #[cfg(desktop)]
    alerter: Arc<Alerter>,
    /// Mention history (`mentions.jsonl`), written while `mentions_history` is on.
    mentions: Arc<mentions::Mentions>,
    mentions_on: AtomicBool,
    /// The newest line seen per profile (`alerted.json`): Android notifies what arrived after
    /// it while disconnected (A1).
    #[cfg(mobile)]
    alerted: Arc<alerted::Alerted>,
}

/// Which unread indicators are on (preferences `tray_badge`, `title_unread_count`).
#[derive(Clone, Copy, PartialEq, Eq)]
#[cfg_attr(mobile, allow(dead_code))]
struct Indicators {
    tray_badge: bool,
    title_count: bool,
}

impl From<&Prefs> for Indicators {
    fn from(p: &Prefs) -> Self {
        Indicators { tray_badge: p.tray_badge, title_count: p.title_unread_count }
    }
}

impl TauriShell {
    /// For Android, before Tauri may run: no tray or window to drive.
    #[cfg(mobile)]
    fn new(settings: &Settings) -> TauriShell {
        TauriShell {
            app: std::sync::OnceLock::new(),
            channel: Mutex::new(None),
            indicators: Mutex::new(Indicators::from(&settings.prefs)),
            mentions: Arc::new(mentions::Mentions::open(mentions::path(), settings.prefs.mentions_history_days, now_ms())),
            mentions_on: AtomicBool::new(settings.prefs.mentions_history),
            alerted: Arc::new(alerted::Alerted::open(alerted::path())),
        }
    }

    fn handle(&self) -> Option<&AppHandle> {
        #[cfg(desktop)]
        return Some(&self.app);
        #[cfg(mobile)]
        return self.app.get();
    }
}

impl TauriShell {
    /// An event about the app, not one connection.
    fn emit(&self, event: UiEvent) {
        self.send(None, event);
    }
}

impl Hub for TauriShell {
    fn send(&self, profile_id: Option<&str>, event: UiEvent) {
        #[cfg(mobile)]
        match &event {
            UiEvent::Status { status } => {
                if let (Some(m), Some(profile_id)) = (mobile::get(), profile_id) {
                    m.status_changed(profile_id, status);
                }
            }
            UiEvent::Deltas { deltas } => {
                for read in deltas.iter().filter_map(read_notices::read_notices) {
                    mobile::read_notices(profile_id, read);
                }
            }
            _ => {}
        }
        if let Some(ch) = self.channel.lock().as_ref() {
            let _ = ch.send(PageEvent { profile_id: profile_id.map(str::to_owned), event });
        }
    }

    fn alert(&self, alert: Alert) {
        // D-Bus calls and process spawning block: keep them off the core's tasks. The thread
        // also waits for the notification's buttons; it holds no lock meanwhile.
        #[cfg(desktop)]
        {
            let app = self.app.clone();
            let buffer_id = alert.buffer_id;
            self.alerter.spawn(alert, move |action| notification_action(&app, buffer_id, action));
        }
        #[cfg(mobile)]
        mobile::alert(alert);
    }

    fn unread_changed(&self, total: Hotlist) {
        #[cfg(desktop)]
        desktop::unread_changed(self, total);
        #[cfg(mobile)]
        let _ = total;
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

    #[cfg(mobile)]
    fn alerted_until(&self, profile_id: &str) -> Option<i64> {
        self.alerted.get(profile_id)
    }

    #[cfg(mobile)]
    fn set_alerted_until(&self, profile_id: &str, date: i64) {
        // Kept in memory now; the file is written on a blocking thread (called from a core's task).
        if self.alerted.remember(profile_id, date) {
            let alerted = self.alerted.clone();
            tauri::async_runtime::spawn_blocking(move || alerted.write());
        }
    }

    fn ssh_secret_saved(&self, profile_id: &str, saved: bool) {
        self.profile_flag(profile_id, |p| &mut p.has_ssh_secret, saved);
    }

    fn secure_passphrase_saved(&self, profile_id: &str, saved: bool) {
        self.profile_flag(profile_id, |p| &mut p.has_secure_passphrase, saved);
    }

    fn keep_password(&self, profile_id: &str, password: String, remember: bool) {
        if remember {
            // The keyring may wait for an unlock: not on the core's task.
            let id = profile_id.to_owned();
            tauri::async_runtime::spawn_blocking(move || {
                if let Err(e) = secrets::set(&id, secrets::Kind::Password, &password) {
                    tracing::warn!("cannot store password: {e}");
                }
            });
        } else if let Some(app) = self.handle().and_then(|h| h.try_state::<App>()) {
            app.session_password.lock().insert(profile_id.to_owned(), password);
        }
    }
}

impl TauriShell {
    /// Set a profile's flag about a saved secret, and tell the page.
    pub(crate) fn profile_flag(&self, profile_id: &str, flag: impl FnOnce(&mut Profile) -> &mut bool, saved: bool) {
        let Some(app) = self.handle().and_then(|h| h.try_state::<App>()) else { return };
        let profile = {
            let mut settings = app.settings.lock();
            let Some(p) = settings.profiles.iter_mut().find(|p| p.id == profile_id) else { return };
            let f = flag(p);
            if *f == saved {
                return;
            }
            *f = saved;
            p.clone()
        };
        // Written on a blocking thread: this is called from the cores' tasks and commands.
        if let Some(handle) = self.handle() {
            app.save_soon(handle.clone(), Duration::ZERO);
        }
        self.emit(UiEvent::Profile { profile });
    }
}

/// The user chose an action in a notification (on the alert's thread).
#[cfg(desktop)]
fn notification_action(app: &AppHandle, buffer_id: BufferId, action: alerts::Action) {
    let Some(state) = app.try_state::<App>() else { return };
    match action {
        alerts::Action::Open => {
            state.shell.emit(UiEvent::OpenBuffer { buffer_id, text: None });
            show_main(app);
        }
        alerts::Action::MarkRead => {
            // Done here, so it works with the window hidden in the tray.
            let conns = state.conns.clone();
            tauri::async_runtime::spawn(async move { conns.mark_read_from_notification(buffer_id).await });
        }
    }
}

struct App {
    /// The open connections.
    conns: Arc<Connections>,
    shell: Arc<TauriShell>,
    settings: Mutex<Settings>,
    /// Passwords typed for profiles that do not remember them, by profile id. Kept in memory
    /// for automatic reconnects; cleared on disconnect and gone on quit.
    session_password: Mutex<HashMap<String, String>>,
    /// Generation of the pending debounced settings save (see [`App::save_soon`]).
    save_generation: Arc<AtomicU64>,
    /// A change [`App::save_soon`] has not written yet ([`App::flush_settings`]).
    save_pending: AtomicBool,
    /// Watches `custom.css` while custom CSS is on.
    css_watcher: Mutex<Option<custom_css::Watcher>>,
    uploads: upload::Uploads,
    /// The UI is asking whether closing should keep Blether in the tray.
    #[cfg(desktop)]
    asking_close: AtomicBool,
    /// Unsent text and sent lines per buffer (`drafts.json`).
    drafts: Arc<drafts::Drafts>,
    /// An `irc://` link Blether was started with, for the UI once it attaches.
    pending_link: Mutex<Option<irc_link::IrcLink>>,
    /// The local history file (G19).
    history: Arc<history::History>,
    /// Saved messages (`saved.jsonl`).
    saved: saved::Saved,
}

/// The connections and what they report to, before the window exists.
#[derive(Clone)]
struct Started {
    conns: Arc<Connections>,
    shell: Arc<TauriShell>,
    history: Arc<history::History>,
}

/// Start with the saved settings and, with `connect`, connect to the profiles open when
/// Blether last ran. A profile that does not remember its password is never connected
/// automatically: its password prompt is shown instead. Must run in the async runtime's
/// context.
fn start_core(shell: Arc<TauriShell>, settings: &Settings, connect: bool) -> Started {
    let conns = Connections::new(shell.clone(), settings.prefs.clone());
    conns.set_notify_overrides(settings.notify_overrides.clone());
    conns.set_watch(settings.watch.clone());
    let history = Arc::new(history::History::new(history::path()));
    if connect {
        connect_open(&conns, settings, &history);
    }
    Started { conns, shell, history }
}

/// Connect to the profiles open when Blether last ran (in the background), as on launch: a
/// profile that does not remember its password gets its password prompt instead. Must run in
/// the async runtime's context.
fn connect_open(conns: &Arc<Connections>, settings: &Settings, history: &history::History) {
    for profile in settings.open_profiles.iter().filter_map(|id| settings.profile(id)).cloned() {
        let core = conns.open(&profile.id);
        core.set_eager_names(eager_names(settings, &profile.id));
        core.set_history(history_for(history, &profile, settings.prefs.history_days));
        tauri::async_runtime::spawn(async move {
            let password = if remembers_password(&profile) { stored_password(&profile.id).await } else { None };
            let _ = connect_profile(&core, &profile, password, None, false).await;
        });
    }
    set_media_proxy(settings, &conns.ids());
}

/// Previews and uploads go through the proxy of an open profile that has one (G23).
fn set_media_proxy(settings: &Settings, open: &[String]) {
    let proxy = open.iter().filter_map(|id| settings.profile(id)).find_map(core::media_proxy);
    blether_net::set_proxy(proxy);
}

/// The history store a profile writes to when it connects: open if it keeps its history.
fn history_for(history: &history::History, profile: &Profile, days: u32) -> Option<Arc<blether_store::Store>> {
    if profile.history { history.open(days) } else { None }
}

impl App {
    /// The core of an open profile.
    fn core(&self, profile_id: &str) -> Result<Arc<core::Core>, String> {
        self.conns.get(profile_id).ok_or_else(|| "not connected".to_owned())
    }

    /// Save settings after `delay` without further changes (for frequent updates: the last
    /// viewed buffer, preferences while a slider moves). Written at exit if still waiting
    /// ([`App::flush_settings`]).
    fn save_soon(&self, handle: AppHandle, delay: Duration) {
        self.save_pending.store(true, Ordering::SeqCst);
        let generation = self.save_generation.fetch_add(1, Ordering::SeqCst) + 1;
        let current = self.save_generation.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(delay).await;
            if current.load(Ordering::SeqCst) == generation {
                let _ = tauri::async_runtime::spawn_blocking(move || handle.state::<App>().flush_settings()).await;
            }
        });
    }

    /// Write the settings as they are now, on a blocking thread (it syncs the file): for
    /// async code, after changing them under the lock.
    pub(crate) async fn save_settings(&self) -> Result<(), String> {
        let Some(handle) = self.shell.handle().cloned() else {
            return Err("Blether is not started".into());
        };
        // Under the lock, as every save: a newer save made meanwhile is never overwritten by
        // an older copy.
        tauri::async_runtime::spawn_blocking(move || handle.state::<App>().settings.lock().save())
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())
    }

    /// Write the settings now if a change is waiting for [`App::save_soon`].
    pub(crate) fn flush_settings(&self) {
        if self.save_pending.swap(false, Ordering::SeqCst) {
            // Under the lock, as every save: a newer save made meanwhile is never overwritten
            // by an older copy.
            let settings = self.settings.lock();
            if let Err(e) = settings.save() {
                tracing::warn!("saving settings failed: {e}");
            }
        }
    }
}

/// Bring the main window to the front (on Android, the app is brought back by the system).
fn show_main(app: &AppHandle) {
    #[cfg(desktop)]
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
    #[cfg(mobile)]
    let _ = app;
}

/// Log to stderr (desktop) or logcat (Android: `adb logcat -s blether`).
fn init_logging() {
    // On Android the process may have started for connect on boot, which logs already.
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(init_logging_once);
}

fn init_logging_once() {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into());
    #[cfg(not(target_os = "android"))]
    tracing_subscriber::fmt().with_env_filter(filter).init();
    #[cfg(target_os = "android")]
    {
        use tracing_subscriber::layer::SubscriberExt;
        use tracing_subscriber::util::SubscriberInitExt;
        tracing_subscriber::registry().with(filter).with(paranoid_android::layer("blether").with_ansi(false)).init();
    }
}

/// Android apps have no `$HOME`: settings, data and sockets go to the app's private
/// directories (before anything reads a path).
#[cfg(mobile)]
fn use_app_dirs(handle: &AppHandle) -> tauri::Result<()> {
    let path = handle.path();
    let dirs = weechat_local::Dirs { config: path.app_config_dir()?, data: path.app_data_dir()?, runtime: path.app_cache_dir()? };
    // For connect on boot, which starts before Tauri (and its paths): the same directories.
    mobile::remember_dirs(&dirs);
    weechat_local::set_dirs(dirs);
    Ok(())
}

/// The main window (on Android, the activity's only one): for the activity that started the
/// app, or `activity` when it is opened again while the process was kept running.
#[cfg(mobile)]
fn create_mobile_window(handle: &AppHandle, activity: Option<i32>) -> tauri::Result<()> {
    let config = handle.config().app.windows.iter().find(|w| w.label == "main").cloned().expect("main window in tauri.conf.json");
    let builder = tauri::WebviewWindowBuilder::from_config(handle, &config)?;
    #[cfg(target_os = "android")]
    let builder = match activity {
        Some(id) => builder.activity_id(id),
        None => builder,
    };
    #[cfg(not(target_os = "android"))]
    let _ = activity;
    builder.build()?;
    Ok(())
}

/// The commands of both platforms, and those of one (`extra`).
macro_rules! commands {
    ($($extra:path),* $(,)?) => {
        tauri::generate_handler![
            attach,
            save_profile,
            delete_profile,
            save_prefs,
            set_pins,
            drafts,
            save_drafts,
            delete_drafts,
            custom_css,
            upload_prepare,
            upload_prepare_path,
            chosen::choose_open,
            chosen::choose_save,
            chosen::choose_answered,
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
            saved_lines,
            save_line,
            unsave_line,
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
            set_mentions_seen,
            connect,
            disconnect,
            connection_info,
            retry_now,
            answer_ssh_prompt,
            answer_secure_prompt,
            forget_secure_passphrase,
            secret_storage,
            trust_certificate,
            send_input,
            refresh_filters,
            complete,
            highlight_words,
            set_highlight_words,
            load_more,
            set_view,
            page_error,
            mark_all_read,
            option_names,
            option_values,
            set_option,
            option_help,
            networks,
            connect_network,
            remove_network,
            join_channel,
            channel_list,
            close_channel_list,
            scripts,
            script_action,
            enable_script_downloads,
            script_repository,
            filters,
            save_filter,
            filter_action,
            set_filtering,
            ignores,
            add_ignore,
            delete_ignore,
            channel_info,
            channel_mode_list,
            change_channel,
            account_action,
            test_sign_in,
            reconnect_all,
            aliases,
            save_alias,
            delete_alias,
            restore_aliases,
            triggers,
            save_trigger,
            trigger_action,
            plugins,
            plugin_action,
            set_plugin_autoload,
            secured_data,
            set_secured,
            delete_secured,
            secured_usage,
            set_passphrase,
            relay,
            add_relay_port,
            delete_relay_port,
            set_relay_password,
            set_relay_totp,
            reload_relay_certificate,
            proxies,
            save_proxy,
            delete_proxy,
            set_network_proxy,
            save_config,
            reload_config,
            set_log_level,
            $($extra,)*
        ]
    };
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    init_logging();

    let media_cache = Arc::new(media::MediaCache::default());
    let builder = tauri::Builder::default().manage(chosen::Chosen::default());
    #[cfg(desktop)]
    let builder = builder
        .plugin(desktop::single_instance())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(updates::Updates::default())
        .on_window_event(desktop::on_window_event)
        .invoke_handler(commands![
            desktop::update_status,
            desktop::update_check,
            desktop::update_restart,
            desktop::close_choice,
            desktop::test_sound,
            desktop::list_fonts,
            open_log_folder,
            desktop::edit_custom_css,
            desktop::autostart_status,
            desktop::set_autostart,
            desktop::managed_status,
            desktop::managed_setup,
            desktop::managed_service,
            desktop::managed_log,
        ]);
    #[cfg(mobile)]
    let builder = builder.plugin(tauri_plugin_fs::init()).plugin(mobile::plugin()).invoke_handler(commands![
        mobile::to_background,
        mobile::app_visible,
        mobile::android_update,
        mobile::ssh_new_key,
        mobile::ssh_import_key,
        mobile::trust_host_key,
        mobile::system_font_scale,
        mobile::haptic,
        mobile::set_back_wanted,
        mobile::system_bars,
        mobile::app_lock_available,
        mobile::push_state,
        mobile::push_register,
        mobile::push_setup,
        mobile::push_test,
        mobile::push_remove,
    ]);
    builder
        .plugin(tauri_plugin_dialog::init())
        .manage(media_cache.clone())
        .manage(Arc::new(media::Media::new(media_cache, blether_net::Net::guarded())))
        // Media held or proxied by Blether (previews, upload thumbnails).
        // Called on the main thread: the response (a copy of the bytes, as the responder wants
        // them owned) is made on another.
        .register_asynchronous_uri_scheme_protocol(media::SCHEME, |ctx, request, responder| {
            let media = ctx.app_handle().state::<Arc<media::Media>>().inner().clone();
            let range = request.headers().get("range").and_then(|v| v.to_str().ok()).map(str::to_owned);
            let path = request.uri().path().to_owned();
            tauri::async_runtime::spawn_blocking(move || responder.respond(media.respond(&path, range.as_deref())));
        })
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let handle = app.handle().clone();
            #[cfg(mobile)]
            {
                use_app_dirs(&handle)?;
                // Secrets kept in a file before the store existed (early Android builds) move
                // to it (the plugin's setup, which runs first, did not know where files are).
                tauri::async_runtime::spawn_blocking(secrets::move_fallback_to_store);
            }
            let settings = Settings::load();
            #[cfg(desktop)]
            let to_tray = desktop::create_window(&handle, &settings)?;
            // Until the state below exists: a core started with no window (a push) is taken,
            // after any start of one under way, and none starts with no window afterwards
            // (mobile::RUNTIME).
            #[cfg(mobile)]
            let (starting, booted) = mobile::RUNTIME.start_full();
            #[cfg(mobile)]
            let Started { conns, shell, history } = {
                mobile::init(&settings.prefs);
                mobile::android_config(&settings.prefs);
                // Started when the phone started (connect on boot): the page attaches to it.
                match booted {
                    Some(started) => {
                        let _ = started.shell.app.set(handle.clone());
                        // Disconnected again after a push woke it (A1): connect as on launch.
                        if started.conns.ids().is_empty() && settings.prefs.connect_on_launch {
                            connect_open(&started.conns, &settings, &started.history);
                        }
                        started
                    }
                    None => start_core(Arc::new(TauriShell::new(&settings)), &settings, settings.prefs.connect_on_launch),
                }
            };
            #[cfg(desktop)]
            let Started { conns, shell, history } = {
                let shell = Arc::new(TauriShell {
                    app: handle.clone(),
                    channel: Mutex::new(None),
                    tray: desktop::tray(&handle, to_tray),
                    indicators: Mutex::new(Indicators::from(&settings.prefs)),
                    alerter: Arc::new(Alerter::default()),
                    mentions: Arc::new(mentions::Mentions::open(mentions::path(), settings.prefs.mentions_history_days, now_ms())),
                    mentions_on: AtomicBool::new(settings.prefs.mentions_history),
                });
                start_core(shell, &settings, settings.prefs.connect_on_launch)
            };
            app.manage(App {
                conns,
                shell,
                settings: Mutex::new(settings),
                session_password: Mutex::new(HashMap::new()),
                save_generation: Arc::new(AtomicU64::new(0)),
                save_pending: AtomicBool::new(false),
                css_watcher: Mutex::new(None),
                uploads: upload::Uploads::new(settings::dir().join("uploads.json")),
                #[cfg(desktop)]
                asking_close: AtomicBool::new(false),
                drafts: Arc::new(drafts::Drafts::load(drafts::path())),
                pending_link: Mutex::new(irc_link::link_in_args(std::env::args().skip(1))),
                history,
                saved: saved::Saved::new(saved::path()),
            });
            #[cfg(mobile)]
            starting.full(Box::leak(Box::new(handle.clone())));
            // Android's page may call commands while setup still runs: it is made once the
            // state they use exists.
            #[cfg(mobile)]
            create_mobile_window(&handle, None)?;
            // Old lines leave the history once a day too, for sessions that last.
            let daily = handle.clone();
            tauri::async_runtime::spawn(async move {
                loop {
                    tokio::time::sleep(Duration::from_secs(24 * 3600)).await;
                    let app = daily.state::<App>();
                    let (days, mention_days) = {
                        let prefs = &app.settings.lock().prefs;
                        (prefs.history_days, prefs.mentions_history_days)
                    };
                    app.history.purge(days);
                    let mentions = app.shell.mentions.clone();
                    tauri::async_runtime::spawn_blocking(move || {
                        if let Err(e) = mentions.prune(mention_days, now_ms()) {
                            tracing::warn!("mention history: trimming failed: {e}");
                        }
                    });
                }
            });
            let app_state = app.state::<App>();
            let css_on = app_state.settings.lock().prefs.custom_css;
            sync_css_watcher(&handle, &app_state.css_watcher, css_on);
            #[cfg(desktop)]
            desktop::started(&handle);
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building Blether")
        .run(|handle, event| {
            // A change still waiting to be saved is written before Blether ends.
            if let tauri::RunEvent::Exit | tauri::RunEvent::ExitRequested { .. } = &event
                && let Some(app) = handle.try_state::<App>()
            {
                app.flush_settings();
            }
            #[cfg(mobile)]
            mobile::run_event(handle, event);
        });
}
