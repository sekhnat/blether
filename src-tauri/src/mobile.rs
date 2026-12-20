//! The Android shell: Blether's own Kotlin plugin (`BletherPlugin.kt` in the Android project),
//! called from Rust only, through app commands (whose access the page already has).
//!
//! * Alerts become Android notifications (channel "Highlights and private messages"), with the
//!   buffer's last lines, Reply and Mark read; a tap opens the buffer, and reading the buffer
//!   anywhere removes them.
//! * "Stay connected in the background" runs `ConnectionService` (a foreground service with a
//!   persistent notification) while a connection is open or being opened; a connection that
//!   fails meanwhile is told in a "Disconnected" notification with Reconnect.
//! * Without it, Blether disconnects five minutes after leaving the screen and reconnects when
//!   it comes back (the local history and WeeChat's lines fill the gap, G19).

use parking_lot::Mutex;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, SystemTime};

use serde::Deserialize;
use tauri::plugin::{Builder, PluginHandle, TauriPlugin};
use tauri::{AppHandle, Manager, State, Wry};
use tokio::sync::watch;

use crate::App;
use crate::connections::Connections;
use crate::core::{Alert, AlertKind, ConnState, Problem, Status, UiEvent};
use crate::off_screen;
use crate::read_notices::{NoticeChange, ReadNotices};
use crate::runtime::{Runtime, Seen};
use crate::settings::Prefs;

/// How long Blether stays connected off screen without "Stay connected in the background".
const BACKGROUND_GRACE: Duration = Duration::from_secs(5 * 60);
/// Back on screen after this long away, the connection is checked at once (a ping with a short
/// timeout): it may have died while Android froze the app.
const CHECK_AFTER: Duration = Duration::from_secs(30);
/// How long a reply from a notification may take (Android allows its receiver about 10 s).
const REPLY_TIMEOUT: Duration = Duration::from_secs(8);
/// How long quitting waits for the connections to close (each tells WeeChat what was read);
/// the history is written after, whether they closed or not.
const QUIT_TIMEOUT: Duration = Duration::from_secs(3);
/// A push woke Blether (A1): how long it waits for the connection and sync…
const WAKE_CONNECT: Duration = Duration::from_secs(20);
/// …and then stays, for lines still arriving, before disconnecting again.
const WAKE_LINGER: Duration = Duration::from_secs(10);
/// [`wake`]'s answers to Kotlin (`WakeWorker`).
const WAKE_DONE: i32 = 0;
const WAKE_NEEDS_PASSWORD: i32 = 1;
/// Why a reply from a notification was not sent, when there is no connection.
const NOT_CONNECTED: &str = "Blether is not connected";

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

/// The JNI bridge with the app's Kotlin `Native` object (Native.kt), both ways. Its calls work
/// from any thread and without an activity, unlike the plugin's: Blether may run in the
/// background with none.
///
/// Both directions are checked when Blether starts (`register`): Kotlin's `external fun`s are
/// bound with `RegisterNatives` rather than found by symbol name, and every method Rust calls
/// is looked up. A mismatch is logged as `bridge: …` (the Android e2e test fails on it)
/// instead of failing the first time the call is made.
#[cfg(target_os = "android")]
mod bridge {
    use std::ffi::c_void;
    use std::sync::OnceLock;

    use jni::objects::{GlobalRef, JClass, JObject, JString, JValue, JValueOwned};
    use jni::sys::{jboolean, jfloat, jint, jstring};
    use jni::{JNIEnv, JavaVM, NativeMethod};

    static NATIVE: OnceLock<(JavaVM, GlobalRef)> = OnceLock::new();

    /// A static method of `Native` that Rust calls: its name and JNI signature.
    type Method = (&'static str, &'static str);
    const SERVICE_HIGHLIGHTS: Method = ("serviceHighlights", "(Z)V");
    const NOTIFY_MESSAGE: Method = ("notifyMessage", "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Z)V");
    const CANCEL_MESSAGES: Method = ("cancelMessages", "([Ljava/lang/String;)V");
    const KEEP_MESSAGES: Method = ("keepMessages", "(Ljava/lang/String;[Ljava/lang/String;)V");
    const SERVICE_START: Method = ("serviceStart", "(Ljava/lang/String;I)Z");
    const SERVICE_STOP: Method = ("serviceStop", "()V");
    const PROBLEM: Method = ("problem", "(Ljava/lang/String;Ljava/lang/String;)V");
    const CLEAR_PROBLEM: Method = ("clearProblem", "()V");
    const BOOT_CONFIG: Method = ("bootConfig", "(ZLjava/lang/String;Ljava/lang/String;Ljava/lang/String;)V");
    const APP_LOCK: Method = ("appLock", "(I)V");
    const PUSH_ENABLED: Method = ("pushEnabled", "(Z)V");
    const PUSH_PENDING: Method = ("pushPending", "()Ljava/lang/String;");
    const PUSH_CONFIGURED: Method = ("pushConfigured", "(Ljava/lang/String;)V");
    const FONT_SCALE: Method = ("fontScale", "()F");
    const SECRET_GET: Method = ("secretGet", "(Ljava/lang/String;)Ljava/lang/String;");
    const SECRET_SET: Method = ("secretSet", "(Ljava/lang/String;Ljava/lang/String;)Z");
    const SECRET_DELETE: Method = ("secretDelete", "(Ljava/lang/String;)V");
    const METHODS: &[Method] = &[
        SERVICE_HIGHLIGHTS,
        NOTIFY_MESSAGE,
        CANCEL_MESSAGES,
        KEEP_MESSAGES,
        SERVICE_START,
        SERVICE_STOP,
        PROBLEM,
        CLEAR_PROBLEM,
        BOOT_CONFIG,
        APP_LOCK,
        PUSH_ENABLED,
        PUSH_PENDING,
        PUSH_CONFIGURED,
        FONT_SCALE,
        SECRET_GET,
        SECRET_SET,
        SECRET_DELETE,
    ];

    fn native(name: &str, sig: &str, fn_ptr: *mut c_void) -> NativeMethod {
        NativeMethod { name: name.into(), sig: sig.into(), fn_ptr }
    }

    /// `Native.register()`, from `Native.init` before the app starts: binds Kotlin's
    /// `external fun`s and checks the methods Rust calls.
    // The JNI entry point: Android finds it by its exported name, so it cannot be mangled.
    #[allow(unsafe_code)]
    #[unsafe(no_mangle)]
    pub extern "system" fn Java_io_github_sekhnat_Blether_Native_register(mut env: JNIEnv, class: JClass) {
        crate::init_logging();
        let natives = [
            native("networkChanged", "()V", network_changed as *mut c_void),
            native("backPressed", "()V", back_pressed as *mut c_void),
            native("bootConnect", "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Z", boot_connect as *mut c_void),
            native("reconnect", "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Z", reconnect as *mut c_void),
            native("quit", "()V", quit as *mut c_void),
            native("reply", "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;", reply as *mut c_void),
            native("markRead", "(Ljava/lang/String;)V", mark_read as *mut c_void),
            native("fontScaleChanged", "(F)V", font_scale_changed as *mut c_void),
            native("unlocked", "()V", unlocked as *mut c_void),
            native("wake", "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)I", wake as *mut c_void),
            native("pushEndpointChanged", "(Ljava/lang/String;Ljava/lang/String;)Z", push_endpoint_changed as *mut c_void),
        ];
        if let Err(e) = env.register_native_methods(&class, &natives) {
            let _ = env.exception_clear();
            tracing::error!("bridge: Native's external functions: {e}");
        }
        for (name, sig) in METHODS {
            if env.get_static_method_id(&class, name, sig).is_err() {
                let _ = env.exception_clear();
                tracing::error!("bridge: Native.{name}{sig} is missing");
            }
        }
        let (Ok(vm), Ok(class)) = (env.get_java_vm(), env.new_global_ref(class)) else { return };
        let _ = NATIVE.set((vm, class));
    }

    /// `Native.networkChanged()`: the default network changed (Native.watchNetwork), so
    /// reconnect now.
    extern "system" fn network_changed(_env: JNIEnv, _class: JClass) {
        let Some(conns) = super::connections() else { return };
        tauri::async_runtime::spawn(async move {
            tracing::info!("network changed: reconnecting");
            for core in conns.cores() {
                core.network_changed().await;
            }
        });
    }

    /// `Native.unlocked()`: the app lock was opened (MainActivity). A notification tapped or a
    /// share while it was locked waited for this: taken now ([`super::take_requests`]).
    extern "system" fn unlocked(_env: JNIEnv, _class: JClass) {
        use tauri::Manager;
        let Some(handle) = super::app_handle() else { return };
        tauri::async_runtime::spawn(async move {
            let Some(window) = handle.get_webview_window("main") else { return };
            let (app, native) = (handle.state::<crate::App>(), handle.state::<super::Native>());
            super::take_requests(&app, window.as_ref(), &native).await;
        });
    }

    /// `Native.backPressed()`: Back with something open in the page (MainActivity's callback,
    /// enabled through `set_back_wanted`); the page closes it (App.svelte, `onBack`).
    extern "system" fn back_pressed(_env: JNIEnv, _class: JClass) {
        use tauri::Manager;
        if let Some(window) = super::app_handle().and_then(|app| app.get_webview_window("main")) {
            let _ = window.eval("window.__bletherBack?.()");
        }
    }

    fn dirs<'a>(env: &mut JNIEnv<'a>, config: &JString<'a>, data: &JString<'a>, cache: &JString<'a>) -> Option<weechat_local::Dirs> {
        let mut path = |s: &JString<'a>| env.get_string(s).map(|s| std::path::PathBuf::from(String::from(s))).ok();
        Some(weechat_local::Dirs { config: path(config)?, data: path(data)?, runtime: path(cache)? })
    }

    /// `Native.bootConnect(config, data, cache)`, from `ConnectionService` when the phone
    /// started: [`super::boot_connect`]. True if a connection is being made.
    extern "system" fn boot_connect<'a>(
        mut env: JNIEnv<'a>,
        _class: JClass<'a>,
        config: JString<'a>,
        data: JString<'a>,
        cache: JString<'a>,
    ) -> jboolean {
        let Some(dirs) = dirs(&mut env, &config, &data, &cache) else { return 0 };
        u8::from(tauri::async_runtime::block_on(async move { super::boot_connect(dirs, false) }))
    }

    /// `Native.reconnect(config, data, cache)`: the "Disconnected" notification's Reconnect
    /// ([`super::reconnect`]). True if a connection is being made.
    extern "system" fn reconnect<'a>(
        mut env: JNIEnv<'a>,
        _class: JClass<'a>,
        config: JString<'a>,
        data: JString<'a>,
        cache: JString<'a>,
    ) -> jboolean {
        let Some(dirs) = dirs(&mut env, &config, &data, &cache) else { return 0 };
        u8::from(super::reconnect(dirs))
    }

    /// `Native.wake(config, data, cache)`: a push (`WakeWorker`, A1): [`super::wake`].
    extern "system" fn wake<'a>(mut env: JNIEnv<'a>, _class: JClass<'a>, config: JString<'a>, data: JString<'a>, cache: JString<'a>) -> jint {
        let Some(dirs) = dirs(&mut env, &config, &data, &cache) else { return super::WAKE_DONE };
        super::wake(dirs)
    }

    /// `Native.pushEndpointChanged(id, endpoint)` (`PushService`): [`super::push_endpoint_changed`].
    extern "system" fn push_endpoint_changed<'a>(mut env: JNIEnv<'a>, _class: JClass<'a>, id: JString<'a>, endpoint: JString<'a>) -> jboolean {
        let (Ok(id), Ok(endpoint)) = (env.get_string(&id).map(String::from), env.get_string(&endpoint).map(String::from)) else { return 0 };
        u8::from(super::push_endpoint_changed(id, endpoint))
    }

    /// `Native.quit()`: the connection notification's Quit, before the process ends.
    extern "system" fn quit(_env: JNIEnv, _class: JClass) {
        super::quit();
    }

    /// `Native.reply(key, text)`: a reply typed into a notification (`key`: its buffer, see
    /// [`crate::read_notices::notice_key`]). Null if it was sent, else why not.
    extern "system" fn reply<'a>(mut env: JNIEnv<'a>, _class: JClass<'a>, key: JString<'a>, text: JString<'a>) -> jstring {
        let key = env.get_string(&key).map(String::from);
        let result = match (key, env.get_string(&text)) {
            (Ok(key), Ok(text)) => super::reply(&key, String::from(text)),
            (Err(e), _) | (_, Err(e)) => Err(e.to_string()),
        };
        match result {
            Ok(()) => std::ptr::null_mut(),
            Err(why) => env.new_string(why).map(|s| s.into_raw()).unwrap_or(std::ptr::null_mut()),
        }
    }

    /// `Native.markRead(key)`: a notification's Mark read.
    extern "system" fn mark_read<'a>(mut env: JNIEnv<'a>, _class: JClass<'a>, key: JString<'a>) {
        if let Ok(key) = env.get_string(&key) {
            super::mark_read(&String::from(key));
        }
    }

    /// `Native.fontScaleChanged(scale)`: Android's font size changed.
    extern "system" fn font_scale_changed(_env: JNIEnv, _class: JClass, scale: jfloat) {
        if let Some(app) = super::app_state() {
            app.shell.emit(crate::core::UiEvent::SystemFontScale { scale });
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

    /// Call one of [`METHODS`].
    fn call<'a>(env: &mut JNIEnv<'a>, class: &JClass, (name, sig): Method, args: &[JValue]) -> jni::errors::Result<JValueOwned<'a>> {
        env.call_static_method(class, name, sig, args)
    }

    fn string<'a>(env: &mut JNIEnv<'a>, s: &str) -> jni::errors::Result<JObject<'a>> {
        env.new_string(s).map(JObject::from)
    }

    fn strings<'a>(env: &mut JNIEnv<'a>, values: &[String]) -> jni::errors::Result<JObject<'a>> {
        let array = env.new_object_array(values.len() as i32, "java/lang/String", JObject::null())?;
        for (i, v) in values.iter().enumerate() {
            let s = env.new_string(v)?;
            env.set_object_array_element(&array, i as i32, &s)?;
            env.delete_local_ref(s)?;
        }
        Ok(JObject::from(array))
    }

    /// Lock after this many seconds off screen; -1: no lock.
    pub fn app_lock(after: i32) -> Result<(), String> {
        with(|env, class| call(env, class, APP_LOCK, &[JValue::Int(after)]).map(drop))
    }

    /// Whether pushes are acted on (`PushService`, preference `push_notifications`).
    pub fn push_enabled(on: bool) -> Result<(), String> {
        with(|env, class| call(env, class, PUSH_ENABLED, &[JValue::Bool(u8::from(on))]).map(drop))
    }

    pub fn boot_config(on: bool, dirs: &weechat_local::Dirs) -> Result<(), String> {
        with(|env, class| {
            let config = string(env, &dirs.config.to_string_lossy())?;
            let data = string(env, &dirs.data.to_string_lossy())?;
            let cache = string(env, &dirs.runtime.to_string_lossy())?;
            let args = [JValue::Bool(u8::from(on)), JValue::Object(&config), JValue::Object(&data), JValue::Object(&cache)];
            call(env, class, BOOT_CONFIG, &args).map(drop)
        })
    }

    pub fn service_highlights(on: bool) -> Result<(), String> {
        with(|env, class| call(env, class, SERVICE_HIGHLIGHTS, &[JValue::Bool(u8::from(on))]).map(drop))
    }

    pub fn notify_message(key: &str, title: &str, body: &str, nick: Option<&str>, reply: bool) -> Result<(), String> {
        with(|env, class| {
            let (key, title, body) = (string(env, key)?, string(env, title)?, string(env, body)?);
            let nick = match nick {
                Some(n) => string(env, n)?,
                None => JObject::null(),
            };
            let args = [JValue::Object(&key), JValue::Object(&title), JValue::Object(&body), JValue::Object(&nick), JValue::Bool(u8::from(reply))];
            call(env, class, NOTIFY_MESSAGE, &args).map(drop)
        })
    }

    pub fn cancel_messages(keys: &[String]) -> Result<(), String> {
        with(|env, class| {
            let keys = strings(env, keys)?;
            call(env, class, CANCEL_MESSAGES, &[JValue::Object(&keys)]).map(drop)
        })
    }

    pub fn keep_messages(profile_id: &str, keys: &[String]) -> Result<(), String> {
        with(|env, class| {
            let profile = string(env, profile_id)?;
            let keys = strings(env, keys)?;
            call(env, class, KEEP_MESSAGES, &[JValue::Object(&profile), JValue::Object(&keys)]).map(drop)
        })
    }

    pub fn service_start(text: &str, level: i32) -> Result<bool, String> {
        with(|env, class| {
            let text = string(env, text)?;
            call(env, class, SERVICE_START, &[JValue::Object(&text), JValue::Int(level)])?.z()
        })
    }

    pub fn service_stop() -> Result<(), String> {
        with(|env, class| call(env, class, SERVICE_STOP, &[]).map(drop))
    }

    pub fn problem(title: &str, text: &str) -> Result<(), String> {
        with(|env, class| {
            let (title, text) = (string(env, title)?, string(env, text)?);
            call(env, class, PROBLEM, &[JValue::Object(&title), JValue::Object(&text)]).map(drop)
        })
    }

    pub fn clear_problem() -> Result<(), String> {
        with(|env, class| call(env, class, CLEAR_PROBLEM, &[]).map(drop))
    }

    pub fn font_scale() -> Result<f32, String> {
        with(|env, class| call(env, class, FONT_SCALE, &[])?.f())
    }

    /// The push address a connection's WeeChat has not been given yet, and this device's id:
    /// `(id, endpoint)`.
    pub fn push_pending() -> Result<Option<(String, String)>, String> {
        with(|env, class| {
            let value = call(env, class, PUSH_PENDING, &[])?.l()?;
            if value.is_null() {
                return Ok(None);
            }
            let text: String = env.get_string(&JString::from(value))?.into();
            Ok(text.split_once(' ').map(|(id, endpoint)| (id.to_owned(), endpoint.to_owned())))
        })
    }

    /// Every connection's WeeChat pings `endpoint`.
    pub fn push_configured(endpoint: &str) -> Result<(), String> {
        with(|env, class| {
            let endpoint = string(env, endpoint)?;
            call(env, class, PUSH_CONFIGURED, &[JValue::Object(&endpoint)]).map(drop)
        })
    }

    pub fn secret_get(account: &str) -> Result<Option<String>, String> {
        with(|env, class| {
            let account = string(env, account)?;
            let value = call(env, class, SECRET_GET, &[JValue::Object(&account)])?.l()?;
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
            call(env, class, SECRET_SET, &[JValue::Object(&account), JValue::Object(&value)])?.z()
        })
    }

    pub fn secret_delete(account: &str) -> Result<(), String> {
        with(|env, class| {
            let account = string(env, account)?;
            call(env, class, SECRET_DELETE, &[JValue::Object(&account)]).map(drop)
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
            }
            #[cfg(not(target_os = "android"))]
            let _ = (app, api);
            Ok(())
        })
        .build()
}

/// A JNI call off the core's tasks (it may wait for Android's main thread), logged if it fails.
/// The calls run one at a time in the order made ([`crate::ordered`]): a notification is
/// posted before it is cancelled, a problem shown before it is cleared, and settings applied
/// as last changed.
fn in_background(what: &'static str, f: impl FnOnce() -> Result<(), String> + Send + 'static) {
    static JNI_CALLS: std::sync::LazyLock<crate::ordered::Ordered> = std::sync::LazyLock::new(|| crate::ordered::Ordered::new("android-calls"));
    JNI_CALLS.run(move || {
        if let Err(e) = f() {
            tracing::warn!("{what}: {e}");
        }
    });
}

/// The connection notification's status light (`Notifications.connection`).
const LEVEL_ON_THE_WAY: i32 = 0;
const LEVEL_CONNECTED: i32 = 1;

/// Show a notification about the background connection (`title`, and `text` saying why),
/// with Reconnect.
fn problem(title: &'static str, text: String) {
    tracing::info!("background connection: {title}: {text}");
    in_background("problem notification", move || bridge::problem(title, &text));
}

/// What the Android shell keeps track of.
pub(crate) struct Mobile {
    /// The preference `background_connection`.
    background: AtomicBool,
    /// The state of each open connection, as last seen (by profile id).
    states: Mutex<BTreeMap<String, ConnState>>,
    /// What the background service should show, and its status light (`None`: not running);
    /// its worker applies the latest value, in order.
    service: watch::Sender<Option<(String, i32)>>,
    /// The page is on screen.
    visible: AtomicBool,
    /// Off screen since (wall clock: a frozen process does not run timers, so the time away
    /// is checked when Blether comes back), and which time that was.
    hidden: Mutex<Option<SystemTime>>,
    hidden_generation: AtomicU64,
    /// The profiles disconnected because Blether was off screen, to reconnect on return.
    parked: Mutex<Vec<String>>,
    /// Notifications were asked for in this run.
    asked_notifications: AtomicBool,
    /// SSH keys generated or imported in the connection form, by public line, until the
    /// connection is saved (their private half never goes to the page). See [`hold_key`].
    pending_keys: Mutex<std::collections::VecDeque<(String, String)>>,
}

impl Mobile {
    pub(crate) fn new(background: bool) -> Mobile {
        let (service, mut wanted) = watch::channel::<Option<(String, i32)>>(None);
        // The service is started and stopped through `bridge`, which works with no activity:
        // the state can change while Blether runs in the background (reconnecting, failing).
        // Kotlin starts it too (when the phone starts, for Reconnect), so it is always stopped
        // when not wanted (stopping one that does not run does nothing).
        tauri::async_runtime::spawn(async move {
            while wanted.changed().await.is_ok() {
                let want = wanted.borrow_and_update().clone();
                let starting = want.is_some();
                let result = tauri::async_runtime::spawn_blocking(move || match &want {
                    Some((text, level)) => {
                        bridge::service_start(text, *level).and_then(|ok| if ok { Ok(()) } else { Err("Android refused to start it".into()) })
                    }
                    None => bridge::service_stop(),
                })
                .await;
                match result {
                    Ok(Ok(())) => {}
                    Ok(Err(e)) => {
                        tracing::warn!("background connection: {e}");
                        // Android 12 and later refuse to start it from the background: say so,
                        // with Reconnect (a notification's button may start it).
                        if starting {
                            problem("Not staying connected", "Android did not let Blether keep the connection in the background".into());
                        }
                    }
                    Err(e) => tracing::warn!("background connection: {e}"),
                }
            }
        });
        Mobile {
            background: AtomicBool::new(background),
            states: Mutex::new(BTreeMap::new()),
            service,
            visible: AtomicBool::new(false),
            hidden: Mutex::new(None),
            hidden_generation: AtomicU64::new(0),
            parked: Mutex::new(Vec::new()),
            asked_notifications: AtomicBool::new(false),
            pending_keys: Mutex::default(),
        }
    }

    /// The service's notification for the connections' states, while it should run.
    fn service_text(&self, states: &[ConnState]) -> Option<(String, i32)> {
        if !self.background.load(Ordering::Relaxed) {
            return None;
        }
        service_text(states)
    }

    fn update_service(&self) {
        let states: Vec<ConnState> = self.states.lock().values().copied().collect();
        let text = self.service_text(&states);
        self.service.send_if_modified(|current| {
            let changed = *current != text;
            *current = text;
            changed
        });
    }

    /// A status the core sent to the UI. With "Stay connected in the background" on and
    /// Blether off screen, a connection that fails is told in a notification (the service's
    /// own one goes with the service), gone again once Blether connects.
    pub(crate) fn status_changed(&self, profile_id: &str, status: &Status) {
        let (previous, others_failed, several) = {
            let mut states = self.states.lock();
            let previous = match status.state {
                // Closed (or never opened): no longer one of the connections.
                ConnState::Idle if status.profile_id.is_none() => states.remove(profile_id),
                state => states.insert(profile_id.to_owned(), state),
            };
            let others_failed = states.iter().any(|(p, s)| p != profile_id && *s == ConnState::Failed);
            (previous.unwrap_or(ConnState::Idle), others_failed, states.len() > 1)
        };
        self.update_service();
        if previous == status.state {
            return;
        }
        if status.state == ConnState::Connected {
            push_catch_up();
        }
        match status.state {
            ConnState::Failed if self.background.load(Ordering::Relaxed) && !self.visible.load(Ordering::Relaxed) => {
                let why = match &status.problem {
                    Some(Problem::PasswordRequired | Problem::TotpRequired) => "open Blether to sign in".to_owned(),
                    _ => status.message.clone().unwrap_or_else(|| "the connection failed".into()),
                };
                // With several connections, which one.
                let why = match profile_name(profile_id).filter(|_| several) {
                    Some(name) => format!("{name}: {why}"),
                    None => why,
                };
                problem("Disconnected", why);
            }
            ConnState::Connecting | ConnState::Connected if !others_failed => in_background("problem notification", bridge::clear_problem),
            _ => {}
        }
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

/// The background service's notification for the open connections' states: none when none
/// is connected or on its way.
fn service_text(states: &[ConnState]) -> Option<(String, i32)> {
    let connected = states.iter().filter(|s| **s == ConnState::Connected).count();
    let on_the_way = states.iter().filter(|s| matches!(s, ConnState::Connecting | ConnState::Reconnecting)).count();
    let live = connected + on_the_way;
    match (live, connected, on_the_way) {
        (0, _, _) => None,
        (1, 1, _) => Some(("Connected to WeeChat".into(), LEVEL_CONNECTED)),
        (1, _, _) if states.contains(&ConnState::Connecting) => Some(("Connecting to WeeChat…".into(), LEVEL_ON_THE_WAY)),
        (1, _, _) => Some(("Reconnecting to WeeChat…".into(), LEVEL_ON_THE_WAY)),
        (n, c, 0) if c == n => Some((format!("Connected to {n} WeeChats"), LEVEL_CONNECTED)),
        (n, c, _) => Some((format!("Connected to {c} of {n} WeeChats…"), LEVEL_ON_THE_WAY)),
    }
}

/// A profile's name, for notifications (once Tauri runs).
fn profile_name(profile_id: &str) -> Option<String> {
    app_state().and_then(|app| app.settings.lock().profile(profile_id).map(|p| p.name.clone()))
}

/// The process's one [`Mobile`]: the core reports to it from its first start, which may be
/// before Tauri's (connect on boot).
static MOBILE: OnceLock<Mobile> = OnceLock::new();

/// Make the [`Mobile`] state (once; later calls keep the first).
pub(crate) fn init(prefs: &Prefs) -> &'static Mobile {
    MOBILE.get_or_init(|| Mobile::new(prefs.background_connection))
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
    let highlights = prefs.service_highlights();
    let lock = prefs.lock_after().map_or(-1, |s| s as i32);
    let push = prefs.push_notifications;
    let boot = DIRS.get().map(|dirs| (prefs.boots(), dirs.clone()));
    in_background("Android settings", move || {
        bridge::service_highlights(highlights)?;
        bridge::app_lock(lock)?;
        bridge::push_enabled(push)?;
        if let Some((on, dirs)) = boot {
            bridge::boot_config(on, &dirs)?;
        }
        Ok(())
    });
}

/// What runs in this process ([`crate::runtime`]): nothing yet, connections started with no
/// window (when the phone started, for a push or a notification's Reconnect), or the app,
/// once its state exists (its window's setup takes over connections started with no window).
pub(crate) static RUNTIME: Runtime<crate::Started, &'static AppHandle> = Runtime::new();

/// Start with no window and connect to the profiles open when Blether last ran, as on launch: when
/// the phone started (Kotlin `BootReceiver` → `ConnectionService` → `Native.bootConnect`,
/// with connect on boot on), or for Reconnect in a process that has no core (`force`, which
/// skips that setting). The activity attaches to it when opened. False if nothing connects
/// (the service then stops). Must run in the async runtime's context.
pub(crate) fn boot_connect(dirs: weechat_local::Dirs, force: bool) -> bool {
    remember_dirs(&dirs);
    weechat_local::set_dirs(dirs);
    // Waits for a start under way (the window's, or another with no window).
    let starting = match RUNTIME.start_headless() {
        Ok(starting) => starting,
        Err(Seen::Headless(_)) => return true,
        // The window started meanwhile: its connections are the ones (as on launch).
        Err(Seen::Full(handle)) => {
            tracing::info!("started with no window: the window has the connections");
            return !handle.state::<App>().conns.ids().is_empty();
        }
        Err(Seen::Empty) => return false,
    };
    let mut settings = crate::Settings::load();
    if !force && !settings.prefs.boots() {
        tracing::info!("phone started: connect on boot is off");
        return false;
    }
    // Only those that connect without a password prompt.
    let profiles = settings.profiles.clone();
    settings.open_profiles.retain(|id| profiles.iter().any(|p| &p.id == id && crate::remembers_password(p)));
    if settings.open_profiles.is_empty() {
        tracing::info!("no connection to make without a password prompt");
        return false;
    }
    tracing::info!("connecting to {} profile(s) with no window", settings.open_profiles.len());
    init(&settings.prefs);
    let started = crate::start_core(Arc::new(crate::TauriShell::new(&settings)), &settings, false);
    // No page shows what arrives: what was missed is notified (A1).
    started.conns.mark_off_screen(true);
    crate::connect_open(&started.conns, &settings, &started.history);
    starting.headless(Some(started));
    true
}

/// The profiles to connect without a password prompt: `ids` that remember theirs (or have one
/// typed in this run).
fn connectable(settings: &crate::Settings, session: &std::collections::HashMap<String, String>, ids: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for id in ids {
        let ok = settings.profile(id).is_some_and(crate::remembers_password) || session.contains_key(id);
        if ok && !out.contains(id) {
            out.push(id.clone());
        }
    }
    out
}

/// The "Disconnected" notification's Reconnect (`ConnectionService`, which runs again):
/// connect the profiles open (those that failed, and the others), with the app's
/// connections, those started with no window, or new ones if the process has none. False if
/// nothing connects.
fn reconnect(dirs: weechat_local::Dirs) -> bool {
    if let Some(app) = app_state() {
        let profiles = {
            let settings = app.settings.lock();
            let mut ids = app.conns.ids();
            ids.extend(settings.open_profiles.iter().cloned());
            ids.dedup();
            ids
        };
        tracing::info!("reconnecting from the notification");
        let mut any = false;
        for profile in profiles {
            let wanted = app.conns.get(&profile).is_none_or(|c| matches!(c.status().state, ConnState::Failed | ConnState::Idle));
            if !wanted {
                any = true;
                continue;
            }
            let connected = tauri::async_runtime::block_on(crate::connect_saved(&app, &profile, None, None));
            any |= connected.is_ok() && app.conns.get(&profile).is_some_and(|c| c.status().state != ConnState::Failed);
        }
        return any;
    }
    if let Seen::Headless(started) = RUNTIME.seen() {
        let mut settings = crate::Settings::load();
        settings.open_profiles = connectable(&settings, &Default::default(), &settings.open_profiles);
        if settings.open_profiles.is_empty() {
            return false;
        }
        tracing::info!("reconnecting from the notification, with no window");
        tauri::async_runtime::block_on(async { crate::connect_open(&started.conns, &settings, &started.history) });
        return true;
    }
    tauri::async_runtime::block_on(async move { boot_connect(dirs, true) })
}

/// A push woke Blether (A1: WeeChat's trigger saw a highlight or a private message): connect
/// briefly, off screen, so the sync notifies what arrived ([`crate::core::Core::notify_missed`]),
/// then disconnect again, unless the page came on screen or "Stay connected" is on meanwhile.
/// A connection already there is only checked. Runs in `WakeWorker`'s thread; Android keeps
/// the process for it. [`WAKE_NEEDS_PASSWORD`] if nothing can connect without a prompt.
fn wake(dirs: weechat_local::Dirs) -> i32 {
    let visible = || get().is_some_and(|m| m.visible.load(Ordering::Relaxed));
    let staying = || get().is_some_and(|m| m.background.load(Ordering::Relaxed));
    tauri::async_runtime::block_on(async move {
        // Connections there already are only checked.
        let live: Vec<_> =
            connections().map(|c| c.cores()).unwrap_or_default().into_iter().filter(|c| off_screen::is_live(c.status().state)).collect();
        if !live.is_empty() && !visible() {
            tracing::info!("wake: already connected: checking the connections");
            for core in &live {
                core.check_now().await;
            }
        }

        // The profiles open (parked off screen, or open when Blether last ran) but not
        // connected: with the app's connections, those started with no window, or new ones.
        let mut woken: Vec<String> = Vec::new();
        let conns = if let Some(app) = app_state() {
            let profiles = {
                let settings = app.settings.lock();
                let mut ids = get().map(|m| m.parked.lock().clone()).unwrap_or_default();
                ids.extend(settings.open_profiles.iter().cloned());
                // Failed ones too: a push is a reason to try again.
                ids.retain(|id| off_screen::wants_connecting(app.conns.get(id).map(|c| c.status().state)));
                connectable(&settings, &app.session_password.lock(), &ids)
            };
            if profiles.is_empty() && live.is_empty() {
                tracing::info!("wake: no connection to make without a password prompt");
                return WAKE_NEEDS_PASSWORD;
            }
            if !visible() {
                app.conns.set_off_screen(true).await;
            }
            for profile in &profiles {
                tracing::info!("wake: connecting");
                if let Err(e) = crate::connect_saved(&app, profile, None, None).await {
                    tracing::warn!("wake: {e}");
                }
            }
            woken = profiles;
            app.conns.clone()
        } else if let Seen::Headless(started) = RUNTIME.seen() {
            let (conns, history) = (&started.conns, &started.history);
            let mut settings = crate::Settings::load();
            let mut ids = settings.open_profiles.clone();
            ids.retain(|id| off_screen::wants_connecting(conns.get(id).map(|c| c.status().state)));
            settings.open_profiles = connectable(&settings, &Default::default(), &ids);
            if !settings.open_profiles.is_empty() {
                tracing::info!("wake: connecting, with no window");
                conns.mark_off_screen(true);
                crate::connect_open(conns, &settings, history);
                woken = settings.open_profiles.clone();
            } else if live.is_empty() {
                tracing::info!("wake: no connection to make without a password prompt");
                return WAKE_NEEDS_PASSWORD;
            }
            conns.clone()
        } else {
            tracing::info!("wake: starting with no window");
            if !boot_connect(dirs, true) {
                return WAKE_NEEDS_PASSWORD;
            }
            let Some(conns) = connections() else { return WAKE_DONE };
            woken = conns.ids();
            conns
        };
        if visible() && woken.is_empty() {
            return WAKE_DONE;
        }

        // Only those this push connected are waited for: one failing, or one connected before,
        // does not hold it.
        let settled = || off_screen::settled(woken.iter().map(|p| conns.get(p).map(|c| c.status().state)));
        let start = tokio::time::Instant::now();
        while !settled() && start.elapsed() < WAKE_CONNECT {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        if !settled() {
            tracing::warn!("wake: not every connection is up after {} s", WAKE_CONNECT.as_secs());
        }
        tokio::time::sleep(WAKE_LINGER).await;
        if visible() || staying() {
            tracing::info!("wake: staying connected");
            return WAKE_DONE;
        }
        tracing::info!("wake: disconnecting");
        // Checked before each close: on screen or "Stay connected" meanwhile keeps the rest,
        // and one closed by hand meanwhile is neither closed nor connected again on screen.
        let parks = app_state().is_some();
        off_screen::close_while(
            &woken,
            || !visible() && !staying(),
            |p| conns.get(p).is_some_and(|c| c.status().state != ConnState::Idle),
            |p: String| {
                // Reconnected when Blether comes back on screen, as after five minutes off it.
                if parks && let Some(m) = get() {
                    off_screen::park(&mut m.parked.lock(), [p.clone()]);
                }
                let conns = conns.clone();
                async move { conns.close(&p).await }
            },
        )
        .await;
        WAKE_DONE
    })
}

/// The app's state, once Tauri runs (the activity was opened in this process).
fn app_state() -> Option<tauri::State<'static, App>> {
    app_handle().map(|handle| handle.state::<App>())
}

/// The app, once its state exists (not while its window is set up).
fn app_handle() -> Option<&'static AppHandle> {
    match RUNTIME.seen() {
        Seen::Full(handle) => Some(handle),
        _ => None,
    }
}

/// Quit from the connection notification: close the connection and write what is queued for
/// the local history, before Kotlin ends the process.
fn quit() {
    tracing::info!("quitting");
    // Settings changed within their save delay are written too.
    if let Some(app) = app_state() {
        app.flush_settings();
    }
    let Some(conns) = connections() else { return };
    tauri::async_runtime::block_on(crate::bounded::quit_all(
        conns.cores(),
        QUIT_TIMEOUT,
        async |core| core.disconnect().await,
        async |core| {
            let _ = tauri::async_runtime::spawn_blocking(move || core.flush_history()).await;
        },
    ));
}

/// A reply typed into a notification (`key`: its buffer): sent to its buffer, which is then
/// read (its notification goes with that). Not sent unless its connection is up and knows the
/// buffer.
fn reply(key: &str, text: String) -> Result<(), String> {
    let conns = connections().ok_or(NOT_CONNECTED)?;
    let buffer_id = conns.notice_buffer(key).ok_or(NOT_CONNECTED)?;
    // Sent and marked read within the limit, as a whole: Android waits for the answer.
    tauri::async_runtime::block_on(crate::bounded::within(REPLY_TIMEOUT, async move {
        match conns.send_input(buffer_id, &text).await {
            Err(e) if e == "not connected" || e == "unknown buffer" => return Err(NOT_CONNECTED.to_owned()),
            Err(e) => return Err(e),
            Ok(()) => {}
        }
        tracing::info!("replied from a notification");
        conns.mark_read_from_notification(buffer_id).await;
        Ok(())
    }))
}

/// A notification's Mark read (`key`: its buffer).
fn mark_read(key: &str) {
    let Some(conns) = connections() else { return };
    let Some(buffer_id) = conns.notice_buffer(key) else { return };
    tauri::async_runtime::block_on(async move { conns.mark_read_from_notification(buffer_id).await });
}

/// A profile closed while off screen (or as if it were): connected again on return.
pub(crate) fn park(profile_id: &str) {
    if let Some(m) = get() {
        let mut parked = m.parked.lock();
        if !parked.iter().any(|p| p == profile_id) {
            parked.push(profile_id.to_owned());
        }
    }
}

/// The running connections: the app's, or those started with no window.
pub(crate) fn connections() -> Option<Arc<Connections>> {
    match RUNTIME.seen() {
        Seen::Full(handle) => Some(handle.state::<App>().conns.clone()),
        Seen::Headless(started) => Some(started.conns),
        Seen::Empty => None,
    }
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
                if app.shell.channel.lock().is_some() {
                    app.shell.emit(UiEvent::IrcLink { link });
                } else {
                    *app.pending_link.lock() = Some(link);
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
/// channel's, in Android's settings), with Reply for lines.
pub(crate) fn alert(alert: Alert) {
    if !alert.notify {
        return;
    }
    let Some(key) = connections().and_then(|c| c.notice_key(alert.buffer_id)) else { return };
    let reply = alert.kind == AlertKind::Line;
    in_background("notification", move || bridge::notify_message(&key, &alert.title, &alert.body, alert.nick.as_deref(), reply));
}

/// Buffers of a connection (`profile_id`) were read, or it synced: their notifications go. A
/// sync clears only that connection's notifications (those of an earlier run of it too): each
/// notification names its connection ([`crate::read_notices::notice_key`]).
pub(crate) fn read_notices(profile_id: Option<&str>, read: ReadNotices) {
    let Some(conns) = connections() else { return };
    let Some(change) = crate::read_notices::keyed(read, profile_id, |b| conns.local(b)) else { return };
    in_background("clearing notifications", move || match change {
        NoticeChange::Cancel(keys) => bridge::cancel_messages(&keys),
        NoticeChange::KeepOnly { profile, keep } => bridge::keep_messages(&profile, &keep),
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
    mobile.visible.store(visible, Ordering::Relaxed);
    let generation = mobile.hidden_generation.fetch_add(1, Ordering::SeqCst) + 1;
    if !visible {
        *mobile.hidden.lock() = Some(SystemTime::now());
        // Android may end a process off screen without telling it.
        let h = handle.clone();
        tauri::async_runtime::spawn_blocking(move || h.state::<App>().flush_settings());
        app.conns.set_off_screen(true).await;
        if mobile.background.load(Ordering::Relaxed) {
            return Ok(());
        }
        let h = handle.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(BACKGROUND_GRACE).await;
            let mobile = state();
            // Still off screen, as when this was planned, with "Stay connected" off: checked
            // again before each close, which waits.
            let still = || mobile.hidden_generation.load(Ordering::SeqCst) == generation && !mobile.background.load(Ordering::Relaxed);
            if !still() {
                return;
            }
            let app = h.state::<App>();
            let open = app.conns.ids();
            if !open.is_empty() {
                tracing::info!("off screen for {} minutes: disconnecting until Blether is back", BACKGROUND_GRACE.as_secs() / 60);
                off_screen::close_while(
                    &open,
                    still,
                    |p| app.conns.get(p).is_some(),
                    |p: String| {
                        // Parked first (added to any parked by a push): coming back on screen
                        // during the close connects it again.
                        off_screen::park(&mut mobile.parked.lock(), [p.clone()]);
                        let conns = app.conns.clone();
                        async move { conns.close(&p).await }
                    },
                )
                .await;
            }
        });
        return Ok(());
    }

    // Back on screen.
    app.conns.set_off_screen(false).await;
    let away = mobile.hidden.lock().take().and_then(|t| t.elapsed().ok());
    let mut reconnect = std::mem::take(&mut *mobile.parked.lock());
    let stale = !mobile.background.load(Ordering::Relaxed) && away.is_some_and(|a| a >= BACKGROUND_GRACE);
    if stale {
        // Frozen before the timer ran: the connections are likely dead without knowing it yet.
        for (profile, core) in app.conns.all() {
            if core.status().state != ConnState::Idle {
                app.conns.close(&profile).await;
                reconnect.push(profile);
            }
        }
    }
    reconnect.dedup();
    for profile in &reconnect {
        tracing::info!("back on screen: reconnecting");
        if let Err(e) = crate::connect_saved(&app, profile, None, None).await {
            tracing::warn!("reconnecting: {e}");
        }
    }
    if away.is_some_and(|a| a >= CHECK_AFTER) {
        for core in app.conns.cores().into_iter().filter(|c| c.status().state == ConnState::Connected) {
            tracing::info!("back on screen: checking the connection");
            core.check_now().await;
        }
    }

    if !mobile.asked_notifications.swap(true, Ordering::SeqCst) && app.settings.lock().prefs.notifications {
        let _ = native.call(&webview, "requestNotifications", serde_json::Value::Null).await;
    }

    take_requests(&app, &webview, &native).await;
    Ok(())
}

/// What Android left for the page: a notification tapped (open its buffer, with an unsent
/// reply), or something shared into Blether (ask where it goes). None while the app lock is
/// shut: then they are taken once it opens (`Native.unlocked`).
pub(crate) async fn take_requests(app: &App, webview: &tauri::Webview, native: &Native) {
    #[derive(Deserialize)]
    struct OpenRequest {
        /// The notification's buffer ([`crate::read_notices::notice_key`]).
        buffer: Option<String>,
        text: Option<String>,
    }
    match native.call(webview, "takeOpenRequest", serde_json::Value::Null).await.map(serde_json::from_value::<OpenRequest>) {
        Ok(Ok(OpenRequest { buffer: Some(key), text })) => match app.conns.notice_buffer_to_open(&key) {
            Some(buffer_id) => {
                tracing::info!("opening buffer {buffer_id} from a notification");
                app.shell.emit(UiEvent::OpenBuffer { buffer_id, text });
            }
            // Of an earlier version (an app-wide id, which names no connection now).
            None => tracing::info!("a notification of an earlier version tapped: its buffer is not known"),
        },
        Ok(Ok(_)) => {}
        Ok(Err(e)) => tracing::warn!("takeOpenRequest: {e}"),
        Err(e) => tracing::warn!("{e}"),
    }

    #[derive(Deserialize)]
    struct ShareRequest {
        text: Option<String>,
        path: Option<String>,
    }
    match native.call(webview, "takeShareRequest", serde_json::Value::Null).await.map(serde_json::from_value::<ShareRequest>) {
        Ok(Ok(ShareRequest { text, path })) if text.is_some() || path.is_some() => {
            tracing::info!("shared into Blether: {}", if path.is_some() { "a file" } else { "text" });
            // The person picked the file in the share sheet: it may be read for an upload
            // (crate::chosen), as one chosen in Blether's own dialog.
            if let Some(p) = &path {
                webview.app_handle().state::<crate::chosen::Chosen>().allow(p.clone());
            }
            app.shell.emit(UiEvent::Share { text, path, unreadable: false });
        }
        Ok(Ok(_)) => {}
        Ok(Err(e)) => tracing::warn!("takeShareRequest: {e}"),
        // A shared file that could not be read (Kotlin rejects): the page says so.
        Err(e) => {
            tracing::warn!("{e}");
            app.shell.emit(UiEvent::Share { text: None, path: None, unreadable: true });
        }
    }
}

/// Android's font size (1 = default): the page's text is scaled by it (MainActivity keeps the
/// WebView's own text zoom at 100 %, which would grow the text but not the columns around it).
#[tauri::command]
pub(crate) async fn system_font_scale() -> f32 {
    tauri::async_runtime::spawn_blocking(bridge::font_scale).await.map_err(|e| e.to_string()).and_then(|r| r).unwrap_or_else(|e| {
        tracing::warn!("font scale: {e}");
        1.0
    })
}

/// A menu opened with a long press: a short vibration (as Android's own long presses give,
/// following the system's haptics setting).
#[tauri::command]
pub(crate) async fn haptic(webview: tauri::Webview, native: State<'_, Native>) -> Result<(), String> {
    native.call(&webview, "haptic", serde_json::Value::Null).await.map(drop)
}

/// Whether Back has something to close in the page. Without, MainActivity moves Blether to
/// the background at once (as Home does), with no round trip through the page.
#[tauri::command]
pub(crate) async fn set_back_wanted(webview: tauri::Webview, native: State<'_, Native>, wanted: bool) -> Result<(), String> {
    native.call(&webview, "setBackWanted", serde_json::json!({ "wanted": wanted })).await.map(drop)
}

/// Whether the app lock can be turned on: the phone has a screen lock (PIN, pattern, password
/// or a fingerprint).
#[tauri::command]
pub(crate) async fn app_lock_available(webview: tauri::Webview, native: State<'_, Native>) -> Result<bool, String> {
    let answer = native.call(&webview, "appLockAvailable", serde_json::Value::Null).await?;
    Ok(answer.get("available").and_then(|v| v.as_bool()).unwrap_or(false))
}

/// Push notifications (A1), as Android keeps them (`PushService`): the UnifiedPush
/// distributors installed, the one chosen, the endpoint it gave, this device's trigger id and
/// the endpoint set up in WeeChat, and when the last push came.
#[tauri::command]
pub(crate) async fn push_state(webview: tauri::Webview, native: State<'_, Native>) -> Result<serde_json::Value, String> {
    native.call(&webview, "pushState", serde_json::Value::Null).await
}

/// Use this distributor (a package name), which gives an endpoint shortly.
#[tauri::command]
pub(crate) async fn push_register(webview: tauri::Webview, native: State<'_, Native>, distributor: String) -> Result<(), String> {
    native.call(&webview, "pushRegister", serde_json::json!({ "distributor": distributor })).await.map(drop)
}

/// Add this device's trigger to WeeChat, pinging the endpoint the distributor gave.
#[tauri::command]
pub(crate) async fn push_setup(webview: tauri::Webview, app: State<'_, App>, native: State<'_, Native>) -> Result<(), String> {
    let state = native.call(&webview, "pushState", serde_json::Value::Null).await?;
    let endpoint = state.get("endpoint").and_then(|v| v.as_str()).ok_or("no push address yet")?;
    let id = state.get("id").and_then(|v| v.as_str()).map(str::to_owned).unwrap_or_else(crate::push::new_id);
    in_every_weechat(&app.conns, &crate::push::setup_commands(&id, endpoint)?).await?;
    tracing::info!("push: trigger set up in WeeChat");
    native.call(&webview, "pushConfigured", serde_json::json!({ "id": id, "endpoint": endpoint })).await.map(drop)
}

/// Ping the endpoint once from WeeChat, as the trigger would.
#[tauri::command]
pub(crate) async fn push_test(webview: tauri::Webview, app: State<'_, App>, native: State<'_, Native>) -> Result<(), String> {
    let state = native.call(&webview, "pushState", serde_json::Value::Null).await?;
    let endpoint = state.get("endpoint").and_then(|v| v.as_str()).ok_or("no push address yet")?;
    in_every_weechat(&app.conns, &[crate::push::ping_command(endpoint)?]).await
}

/// Run commands in every connected WeeChat's core buffer (each has this device's trigger). An
/// error if none is connected, or one failed.
async fn in_every_weechat(conns: &Connections, commands: &[String]) -> Result<(), String> {
    let connected: Vec<_> = conns.cores().into_iter().filter(|c| c.status().state == ConnState::Connected).collect();
    if connected.is_empty() {
        return Err("not connected".into());
    }
    for core in connected {
        core.run_commands(crate::push::CORE_BUFFER, commands).await?;
    }
    Ok(())
}

/// Stop: the trigger leaves WeeChat (if connected) and the distributor forgets Blether.
#[tauri::command]
pub(crate) async fn push_remove(webview: tauri::Webview, app: State<'_, App>, native: State<'_, Native>) -> Result<(), String> {
    let state = native.call(&webview, "pushState", serde_json::Value::Null).await?;
    let weechat = match state.get("id").and_then(|v| v.as_str()) {
        Some(id) => in_every_weechat(&app.conns, &crate::push::remove_commands(id)?).await,
        None => Ok(()),
    };
    native.call(&webview, "pushUnregister", serde_json::Value::Null).await?;
    weechat.map_err(|e| format!("Push is off here, but WeeChat's trigger stays until removed while connected ({e})"))
}

/// The distributor gave a new endpoint (`PushService`): WeeChat's trigger is set up with it
/// now in every WeeChat connected. True if that is every connection open: Kotlin then keeps it
/// as the address WeeChat pings. Otherwise the others get it as they connect
/// ([`push_catch_up`]).
fn push_endpoint_changed(id: String, endpoint: String) -> bool {
    let Some(conns) = connections() else { return false };
    let done = tauri::async_runtime::block_on(async move { push_set_up(&conns, &id, &endpoint).await });
    tracing::info!("push: new address: {}", if done { "every WeeChat's trigger updated" } else { "set up as each connects" });
    done
}

/// Set the trigger up with `endpoint` in every connected WeeChat: true if every connection
/// open is connected and took it.
async fn push_set_up(conns: &Connections, id: &str, endpoint: &str) -> bool {
    let Ok(commands) = crate::push::setup_commands(id, endpoint) else { return false };
    if let Err(e) = in_every_weechat(conns, &commands).await {
        tracing::info!("push: the new address not set up: {e}");
        return false;
    }
    let open = match app_state() {
        Some(app) => app.settings.lock().open_profiles.clone(),
        None => crate::Settings::load().open_profiles,
    };
    off_screen::all_connected(&open, |p| conns.get(p).map(|c| c.status().state))
}

/// A connection came up: if the push address changed while some were not connected, the
/// connected WeeChats get it, and Kotlin keeps it once every connection open has it.
fn push_catch_up() {
    tauri::async_runtime::spawn(async {
        let Ok(Ok(Some((id, endpoint)))) = tauri::async_runtime::spawn_blocking(bridge::push_pending).await else { return };
        let Some(conns) = connections() else { return };
        if push_set_up(&conns, &id, &endpoint).await {
            tracing::info!("push: every WeeChat's trigger has the new address");
            in_background("push address", move || bridge::push_configured(&endpoint));
        }
    });
}

/// The theme's background behind Android's status and navigation bars (`#rrggbb`), and
/// whether it is light, for dark icons.
#[tauri::command]
pub(crate) async fn system_bars(webview: tauri::Webview, native: State<'_, Native>, color: String, light: bool) -> Result<(), String> {
    native.call(&webview, "setBars", serde_json::json!({ "color": color, "light": light })).await.map(drop)
}

/// A new key for an SSH connection (Ed25519): its public line, to copy into the server's
/// `~/.ssh/authorized_keys`. It is kept when the connection is saved.
#[tauri::command]
pub(crate) async fn ssh_new_key() -> Result<String, String> {
    let (private, public) = tauri::async_runtime::spawn_blocking(|| blether_ssh::generate_key("blether@android"))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
    hold_key(&mut state().pending_keys.lock(), public.clone(), private);
    Ok(public)
}

/// An existing private key (pasted or read from a chosen file), decrypted with `passphrase`
/// if it has one: its public line. It is kept, decrypted, in the secret store when the
/// connection is saved.
#[tauri::command]
pub(crate) async fn ssh_import_key(
    handle: AppHandle,
    text: Option<String>,
    path: Option<String>,
    passphrase: Option<String>,
) -> Result<String, String> {
    let text = match (text, path) {
        (Some(t), _) if !t.trim().is_empty() => t,
        (_, Some(p)) => String::from_utf8(crate::read_chosen(&handle, &p).await?).map_err(|_| "This is not a key file.".to_owned())?,
        _ => return Err("Paste a private key or choose its file.".into()),
    };
    // Decrypting runs a key derivation: on a blocking thread.
    let (private, public) = tauri::async_runtime::spawn_blocking(move || blether_ssh::import_key(&text, passphrase.as_deref()))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
    hold_key(&mut state().pending_keys.lock(), public.clone(), private);
    Ok(public)
}

/// The most keys waiting for their connection to be saved: one per try at the form, the
/// oldest let go.
const KEYS_HELD: usize = 4;

/// Hold a key made in the connection form until it is saved: a key made again (the same
/// public line) replaces the one held.
fn hold_key(held: &mut std::collections::VecDeque<(String, String)>, public: String, private: String) {
    held.retain(|(p, _)| *p != public);
    while held.len() >= KEYS_HELD {
        held.pop_front();
    }
    held.push_back((public, private));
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
            // The one saved is kept; any other made meanwhile was not chosen.
            let held = std::mem::take(&mut *state().pending_keys.lock());
            if let Some((_, private)) = held.into_iter().find(|(p, _)| p == public) {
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
    // Only the key just presented for a first connection: a changed key is refused, not asked.
    match app.core(&profile_id).ok().and_then(|c| c.status().problem) {
        Some(crate::Problem::UnknownHostKey { fingerprint: seen }) if seen == fingerprint => {}
        _ => return Err("no host key is waiting to be confirmed".into()),
    }
    {
        let mut settings = app.settings.lock();
        let p = settings.profiles.iter_mut().find(|p| p.id == profile_id).ok_or("unknown profile")?;
        match &mut p.target {
            crate::settings::Target::Ssh { host_key, .. } => *host_key = Some(fingerprint),
            _ => return Err("not an SSH connection".into()),
        }
    }
    app.save_settings().await?;
    crate::connect_saved(&app, &profile_id, None, None).await
}

/// The `latest.json` entry of this build of the Android app (written by the packages
/// workflow): `android-aarch64` or `android-x86_64`.
fn android_target() -> String {
    format!("android-{}", std::env::consts::ARCH)
}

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
    let pref = app.settings.lock().prefs.update_channel.clone();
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
    // latest.json is a few KB.
    let body = blether_net::read_capped(response, 1 << 20).await.map_err(|e| format!("latest.json: {e}"))?;
    let latest: Latest = serde_json::from_slice(&body).map_err(|e| format!("latest.json: {e}"))?;
    let newer = semver::Version::parse(latest.version.trim_start_matches('v')).map_err(|e| format!("version {}: {e}", latest.version))?;
    if newer > current
        && let Some(p) = latest.platforms.get(&android_target())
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
