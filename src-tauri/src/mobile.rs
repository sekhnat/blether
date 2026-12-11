//! The Android shell: Blether's own Kotlin plugin (`BletherPlugin.kt` in the Android project),
//! called from Rust only, through app commands (whose access the page already has).
//!
//! * Alerts become Android notifications (channel "Highlights and private messages"); a tap
//!   opens the buffer.
//! * "Stay connected in the background" runs `ConnectionService` (a foreground service with a
//!   persistent notification) while a connection is open or being opened.
//! * Without it, Blether disconnects a minute after leaving the screen and reconnects when it
//!   comes back (the local history and WeeChat's lines fill the gap, G19).

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime};

use serde::Deserialize;
use tauri::plugin::{Builder, PluginHandle, TauriPlugin};
use tauri::{AppHandle, Manager, State, Wry};
use tokio::sync::watch;

use crate::core::{Alert, ConnState, Shell, Status, UiEvent};
use crate::settings::Prefs;
use crate::App;

/// How long Blether stays connected off screen without "Stay connected in the background".
const BACKGROUND_GRACE: Duration = Duration::from_secs(60);

/// The Kotlin side of [`plugin`].
#[derive(Clone)]
pub(crate) struct Native(PluginHandle<Wry>);

impl Native {
    /// Call a `@Command` of `BletherPlugin` for the page of `webview`, whose activity it acts on
    /// (after Blether was reopened in a kept process, the plugin's first activity is gone). Runs
    /// on Android's main thread; this waits without blocking a thread meanwhile.
    async fn call(&self, webview: &tauri::Webview, command: &str, args: serde_json::Value) -> Result<serde_json::Value, String> {
        self.0.run_mobile_plugin_with_webview_async(webview, command, args).await.map_err(|e| format!("{command}: {e}"))
    }
}

/// Calls into the app's Kotlin `Native` object (Native.kt), which work from any thread and
/// without an activity, unlike the plugin's: Blether may run in the background with none.
#[cfg(target_os = "android")]
mod bridge {
    use std::sync::OnceLock;

    use jni::objects::{GlobalRef, JClass, JObject, JString, JValue};
    use jni::{JNIEnv, JavaVM};

    static NATIVE: OnceLock<(JavaVM, GlobalRef)> = OnceLock::new();

    /// `Native.register()`, from `Native.init` before the app starts.
    #[unsafe(no_mangle)]
    pub extern "system" fn Java_io_github_sekhnat_Blether_Native_register(env: JNIEnv, class: JClass) {
        let (Ok(vm), Ok(class)) = (env.get_java_vm(), env.new_global_ref(class)) else { return };
        let _ = NATIVE.set((vm, class));
    }

    /// The app, for calls from Android that are not answers to Rust's (`backPressed`).
    pub static APP: OnceLock<tauri::AppHandle> = OnceLock::new();

    /// `Native.backPressed()`: Back in an activity Tauri's app plugin does not handle; the page
    /// does what its `back-button` listener would (App.svelte).
    /// The default network changed (Native.watchNetwork): reconnect now.
    #[unsafe(no_mangle)]
    pub extern "system" fn Java_io_github_sekhnat_Blether_Native_networkChanged(_env: JNIEnv, _class: JClass) {
        let Some(core) = super::current_core() else { return };
        tauri::async_runtime::spawn(async move {
            tracing::info!("network changed: reconnecting");
            core.network_changed().await;
        });
    }

    /// `Native.bootConnect(config, data, cache)`, from `ConnectionService` when the phone
    /// started: [`super::boot_connect`]. True if a connection is being made.
    #[unsafe(no_mangle)]
    pub extern "system" fn Java_io_github_sekhnat_Blether_Native_bootConnect<'a>(
        mut env: JNIEnv<'a>,
        _class: JClass<'a>,
        config: JString<'a>,
        data: JString<'a>,
        cache: JString<'a>,
    ) -> jni::sys::jboolean {
        crate::init_logging();
        let mut path = |s: &JString<'a>| env.get_string(s).map(|s| std::path::PathBuf::from(String::from(s)));
        let (Ok(config), Ok(data), Ok(runtime)) = (path(&config), path(&data), path(&cache)) else { return 0 };
        let dirs = weechat_local::Dirs { config, data, runtime };
        let connecting = tauri::async_runtime::block_on(async move { super::boot_connect(dirs) });
        u8::from(connecting)
    }

    pub fn boot_config(on: bool, dirs: &weechat_local::Dirs) -> Result<(), String> {
        with(|env, class| {
            let config = string(env, &dirs.config.to_string_lossy())?;
            let data = string(env, &dirs.data.to_string_lossy())?;
            let cache = string(env, &dirs.runtime.to_string_lossy())?;
            let sig = "(ZLjava/lang/String;Ljava/lang/String;Ljava/lang/String;)V";
            env.call_static_method(class, "bootConfig", sig, &[JValue::Bool(u8::from(on)), JValue::Object(&config), JValue::Object(&data), JValue::Object(&cache)])?;
            Ok(())
        })
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_io_github_sekhnat_Blether_Native_backPressed(_env: JNIEnv, _class: JClass) {
        use tauri::Manager;
        if let Some(window) = APP.get().and_then(|app| app.get_webview_window("main")) {
            let _ = window.eval("window.__bletherBack?.()");
        }
    }

    pub fn ready() -> bool {
        NATIVE.get().is_some()
    }

    /// Run `f` with the JNI environment of this thread and the `Native` class.
    fn with<T>(f: impl FnOnce(&mut JNIEnv, &JClass) -> jni::errors::Result<T>) -> Result<T, String> {
        let (vm, class) = NATIVE.get().ok_or("the Android side is not ready")?;
        let mut env = vm.attach_current_thread().map_err(|e| e.to_string())?;
        let result = f(&mut env, <&JClass>::from(class.as_obj()));
        if env.exception_check().unwrap_or(false) {
            let _ = env.exception_describe();
            let _ = env.exception_clear();
        }
        result.map_err(|e| e.to_string())
    }

    fn string<'a>(env: &mut JNIEnv<'a>, s: &str) -> jni::errors::Result<JObject<'a>> {
        env.new_string(s).map(JObject::from)
    }

    pub fn service_highlights(on: bool) -> Result<(), String> {
        with(|env, class| env.call_static_method(class, "serviceHighlights", "(Z)V", &[JValue::Bool(u8::from(on))]).map(drop))
    }

    pub fn notify_message(buffer: i64, title: &str, body: &str) -> Result<(), String> {
        with(|env, class| {
            let (title, body) = (string(env, title)?, string(env, body)?);
            let sig = "(JLjava/lang/String;Ljava/lang/String;)V";
            env.call_static_method(class, "notifyMessage", sig, &[JValue::Long(buffer), JValue::Object(&title), JValue::Object(&body)])?;
            Ok(())
        })
    }

    pub fn service_start(text: &str) -> Result<bool, String> {
        with(|env, class| {
            let text = string(env, text)?;
            env.call_static_method(class, "serviceStart", "(Ljava/lang/String;)Z", &[JValue::Object(&text)])?.z()
        })
    }

    pub fn service_stop() -> Result<(), String> {
        with(|env, class| env.call_static_method(class, "serviceStop", "()V", &[]).map(drop))
    }

    pub fn secret_get(account: &str) -> Result<Option<String>, String> {
        with(|env, class| {
            let account = string(env, account)?;
            let value = env.call_static_method(class, "secretGet", "(Ljava/lang/String;)Ljava/lang/String;", &[JValue::Object(&account)])?.l()?;
            if value.is_null() {
                return Ok(None);
            }
            let value = JString::from(value);
            let text: String = env.get_string(&value)?.into();
            Ok(Some(text))
        })
    }

    pub fn secret_set(account: &str, value: &str) -> Result<bool, String> {
        with(|env, class| {
            let (account, value) = (string(env, account)?, string(env, value)?);
            env.call_static_method(class, "secretSet", "(Ljava/lang/String;Ljava/lang/String;)Z", &[JValue::Object(&account), JValue::Object(&value)])?
                .z()
        })
    }

    pub fn secret_delete(account: &str) -> Result<(), String> {
        with(|env, class| {
            let account = string(env, account)?;
            env.call_static_method(class, "secretDelete", "(Ljava/lang/String;)V", &[JValue::Object(&account)]).map(drop)
        })
    }
}

/// Secrets in the Android Keystore-backed store (`Secrets` in Secrets.kt).
#[cfg(target_os = "android")]
pub(crate) mod secrets {
    use super::bridge;

    pub fn available() -> bool {
        bridge::ready()
    }

    pub fn set(account: &str, value: &str) -> Result<(), String> {
        match bridge::secret_set(account, value)? {
            true => Ok(()),
            false => Err("the Android Keystore refused the secret".into()),
        }
    }

    pub fn get(account: &str) -> Option<String> {
        bridge::secret_get(account).unwrap_or_else(|e| {
            tracing::warn!("secret store: {e}");
            None
        })
    }

    pub fn delete(account: &str) {
        if let Err(e) = bridge::secret_delete(account) {
            tracing::warn!("secret store: {e}");
        }
    }
}

pub(crate) fn plugin() -> TauriPlugin<Wry> {
    Builder::new("blether-android")
        .setup(|app, api| {
            #[cfg(target_os = "android")]
            {
                app.manage(Native(api.register_android_plugin("io.github.sekhnat.Blether", "BletherPlugin")?));
                let _ = bridge::APP.set(app.clone());
            }
            #[cfg(not(target_os = "android"))]
            let _ = (app, api);
            Ok(())
        })
        .build()
}

/// What the Android shell keeps track of.
pub(crate) struct Mobile {
    /// The preference `background_connection`.
    background: AtomicBool,
    /// The connection state last seen.
    state: Mutex<ConnState>,
    /// What the background service should show (`None`: not running); its worker applies
    /// the latest value, in order.
    service: watch::Sender<Option<String>>,
    /// Off screen since (wall clock: a frozen process does not run timers, so the time away
    /// is checked when Blether comes back), and which time that was.
    hidden: Mutex<Option<SystemTime>>,
    hidden_generation: AtomicU64,
    /// The profile disconnected because Blether was off screen, to reconnect on return.
    parked: Mutex<Option<String>>,
    /// Notifications were asked for in this run.
    asked_notifications: AtomicBool,
    /// SSH keys generated or imported in the connection form, by public line, until the
    /// connection is saved (their private half never goes to the page).
    pending_keys: Mutex<std::collections::HashMap<String, String>>,
}

impl Mobile {
    /// `running`: the service was started already (by Android, when the phone started).
    pub(crate) fn new(background: bool, running: bool) -> Mobile {
        let (service, mut wanted) = watch::channel::<Option<String>>(None);
        // The service is started and stopped through `bridge`, which works with no activity:
        // the state can change while Blether runs in the background (reconnecting, failing).
        tauri::async_runtime::spawn(async move {
            let mut running = running;
            while wanted.changed().await.is_ok() {
                let want = wanted.borrow_and_update().clone();
                let result = tauri::async_runtime::spawn_blocking(move || match &want {
                    Some(text) => bridge::service_start(text).and_then(|ok| if ok { Ok(true) } else { Err("Android refused to start it".into()) }),
                    None if running => bridge::service_stop().map(|()| false),
                    None => Ok(false),
                })
                .await;
                match result {
                    Ok(Ok(on)) => running = on,
                    Ok(Err(e)) => tracing::warn!("background connection: {e}"),
                    Err(e) => tracing::warn!("background connection: {e}"),
                }
            }
        });
        Mobile {
            background: AtomicBool::new(background),
            state: Mutex::new(ConnState::Idle),
            service,
            hidden: Mutex::new(None),
            hidden_generation: AtomicU64::new(0),
            parked: Mutex::new(None),
            asked_notifications: AtomicBool::new(false),
            pending_keys: Mutex::default(),
        }
    }

    /// The service's notification for a connection state, while it should run.
    fn service_text(&self, state: ConnState) -> Option<String> {
        if !self.background.load(Ordering::Relaxed) {
            return None;
        }
        match state {
            ConnState::Connecting => Some("Connecting to WeeChat…".into()),
            ConnState::Connected => Some("Connected to WeeChat".into()),
            ConnState::Reconnecting => Some("Reconnecting to WeeChat…".into()),
            ConnState::Idle | ConnState::Failed => None,
        }
    }

    fn update_service(&self) {
        let state = *self.state.lock().unwrap();
        let text = self.service_text(state);
        self.service.send_if_modified(|current| {
            let changed = *current != text;
            *current = text;
            changed
        });
    }

    /// A status the core sent to the UI.
    pub(crate) fn status_changed(&self, status: &Status) {
        *self.state.lock().unwrap() = status.state;
        self.update_service();
    }

    /// Whether the background service should be running now (the process must then outlive
    /// its activity).
    pub(crate) fn keeps_running(&self) -> bool {
        self.service.borrow().is_some()
    }

    /// The preferences were saved.
    pub(crate) fn prefs_changed(&self, background: bool) {
        self.background.store(background, Ordering::Relaxed);
        self.update_service();
    }
}

/// The process's one [`Mobile`]: the core reports to it from its first start, which may be
/// before Tauri's (connect on boot).
static MOBILE: OnceLock<Mobile> = OnceLock::new();

/// Make the [`Mobile`] state (once; later calls keep the first). `service_running`: Android
/// started the service already (when the phone started).
pub(crate) fn init(prefs: &Prefs, service_running: bool) -> &'static Mobile {
    MOBILE.get_or_init(|| Mobile::new(prefs.background_connection, service_running))
}

pub(crate) fn get() -> Option<&'static Mobile> {
    MOBILE.get()
}

/// The [`Mobile`] state, made at start-up.
fn state() -> &'static Mobile {
    MOBILE.get().expect("Mobile made at start-up")
}

/// The preferences were saved: the service, its notification and connect on boot follow them.
pub(crate) fn prefs_changed(prefs: &Prefs) {
    if let Some(m) = get() {
        m.prefs_changed(prefs.background_connection);
    }
    android_config(prefs);
}

/// The app's directories, as Tauri gives them ([`crate::use_app_dirs`]).
static DIRS: OnceLock<weechat_local::Dirs> = OnceLock::new();

pub(crate) fn remember_dirs(dirs: &weechat_local::Dirs) {
    let _ = DIRS.set(dirs.clone());
}

/// Tell Android the settings its own code acts on, kept in SharedPreferences: whether to list
/// highlights in the service's notification, and whether to connect when the phone starts,
/// with which directories (its receiver starts Blether before Tauri, which gives them).
pub(crate) fn android_config(prefs: &Prefs) {
    #[cfg(target_os = "android")]
    {
        let highlights = prefs.service_highlights();
        let boot = DIRS.get().map(|dirs| (prefs.boots(), dirs.clone()));
        tauri::async_runtime::spawn_blocking(move || {
            if let Err(e) = bridge::service_highlights(highlights) {
                tracing::warn!("highlights in the notification: {e}");
            }
            if let Some((on, dirs)) = boot
                && let Err(e) = bridge::boot_config(on, &dirs)
            {
                tracing::warn!("connect on boot: {e}");
            }
        });
    }
    #[cfg(not(target_os = "android"))]
    let _ = prefs;
}

/// The core started when the phone started, until Tauri's setup takes it.
static BOOTED: Mutex<Option<crate::Started>> = Mutex::new(None);
/// The core started when the phone started, also after Tauri took it (for the network
/// watcher, which runs either way).
static BOOT_CORE: OnceLock<std::sync::Arc<crate::core::Core>> = OnceLock::new();

pub(crate) fn take_booted() -> Option<crate::Started> {
    BOOTED.lock().unwrap().take()
}

/// The phone started (Kotlin `BootReceiver` → `ConnectionService` → `Native.bootConnect`):
/// with connect on boot on, start the core and connect to the last used profile, as on launch,
/// with no window; the activity attaches to it when opened. False if nothing connects (the
/// service then stops). Must run in the async runtime's context.
pub(crate) fn boot_connect(dirs: weechat_local::Dirs) -> bool {
    remember_dirs(&dirs);
    weechat_local::set_dirs(dirs);
    if BOOT_CORE.get().is_some() {
        return true;
    }
    let settings = crate::Settings::load();
    let profile = settings.last_profile.as_ref().and_then(|id| settings.profile(id));
    if !settings.prefs.boots() {
        tracing::info!("phone started: connect on boot is off");
        return false;
    }
    let Some(profile) = profile.filter(|p| crate::remembers_password(p)) else {
        tracing::info!("phone started: no connection to make without a password prompt");
        return false;
    };
    tracing::info!("phone started: connecting to {}", profile.name);
    init(&settings.prefs, true);
    let started = crate::start_core(std::sync::Arc::new(crate::TauriShell::new(&settings)), &settings, true);
    let _ = BOOT_CORE.set(started.core.clone());
    *BOOTED.lock().unwrap() = Some(started);
    true
}

/// The running core: the app's, or the one started when the phone started.
pub(crate) fn current_core() -> Option<std::sync::Arc<crate::core::Core>> {
    #[cfg(target_os = "android")]
    if let Some(app) = bridge::APP.get().and_then(|a| a.try_state::<App>()) {
        return Some(app.core.clone());
    }
    BOOT_CORE.get().cloned()
}

/// The app's events: Blether outlives its activity while it stays connected in the background
/// (swiped away from Recents), and gets a new window when it is opened again.
pub(crate) fn run_event(handle: &AppHandle, event: tauri::RunEvent) {
    match event {
        // The activity went away (its window with it): without the background service, that
        // ends Blether as the user meant; with it, the process and the connection stay.
        tauri::RunEvent::ExitRequested { api, code: None, .. } => {
            if get().is_some_and(|m| m.keeps_running()) {
                tracing::info!("activity closed: staying connected in the background");
                api.prevent_exit();
            }
        }
        // An irc:// link (Android's VIEW intent), at start or while running.
        tauri::RunEvent::Opened { urls } => {
            let Some(app) = handle.try_state::<App>() else { return };
            for link in urls.iter().filter_map(|u| crate::irc_link::parse_irc_link(u.as_str())) {
                // Not attached yet (starting up): kept for the UI, as on the desktop.
                if app.shell.channel.lock().unwrap().is_some() {
                    app.shell.emit(UiEvent::IrcLink { link });
                } else {
                    *app.pending_link.lock().unwrap() = Some(link);
                }
            }
        }
        // Opened again while the process was kept: the new activity gets the window, whose page
        // attaches to the core that kept running.
        #[cfg(target_os = "android")]
        tauri::RunEvent::ActivityRequested { activity_id, .. } => {
            if let Err(e) = crate::create_mobile_window(handle, Some(activity_id)) {
                tracing::error!("cannot open Blether's window: {e}");
            }
        }
        _ => {}
    }
}

/// A highlight or private message: an Android notification (sounds and vibration are the
/// channel's, in Android's settings).
pub(crate) fn alert(alert: Alert) {
    if !alert.notify {
        return;
    }
    tauri::async_runtime::spawn_blocking(move || {
        if let Err(e) = bridge::notify_message(alert.buffer_id, &alert.title, &alert.body) {
            tracing::warn!("notification: {e}");
        }
    });
}

/// The page was shown or hidden (`visibilitychange`).
#[tauri::command]
pub(crate) async fn app_visible(
    handle: AppHandle,
    webview: tauri::Webview,
    app: State<'_, App>,
    native: State<'_, Native>,
    visible: bool,
) -> Result<(), String> {
    let mobile = state();
    let generation = mobile.hidden_generation.fetch_add(1, Ordering::SeqCst) + 1;
    if !visible {
        *mobile.hidden.lock().unwrap() = Some(SystemTime::now());
        if mobile.background.load(Ordering::Relaxed) {
            return Ok(());
        }
        let h = handle.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(BACKGROUND_GRACE).await;
            let mobile = state();
            if mobile.hidden_generation.load(Ordering::SeqCst) != generation || mobile.background.load(Ordering::Relaxed) {
                return;
            }
            let app = h.state::<App>();
            if let Some(profile) = app.core.status().profile_id.filter(|_| app.core.status().state != ConnState::Idle) {
                tracing::info!("off screen for a minute: disconnecting until Blether is back");
                *mobile.parked.lock().unwrap() = Some(profile);
                app.core.disconnect().await;
            }
        });
        return Ok(());
    }

    // Back on screen.
    let away = mobile.hidden.lock().unwrap().take().and_then(|t| t.elapsed().ok());
    let parked = mobile.parked.lock().unwrap().take();
    let stale = !mobile.background.load(Ordering::Relaxed) && away.is_some_and(|a| a >= BACKGROUND_GRACE);
    let reconnect = match parked {
        Some(profile) => Some(profile),
        // Frozen before the timer ran: the connection is likely dead without knowing it yet.
        None if stale && app.core.status().state != ConnState::Idle => {
            let profile = app.core.status().profile_id;
            app.core.disconnect().await;
            profile
        }
        None => None,
    };
    if let Some(profile) = reconnect {
        tracing::info!("back on screen: reconnecting");
        if let Err(e) = crate::connect_saved(&app, &profile, None, None).await {
            tracing::warn!("reconnecting: {e}");
        }
    }

    if !mobile.asked_notifications.swap(true, Ordering::SeqCst) && app.settings.lock().unwrap().prefs.notifications {
        let _ = native.call(&webview, "requestNotifications", serde_json::Value::Null).await;
    }

    #[derive(Deserialize)]
    struct OpenRequest {
        buffer: Option<i64>,
    }
    match native.call(&webview, "takeOpenRequest", serde_json::Value::Null).await.map(serde_json::from_value::<OpenRequest>) {
        Ok(Ok(OpenRequest { buffer: Some(buffer_id) })) => {
            tracing::info!("opening buffer {buffer_id} from a notification");
            app.shell.emit(UiEvent::OpenBuffer { buffer_id });
        }
        Ok(Ok(_)) => {}
        Ok(Err(e)) => tracing::warn!("takeOpenRequest: {e}"),
        Err(e) => tracing::warn!("{e}"),
    }
    Ok(())
}

/// A new key for an SSH connection (Ed25519): its public line, to copy into the server's
/// `~/.ssh/authorized_keys`. It is kept when the connection is saved.
#[tauri::command]
pub(crate) async fn ssh_new_key() -> Result<String, String> {
    let (private, public) = tauri::async_runtime::spawn_blocking(|| blether_ssh::generate_key("blether@android"))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
    state().pending_keys.lock().unwrap().insert(public.clone(), private);
    Ok(public)
}

/// An existing private key (pasted or read from a chosen file), decrypted with `passphrase`
/// if it has one: its public line. It is kept, decrypted, in the secret store when the
/// connection is saved.
#[tauri::command]
pub(crate) async fn ssh_import_key(handle: AppHandle, text: Option<String>, path: Option<String>, passphrase: Option<String>) -> Result<String, String> {
    let text = match (text, path) {
        (Some(t), _) if !t.trim().is_empty() => t,
        (_, Some(p)) => String::from_utf8(crate::read_chosen(&handle, &p).await?).map_err(|_| "This is not a key file.".to_owned())?,
        _ => return Err("Paste a private key or choose its file.".into()),
    };
    let (private, public) = blether_ssh::import_key(&text, passphrase.as_deref()).map_err(|e| e.to_string())?;
    state().pending_keys.lock().unwrap().insert(public.clone(), private);
    Ok(public)
}

/// When an SSH profile is saved: keep its new key in the secret store, or forget the key it
/// no longer has.
pub(crate) fn keep_ssh_key(profile_id: &str, target: &crate::settings::Target) -> Result<(), String> {
    use crate::secrets::{self, Kind};
    let crate::settings::Target::Ssh { public_key, .. } = target else {
        secrets::delete_kind(profile_id, Kind::SshKey);
        return Ok(());
    };
    match public_key {
        Some(public) => {
            if let Some(private) = state().pending_keys.lock().unwrap().remove(public) {
                secrets::set(profile_id, Kind::SshKey, &private)?;
            }
        }
        None => secrets::delete_kind(profile_id, Kind::SshKey),
    }
    Ok(())
}

/// The user confirmed the SSH server's host key: keep it and connect.
#[tauri::command]
pub(crate) async fn trust_host_key(app: State<'_, App>, profile_id: String, fingerprint: String) -> Result<(), String> {
    {
        let mut settings = app.settings.lock().unwrap();
        let p = settings.profiles.iter_mut().find(|p| p.id == profile_id).ok_or("unknown profile")?;
        match &mut p.target {
            crate::settings::Target::Ssh { host_key, .. } => *host_key = Some(fingerprint),
            _ => return Err("not an SSH connection".into()),
        }
        settings.save().map_err(|e| e.to_string())?;
    }
    crate::connect_saved(&app, &profile_id, None, None).await
}

/// The `latest.json` entry of the Android app (written by the packages workflow).
const ANDROID_TARGET: &str = "android-aarch64";

/// Settings → About on Android: this version, and a newer one on the channel if there is one.
#[derive(serde::Serialize)]
pub(crate) struct UpdateInfo {
    version: String,
    channel: crate::update_channel::Channel,
    /// A newer version on the channel, and where its APK is.
    newer: Option<String>,
    url: Option<String>,
}

#[tauri::command]
pub(crate) async fn android_update(handle: AppHandle, app: State<'_, App>, check: bool) -> Result<UpdateInfo, String> {
    use crate::update_channel::Channel;
    let pref = app.settings.lock().unwrap().prefs.update_channel.clone();
    let channel = pref.as_deref().and_then(Channel::parse).unwrap_or(Channel::Releases);
    let current = handle.package_info().version.clone();
    let mut info = UpdateInfo { version: current.to_string(), channel, newer: None, url: None };
    if !check {
        return Ok(info);
    }
    #[derive(Deserialize)]
    struct Latest {
        version: String,
        #[serde(default)]
        platforms: std::collections::HashMap<String, Platform>,
    }
    #[derive(Deserialize)]
    struct Platform {
        url: String,
    }
    let net = blether_net::Net::trusted();
    let response = net.get(channel.url()).map_err(|e| e.to_string())?.send().await.map_err(|e| e.to_string())?;
    let response = response.error_for_status().map_err(|e| e.to_string())?;
    let latest: Latest = serde_json::from_slice(&response.bytes().await.map_err(|e| e.to_string())?).map_err(|e| format!("latest.json: {e}"))?;
    let newer = semver::Version::parse(latest.version.trim_start_matches('v')).map_err(|e| format!("version {}: {e}", latest.version))?;
    if newer > current
        && let Some(p) = latest.platforms.get(ANDROID_TARGET)
    {
        info.newer = Some(newer.to_string());
        info.url = Some(p.url.clone());
    }
    Ok(info)
}

/// Back with nothing open to close: Blether goes to the background, still connected.
#[tauri::command]
pub(crate) async fn to_background(webview: tauri::Webview, native: State<'_, Native>) -> Result<(), String> {
    native.call(&webview, "moveTaskToBack", serde_json::Value::Null).await.map(drop)
}
