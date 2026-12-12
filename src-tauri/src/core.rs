//! Connection manager: owns the session, the model, SSH tunnels and read-state logic.
//!
//! Independent of Tauri: the window layer implements [`Shell`]. This makes the whole
//! pipeline (relay → model → UI events, notifications, read state) testable against a
//! real WeeChat without a GUI.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;
use tokio::sync::{Mutex as AsyncMutex, Notify, mpsc, oneshot};
use weechat_api::auth::Totp;
use weechat_api::session::{FatalError, SessionUpdate};
use weechat_api::{BufferId, Colors, Completion, Credentials, Eager, Endpoint, Event, Proxy, Script, Session, SessionConfig, TlsConfig};
use weechat_local::headless::Managed;
use weechat_local::ssh::askpass::AskpassServer;
use weechat_local::ssh::{self, RemoteTarget, Tunnel, TunnelConfig};
use futures_util::StreamExt;
pub use weechat_model::search::{Hit, SearchQuery};
use weechat_model::search::search;
use blether_store::Store;
use chrono::{DateTime, Utc};
use weechat_model::{Away, Delta, Hotlist, LineView, Model};

pub use crate::mentions::Mention;
pub use crate::watch::WatchKind;
use crate::watch::{Step as WatchStep, WatchPrefs, WatchState, watch_kind};
use crate::settings::{NotifyOverride, Prefs, Profile, SoundMode, Target};
use crate::ssh_login::{SshAnswer, SshLogin, SshPrompt};

/// Lines fetched per buffer on (re)connection.
pub const INITIAL_LINES: i32 = -300;

/// How often the relay is pinged while Blether is on screen (the session's default)…
pub const PING_ON_SCREEN: Duration = Duration::from_secs(30);
/// …and while it is off screen (Android, [`Core::set_off_screen`]).
pub const PING_OFF_SCREEN: Duration = Duration::from_secs(120);
/// Lines fetched per "load more" step.
pub const PAGE_LINES: usize = 400;
/// Buffers, first by number, whose lines come with the sync; the others are fetched when
/// first shown (G24).
pub const EAGER_FIRST: usize = 25;
/// Lines fetched at most per buffer to fill the gap since the last visit (G19).
pub const CATCH_UP_LINES: usize = weechat_model::MAX_LINES;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ConnState {
    #[default]
    Idle,
    Connecting,
    Connected,
    Reconnecting,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Problem {
    Auth { message: String },
    /// The profile does not remember its password and none was given for this session.
    PasswordRequired,
    TotpRequired,
    TotpInvalid,
    UntrustedCertificate { fingerprint: String },
    /// Android: the SSH server's host key is not confirmed yet (`SHA256:…`).
    UnknownHostKey { fingerprint: String },
    UnsupportedVersion { version: String },
    NoCommonHashAlgo,
    Setup { message: String },
}

impl From<FatalError> for Problem {
    fn from(f: FatalError) -> Self {
        match f {
            FatalError::Auth(message) => Problem::Auth { message },
            FatalError::TotpRequired => Problem::TotpRequired,
            FatalError::TotpInvalid => Problem::TotpInvalid,
            FatalError::NoCommonHashAlgo => Problem::NoCommonHashAlgo,
            FatalError::UntrustedCertificate { fingerprint_sha256 } => {
                Problem::UntrustedCertificate { fingerprint: fingerprint_sha256 }
            }
            FatalError::UnsupportedVersion(version) => Problem::UnsupportedVersion { version },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Default)]
pub struct Status {
    pub state: ConnState,
    pub profile_id: Option<String>,
    pub message: Option<String>,
    pub retry_in_ms: Option<u64>,
    pub problem: Option<Problem>,
    pub weechat_version: Option<String>,
    /// Why the connection dropped, when WeeChat said so (`upgrade` / `quit` events).
    pub reason: Option<DropReason>,
    /// Round trip of the last keepalive ping; `None` until the first answer and whenever
    /// the state is not `connected`.
    pub latency_ms: Option<u64>,
    /// The buffers shown come from the local history (G19), until WeeChat is synced.
    pub offline_history: bool,
}

/// WeeChat announced the end of the connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DropReason {
    /// `/upgrade`: WeeChat restarts itself (announced on plain connections only).
    Restarting,
    /// `/quit`: WeeChat was stopped.
    Stopped,
}

impl DropReason {
    /// The status message; `retry_in` is the wait before the next attempt.
    pub fn message(self, retry_in: Option<Duration>) -> String {
        match (self, retry_in) {
            (DropReason::Restarting, _) => "WeeChat is restarting; Blether reconnects by itself".to_owned(),
            (DropReason::Stopped, Some(d)) => {
                format!("WeeChat was stopped; Blether keeps trying every {} s", d.as_secs().max(1))
            }
            (DropReason::Stopped, None) => "WeeChat was stopped".to_owned(),
        }
    }
}

/// What Settings → Connection shows about the relay ([`Core::connection_info`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Default)]
pub struct ConnectionInfo {
    pub weechat_version: Option<String>,
    pub relay_api_version: Option<String>,
    /// Scripts loaded in WeeChat.
    pub scripts: Vec<Script>,
}

/// Events pushed to the UI.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum UiEvent {
    Status { status: Status },
    /// Model changes, in order: the page applies them all, then shows the result once.
    Deltas { deltas: Vec<Delta> },
    /// ssh asks for a password or passphrase: show a pop-up, answer with
    /// [`Core::answer_ssh_prompt`].
    SshPrompt { prompt: SshPrompt },
    /// The prompt was answered or withdrawn: close its pop-up.
    SshPromptDone { id: u64 },
    /// A profile changed outside the connection form (e.g. an SSH secret was saved).
    Profile { profile: Profile },
    /// Window layer: the window is being closed for the first time; ask whether to keep
    /// running in the tray (answered with the `close_choice` command).
    CloseAsk,
    /// A notification's "Open" (or a click on it): show this buffer, with `text` in its
    /// composer (Android: a reply from the notification that could not be sent).
    OpenBuffer {
        buffer_id: BufferId,
        #[serde(skip_serializing_if = "Option::is_none")]
        text: Option<String>,
    },
    /// A notification's "Mark read": the buffer was marked read.
    MarkRead { buffer_id: BufferId },
    /// An `irc://` link to open (Blether is the desktop's handler for them).
    IrcLink { link: crate::irc_link::IrcLink },
    /// Everything was marked read (from the window or the tray): mentions count as seen.
    AllRead,
    /// Android's font size changed (its scale, 1 = default): the page's text follows it.
    #[cfg(mobile)]
    SystemFontScale { scale: f32 },
}

/// How long after a `/filter` command its lines are fetched again.
const FILTER_SETTLE: Duration = Duration::from_millis(300);

/// A WeeChat `/filter` command (any case), whose changes WeeChat does not send to clients.
fn is_filter_command(input: &str) -> bool {
    let word = input.split_whitespace().next().unwrap_or("");
    word.eq_ignore_ascii_case("/filter")
}

/// What the window layer provides.
pub trait Shell: Send + Sync + 'static {
    fn emit(&self, event: UiEvent);
    /// A highlight or private message to tell the user about: a notification, a sound or both.
    fn alert(&self, alert: Alert);
    fn unread_changed(&self, total: Hotlist);
    /// An SSH password or passphrase was saved for a profile, or the last one removed.
    fn ssh_secret_saved(&self, _profile_id: &str, _saved: bool) {}
    /// A line mentioned the user (mention history, G16). The same line can come again (in a
    /// resync, or as WeeChat's backlog after a restart): the receiver drops duplicates.
    fn mention(&self, _mention: Mention) {}
}

/// A notification sound.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Sound {
    /// The desktop sound theme's `message-new-instant`.
    Theme,
    /// A sound file.
    File(String),
}

/// A highlight or private message in a buffer that is not being looked at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Alert {
    pub title: String,
    pub body: String,
    pub buffer_id: BufferId,
    /// Who wrote it (Android lists the buffer's last lines with their nicks).
    pub nick: Option<String>,
    /// Show a desktop notification (preference `notifications`).
    pub notify: bool,
    /// Play a sound (preference `sound`), at most one every [`SOUND_INTERVAL`].
    pub sound: Option<Sound>,
    pub kind: AlertKind,
}

/// Why an alert is raised.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlertKind {
    /// A highlight, a private message, or a message in a buffer set to "every message".
    Line,
    /// A watched nick joined, spoke or left (G17).
    Watch(WatchKind),
}

/// Shortest time between two notification sounds.
pub const SOUND_INTERVAL: Duration = Duration::from_secs(2);

/// How long the buffer being read stays quiet before WeeChat is told it was read
/// (`/hotlist remove`): once per burst of lines rather than once per line.
pub const READ_SYNC_DELAY: Duration = Duration::from_secs(2);

/// The most relay updates the event pump takes at once.
const PUMP_BATCH: usize = 512;

#[derive(Debug, Clone, Copy, Default)]
struct View {
    focused: bool,
    buffer: Option<BufferId>,
}

struct Active {
    session: Session,
    tasks: Vec<tokio::task::JoinHandle<()>>,
}

impl Drop for Active {
    fn drop(&mut self) {
        self.session.stop();
        for t in &self.tasks {
            t.abort();
        }
    }
}

pub struct Core {
    shell: Arc<dyn Shell>,
    model: Mutex<Model>,
    status: Mutex<Status>,
    view: Mutex<View>,
    prefs: Mutex<Prefs>,
    active: AsyncMutex<Option<Active>>,
    hotlist_kick: Arc<Notify>,
    /// Bumped when Blether clears counts as read, before and once WeeChat was told: a hotlist
    /// fetched across a bump may predate the read, and is not applied ([`hotlist_reconciler`]).
    read_epoch: AtomicU64,
    /// Reads being told to WeeChat ([`Core::reading`]): none is applied over them either.
    reads_in_flight: AtomicUsize,
    last_sound: Mutex<Option<Instant>>,
    /// SSH prompts waiting for the user.
    ssh_prompts: Mutex<HashMap<u64, PendingPrompt>>,
    next_prompt: AtomicU64,
    /// Program ssh runs to ask for passwords (`SSH_ASKPASS`): this binary.
    askpass_program: Mutex<Option<PathBuf>>,
    /// Scripts loaded in WeeChat, asked for once per connection.
    scripts: AsyncMutex<Option<Vec<Script>>>,
    /// Watched nicks per profile id (settings' `watch`), and the alerts in progress (G17).
    watch: Mutex<HashMap<String, Vec<String>>>,
    watch_state: Mutex<WatchState>,
    /// Every line of the buffers searched (G15), fetched once per connection.
    search_cache: AsyncMutex<HashMap<BufferId, Arc<Vec<LineView>>>>,
    /// Per-buffer notification overrides (settings' `notify_overrides`: profile id → buffer
    /// full name → override), read for the connected profile.
    notify_overrides: Mutex<HashMap<String, HashMap<String, NotifyOverride>>>,
    /// Buffers (full names) whose lines are fetched with the sync besides the first
    /// [`EAGER_FIRST`]: the pinned ones and the one to reopen (G24).
    eager_names: Mutex<Vec<String>>,
    /// The local history to keep for the connected profile (G19), if it is on.
    history: Mutex<Option<Arc<Store>>>,
    /// Per buffer (full name), the dates (ms) of its oldest and newest stored lines before the
    /// last sync: what the history held from earlier visits.
    stored: Mutex<HashMap<String, (i64, i64)>>,
    /// Buffers whose oldest lines now come from the local history: older ones too.
    from_store: Mutex<HashSet<BufferId>>,
    /// Each buffer as WeeChat last described it (without lines), for the history to show it
    /// offline even when turned on after the sync.
    descriptions: Mutex<HashMap<BufferId, weechat_api::Buffer>>,
    /// Bumped when the device's network changes ([`Core::network_changed`], Android), or
    /// when the relay stopped answering through Blether's own SSH tunnel: either way the
    /// tunnel is reopened.
    network: tokio::sync::watch::Sender<u64>,
    /// Blether is off screen (Android): the relay is pinged less often ([`PING_OFF_SCREEN`]).
    off_screen: AtomicBool,
    /// The buffer being read got lines that WeeChat does not know were read yet, and when to
    /// tell it ([`READ_SYNC_DELAY`] after the last one; [`read_syncer`] does).
    pending_read: Mutex<Option<(BufferId, tokio::time::Instant)>>,
    read_kick: Arc<Notify>,
}

/// A prompt shown to the user and where its answer goes (`None`: cancelled).
type PendingPrompt = (SshPrompt, oneshot::Sender<Option<SshAnswer>>);

/// Endpoint plus any SSH tunnel that must live as long as the connection.
struct Resolved {
    endpoint: Endpoint,
    tunnel: Option<TunnelPlan>,
}

/// How an SSH profile's tunnel is opened: the system's `ssh` (desktop), or Blether's own
/// (blether-ssh: Android has no ssh program).
enum TunnelPlan {
    Ssh(TunnelConfig),
    #[cfg(mobile)]
    Rust(blether_ssh::Config),
}

impl Core {
    pub fn new(shell: Arc<dyn Shell>, prefs: Prefs) -> Arc<Core> {
        let mut model = Model::new();
        model.set_local_read(!prefs.sync_read_state);
        Arc::new(Core {
            shell,
            model: Mutex::new(model),
            status: Mutex::new(Status::default()),
            view: Mutex::new(View::default()),
            prefs: Mutex::new(prefs),
            active: AsyncMutex::new(None),
            hotlist_kick: Arc::new(Notify::new()),
            read_epoch: AtomicU64::new(0),
            reads_in_flight: AtomicUsize::new(0),
            last_sound: Mutex::new(None),
            ssh_prompts: Mutex::new(HashMap::new()),
            next_prompt: AtomicU64::new(1),
            askpass_program: Mutex::new(std::env::current_exe().ok()),
            scripts: AsyncMutex::new(None),
            notify_overrides: Mutex::new(HashMap::new()),
            eager_names: Mutex::new(Vec::new()),
            history: Mutex::new(None),
            stored: Mutex::new(HashMap::new()),
            from_store: Mutex::new(HashSet::new()),
            descriptions: Mutex::new(HashMap::new()),
            search_cache: AsyncMutex::new(HashMap::new()),
            watch: Mutex::new(HashMap::new()),
            watch_state: Mutex::new(WatchState::default()),
            network: tokio::sync::watch::channel(0).0,
            off_screen: AtomicBool::new(false),
            pending_read: Mutex::new(None),
            read_kick: Arc::new(Notify::new()),
        })
    }

    /// The device moved to another network, or has one again (Android's network callback):
    /// connections over the old one are dead even if nothing noticed yet, so reopen Blether's
    /// SSH tunnel and reconnect now.
    pub async fn network_changed(&self) {
        self.network.send_modify(|n| *n += 1);
        if let Some(a) = self.active.lock().await.as_ref() {
            a.session.reconnect_now();
        }
    }

    /// Blether went off screen or came back (Android): off screen the relay is pinged every
    /// [`PING_OFF_SCREEN`] instead of every [`PING_ON_SCREEN`], to wake the phone's radio less.
    pub async fn set_off_screen(&self, off: bool) {
        self.off_screen.store(off, Ordering::Relaxed);
        if let Some(a) = self.active.lock().await.as_ref() {
            a.session.set_ping_interval(self.ping_interval());
        }
    }

    fn ping_interval(&self) -> Duration {
        if self.off_screen.load(Ordering::Relaxed) { PING_OFF_SCREEN } else { PING_ON_SCREEN }
    }

    /// Check the connection now (a ping with a short timeout): one that died while Blether
    /// was off screen is replaced at once rather than at the next keepalive.
    pub async fn check_now(&self) {
        if let Some(a) = self.active.lock().await.as_ref() {
            a.session.ping_now();
        }
    }

    /// Use `program` as ssh's askpass helper (it must call
    /// `weechat_local::ssh::askpass::helper_main` when asked to); `None` disables prompts.
    pub fn set_askpass_program(&self, program: Option<PathBuf>) {
        *self.askpass_program.lock().unwrap() = program;
    }

    /// Show a prompt; the receiver gets the answer (`None`: cancelled by the user) or an
    /// error when the prompt is withdrawn.
    pub(crate) fn ask_ssh(&self, make: impl FnOnce(u64) -> SshPrompt) -> (u64, oneshot::Receiver<Option<SshAnswer>>) {
        let id = self.next_prompt.fetch_add(1, Ordering::Relaxed);
        let prompt = make(id);
        let (tx, rx) = oneshot::channel();
        self.ssh_prompts.lock().unwrap().insert(id, (prompt.clone(), tx));
        self.shell.emit(UiEvent::SshPrompt { prompt });
        (id, rx)
    }

    /// Prompts waiting for an answer, oldest first (for a UI that attaches late).
    pub fn ssh_prompts(&self) -> Vec<SshPrompt> {
        let mut v: Vec<SshPrompt> = self.ssh_prompts.lock().unwrap().values().map(|(p, _)| p.clone()).collect();
        v.sort_by_key(|p| p.id);
        v
    }

    /// The user's answer to a prompt; `None` cancels it (and the SSH connection attempt).
    pub fn answer_ssh_prompt(&self, id: u64, answer: Option<SshAnswer>) {
        let entry = self.ssh_prompts.lock().unwrap().remove(&id);
        if let Some((_, tx)) = entry {
            let _ = tx.send(answer);
            self.shell.emit(UiEvent::SshPromptDone { id });
        }
    }

    /// Close prompts without an answer (ssh is no longer waiting for them).
    pub(crate) fn withdraw_ssh_prompts(&self, ids: &[u64]) {
        for id in ids {
            if self.ssh_prompts.lock().unwrap().remove(id).is_some() {
                self.shell.emit(UiEvent::SshPromptDone { id: *id });
            }
        }
    }

    fn cancel_ssh_prompts(&self) {
        let ids: Vec<u64> = self.ssh_prompts.lock().unwrap().keys().copied().collect();
        for id in ids {
            self.answer_ssh_prompt(id, None);
        }
    }

    pub(crate) fn ssh_secret_saved(&self, profile_id: &str, saved: bool) {
        self.shell.ssh_secret_saved(profile_id, saved);
    }

    pub fn set_prefs(&self, prefs: Prefs) {
        let deltas = self.model.lock().unwrap().set_local_read(!prefs.sync_read_state);
        *self.prefs.lock().unwrap() = prefs;
        self.emit_deltas(deltas);
        if !self.model.lock().unwrap().local_read_mode() {
            // Back to WeeChat's counts.
            self.hotlist_kick.notify_one();
        }
    }

    fn sync_read_state(&self) -> bool {
        self.prefs.lock().unwrap().sync_read_state
    }

    /// Re-send the unread total to the shell (after indicator settings change).
    pub fn refresh_unread(&self) {
        let total = self.model.lock().unwrap().total_unread();
        self.shell.unread_changed(total);
    }

    /// Full name of a buffer (`irc.libera.#weechat`), stable across WeeChat restarts.
    pub fn buffer_name(&self, id: BufferId) -> Option<String> {
        self.model.lock().unwrap().meta(id).map(|m| m.name.clone())
    }

    /// Ask the hotlist reconciler to run soon (instead of within a minute).
    pub fn reconcile_hotlist_soon(&self) {
        self.hotlist_kick.notify_one();
    }

    /// A notification's "Mark read" (or a reply sent from it): the buffer is read, in WeeChat
    /// too with read-state sync, and the page drops its "new" marker there.
    pub async fn mark_read_from_notification(&self, buffer_id: BufferId) {
        self.mark_read(buffer_id).await;
        self.reconcile_hotlist_soon();
        self.shell.emit(UiEvent::MarkRead { buffer_id });
    }

    /// Commit the lines queued for the local history (before Blether ends).
    pub fn flush_history(&self) {
        let store = self.history.lock().unwrap().clone();
        if let Some(store) = store
            && let Err(e) = store.flush()
        {
            tracing::warn!("history: {e}");
        }
    }

    /// Report a problem that stops connecting before any attempt (e.g. no password).
    pub fn fail(&self, profile_id: &str, problem: Problem) {
        self.set_status(|s| {
            *s = Status { state: ConnState::Failed, profile_id: Some(profile_id.to_owned()), problem: Some(problem), ..Status::default() }
        });
    }

    pub fn status(&self) -> Status {
        self.status.lock().unwrap().clone()
    }

    fn set_status(&self, f: impl FnOnce(&mut Status)) {
        let status = {
            let mut s = self.status.lock().unwrap();
            f(&mut s);
            s.clone()
        };
        self.shell.emit(UiEvent::Status { status });
    }

    /// WeeChat answered a ping after announcing `/upgrade`. In a real restart its
    /// `upgrade_ended` (sent before that answer) follows at once and the connection drops; if
    /// it is still up a moment later, WeeChat did not restart (`/upgrade -save`, or an upgrade
    /// that failed), and the status stops saying so.
    fn check_restart(self: &Arc<Self>) {
        let restarting = |s: &Status| s.state == ConnState::Connected && s.reason == Some(DropReason::Restarting);
        if !restarting(&self.status.lock().unwrap()) {
            return;
        }
        let weak = Arc::downgrade(self);
        tokio::spawn(async move {
            tokio::time::sleep(RESTART_SETTLE).await;
            let Some(core) = weak.upgrade() else { return };
            if restarting(&core.status.lock().unwrap()) {
                core.set_status(|s| {
                    if restarting(s) {
                        s.reason = None;
                        s.message = None;
                    }
                });
            }
        });
    }

    /// Apply relay events received together: to the model under one lock, then the work each
    /// does (local history, search cache, mentions, watched nicks, alerts, read state).
    /// Returns every delta, in order, for the page.
    pub async fn handle_events(self: &Arc<Self>, events: &[Event]) -> Vec<Delta> {
        for ev in events {
            let reason = match ev {
                Event::Upgrade => Some(DropReason::Restarting),
                Event::Quit => Some(DropReason::Stopped),
                _ => None,
            };
            if let Some(reason) = reason {
                self.set_status(|s| {
                    s.reason = Some(reason);
                    s.message = Some(reason.message(None));
                });
            }
        }
        let deltas: Vec<Delta> = {
            let mut model = self.model.lock().unwrap();
            events.iter().flat_map(|ev| model.apply(ev)).collect()
        };
        for ev in events {
            match ev {
                Event::LineAdded { buffer_id, line } | Event::LineDataChanged { buffer_id, line } => {
                    self.store_lines(*buffer_id, std::slice::from_ref(line));
                }
                Event::BufferOpened(b) | Event::BufferChanged { buffer: b, .. } => self.store_buffer(b),
                Event::BufferClosed { buffer_id } => {
                    self.descriptions.lock().unwrap().remove(buffer_id);
                }
                _ => {}
            }
        }
        for d in &deltas {
            if let Delta::LinesCleared { buffer_id } | Delta::BufferClosed { buffer_id } = d {
                self.search_cache.lock().await.remove(buffer_id);
            }
        }
        let mut viewed_line = None;
        for d in &deltas {
            if let Delta::LineAdded { buffer_id, line } = d {
                self.record_mentions(*buffer_id, [line.as_ref()]);
                self.watch_line(*buffer_id, line);
                if self.handle_line(*buffer_id, line) {
                    viewed_line = Some(*buffer_id);
                }
            }
        }
        if let Some(id) = viewed_line {
            self.read_later(id);
        }
        if events.iter().any(|ev| matches!(ev, Event::LineAdded { buffer_id, .. } if Some(*buffer_id) != viewed_line)) {
            self.hotlist_kick.notify_one();
        }
        deltas
    }

    /// [`Core::handle_events`] and send the result, if there are events; empties `events`.
    async fn flush_events(self: &Arc<Self>, events: &mut Vec<Event>) {
        if events.is_empty() {
            return;
        }
        let deltas = self.handle_events(events).await;
        events.clear();
        self.emit_deltas(deltas);
    }

    fn emit_deltas(&self, deltas: Vec<Delta>) {
        let hot_changed = deltas.iter().any(|d| matches!(d, Delta::Hotlist { .. } | Delta::Reset { .. } | Delta::BufferClosed { .. }));
        if !deltas.is_empty() {
            self.shell.emit(UiEvent::Deltas { deltas });
        }
        if hot_changed {
            let total = self.model.lock().unwrap().total_unread();
            self.shell.unread_changed(total);
        }
    }

    /// Full current state for a (re)attaching UI.
    pub fn snapshot(&self) -> Delta {
        let m = self.model.lock().unwrap();
        Delta::Reset { buffers: m.snapshots(), version: m.version.clone() }
    }

    async fn resolve(profile: &Profile) -> Result<Resolved, String> {
        // Android has no local WeeChat to manage and no relay socket of its own: such profiles
        // come only from a settings file exported on a desktop.
        #[cfg(target_os = "android")]
        if let Some(what) = match &profile.target {
            Target::Remote { .. } | Target::Ssh { .. } => None,
            Target::Unix { .. } => Some("Local socket connections"),
            Target::Managed { .. } => Some("\u{201c}This computer\u{201d} connections"),
        } {
            return Err(format!("{what} are not available on Android."));
        }
        Ok(match &profile.target {
            Target::Remote { url, pinned_cert, proxy } => {
                let proxy = proxy.as_deref().filter(|p| !p.trim().is_empty()).map(Proxy::parse).transpose()?;
                let mut ep = Endpoint::parse(url).map_err(|e| e.to_string())?.with_proxy(proxy);
                if let Endpoint::Tcp { tls: Some(tls), .. } = &mut ep {
                    *tls = TlsConfig { pinned_sha256: pinned_cert.clone() };
                }
                Resolved { endpoint: ep, tunnel: None }
            }
            Target::Unix { path } => Resolved { endpoint: Endpoint::Unix { path: path.into() }, tunnel: None },
            Target::Managed { dir } => {
                let m = match dir {
                    Some(d) => Managed::new(d, weechat_local::headless::DEFAULT_UNIT),
                    None => Managed::default_location(),
                };
                if !m.is_active().await {
                    m.start().await.map_err(|e| format!("cannot start local WeeChat: {e}"))?;
                }
                m.wait_ready(Duration::from_secs(20)).await.map_err(|e| e.to_string())?;
                Resolved { endpoint: Endpoint::Unix { path: m.socket_path() }, tunnel: None }
            }
            Target::Ssh { destination, port, remote_socket, remote_port, options, host_key, .. } => {
                let remote = match (remote_socket.as_deref().filter(|s| !s.is_empty()), remote_port) {
                    (Some(path), _) => RemoteTarget::Unix(path.to_owned()),
                    (None, Some(p)) => RemoteTarget::Tcp { host: "localhost".into(), port: *p },
                    (None, None) => return Err("SSH profile needs a remote socket path or port".into()),
                };
                let local_socket = ssh::local_socket_for(&profile.id);
                #[cfg(mobile)]
                {
                    let _ = options;
                    let (user, host) = destination
                        .split_once('@')
                        .filter(|(u, h)| !u.is_empty() && !h.is_empty())
                        .ok_or("On Android, the SSH server is written as user@host.")?;
                    let id = profile.id.clone();
                    let key = tokio::task::spawn_blocking(move || crate::secrets::get(&id, crate::secrets::Kind::SshKey)).await.ok().flatten();
                    let cfg = blether_ssh::Config {
                        host: host.to_owned(),
                        port: port.unwrap_or(22),
                        user: user.to_owned(),
                        host_key: host_key.clone(),
                        key,
                        remote,
                        local_socket: local_socket.clone(),
                        prompts: None,
                    };
                    return Ok(Resolved { endpoint: Endpoint::Unix { path: local_socket }, tunnel: Some(TunnelPlan::Rust(cfg)) });
                }
                #[cfg(desktop)]
                let _ = host_key;
                let cfg = TunnelConfig {
                    destination: destination.clone(),
                    port: *port,
                    remote,
                    local_socket: local_socket.clone(),
                    options: options.clone(),
                    askpass: None,
                };
                Resolved { endpoint: Endpoint::Unix { path: local_socket }, tunnel: Some(TunnelPlan::Ssh(cfg)) }
            }
        })
    }

    /// Connect to a profile (replacing any current connection).
    pub async fn connect(self: &Arc<Self>, profile: &Profile, credentials: Credentials) -> Result<(), String> {
        self.disconnect().await;
        let mut active_guard = self.active.lock().await;
        self.set_status(|s| {
            *s = Status { state: ConnState::Connecting, profile_id: Some(profile.id.clone()), ..Status::default() }
        });
        self.show_history().await;

        // Previews and uploads go the way the relay does (G23).
        let proxy = match &profile.target {
            // One that cannot be read blocks them rather than letting them go direct.
            Target::Remote { proxy, .. } => proxy.as_deref().map(|p| Proxy::parse(p).map_or_else(|_| "socks5h://0.0.0.0:9".into(), |p| p.url())),
            _ => None,
        };
        blether_net::set_proxy(proxy);
        let resolved = match Self::resolve(profile).await {
            Ok(r) => r,
            Err(message) => {
                self.set_status(|s| {
                    s.state = ConnState::Failed;
                    s.problem = Some(Problem::Setup { message: message.clone() });
                    s.message = Some(message.clone());
                });
                return Err(message);
            }
        };

        let mut tasks = Vec::new();
        #[cfg(mobile)]
        if let Some(TunnelPlan::Rust(mut rcfg)) = resolved.tunnel {
            let login = SshLogin::new(Arc::downgrade(self), profile);
            rcfg.prompts = Some(login.handler());
            let opened = blether_ssh::Tunnel::open(&rcfg).await;
            login.end_run(opened.is_ok()).await;
            let tunnel = opened.map_err(|e| {
                let problem = rust_tunnel_problem(&login, &e);
                let message = match &problem {
                    Problem::Setup { message } => message.clone(),
                    _ => e.to_string(),
                };
                self.set_status(|s| {
                    s.state = ConnState::Failed;
                    s.problem = Some(problem);
                    s.message = Some(message.clone());
                });
                message
            })?;
            tasks.push(tokio::spawn(supervise_rust_tunnel(Arc::downgrade(self), tunnel, rcfg, login)));
        }
        #[cfg(mobile)]
        let resolved_tunnel: Option<TunnelConfig> = None;
        #[cfg(desktop)]
        let resolved_tunnel = resolved.tunnel.map(|TunnelPlan::Ssh(cfg)| cfg);
        if let Some(mut tcfg) = resolved_tunnel {
            let login = SshLogin::new(Arc::downgrade(self), profile);
            let program = self.askpass_program.lock().unwrap().clone();
            // Without a helper (or its socket), ssh runs in batch mode as before.
            let server = program.and_then(|program| {
                match AskpassServer::bind(&ssh::askpass_socket_for(&profile.id), login.handler()) {
                    Ok(server) => {
                        tcfg.askpass = Some(server.askpass(program));
                        Some(server)
                    }
                    Err(e) => {
                        tracing::warn!("SSH password prompts unavailable: {e}");
                        None
                    }
                }
            });
            let opened = Tunnel::open(&tcfg).await;
            login.end_run(opened.is_ok()).await;
            let tunnel = opened.map_err(|e| {
                let message = ssh_error(&login, e);
                self.set_status(|s| {
                    s.state = ConnState::Failed;
                    s.problem = Some(Problem::Setup { message: message.clone() });
                    s.message = Some(message.clone());
                });
                message
            })?;
            tasks.push(tokio::spawn(supervise_tunnel(Arc::downgrade(self), tunnel, tcfg, login, server)));
        }

        let mut cfg = SessionConfig::new(resolved.endpoint, credentials);
        cfg.initial_lines = INITIAL_LINES;
        cfg.colors = Colors::Weechat;
        cfg.eager = Some(Eager { first: EAGER_FIRST, names: self.eager_names.lock().unwrap().clone() });
        cfg.ping_interval = self.ping_interval();
        let (session, rx) = Session::start(cfg);
        tasks.push(tokio::spawn(pump(Arc::downgrade(self), rx)));
        tasks.push(tokio::spawn(hotlist_reconciler(Arc::downgrade(self))));
        tasks.push(tokio::spawn(read_syncer(Arc::downgrade(self))));
        *active_guard = Some(Active { session, tasks });
        Ok(())
    }

    pub async fn disconnect(&self) {
        // A connection waiting for an SSH password holds the lock: let it fail first.
        self.cancel_ssh_prompts();
        // Lines read meanwhile: tell WeeChat while there is a connection.
        self.flush_pending_read(None).await;
        let old = self.active.lock().await.take();
        if old.is_some() {
            drop(old);
            *self.model.lock().unwrap() = self.fresh_model();
            self.set_status(|s| *s = Status::default());
            self.emit_deltas(vec![Delta::Reset { buffers: vec![], version: None }]);
        }
    }

    async fn connection(&self) -> Result<weechat_api::Connection, String> {
        self.active
            .lock()
            .await
            .as_ref()
            .and_then(|a| a.session.connection())
            .ok_or_else(|| "not connected".to_owned())
    }

    /// Send text or a command. Multi-line text on buffers without multiline input is sent
    /// line by line, and continuation lines starting with `/` are escaped so they are
    /// sent as text rather than executed.
    ///
    /// After a `/filter` command, the lines shown are fetched again for their new `displayed`
    /// (in the background: WeeChat tells clients nothing when its filters change).
    pub async fn send_input(self: &Arc<Self>, buffer_id: BufferId, text: &str) -> Result<(), String> {
        let conn = self.connection().await?;
        let multiline = self.model.lock().unwrap().meta(buffer_id).is_some_and(|m| m.input_multiline);
        let mut filters = false;
        for cmd in split_input(text, multiline) {
            conn.input(buffer_id, &cmd).await.map_err(|e| e.to_string())?;
            filters |= is_filter_command(&cmd);
        }
        if filters {
            let core = self.clone();
            tokio::spawn(async move {
                // The relay runs input on WeeChat's next main-loop turn, after it answers.
                tokio::time::sleep(FILTER_SETTLE).await;
                if let Err(e) = core.refresh_filters().await {
                    tracing::warn!("reapplying WeeChat's filters: {e}");
                }
            });
        }
        Ok(())
    }

    /// Fetch the lines held again for the `displayed` WeeChat's filters give them now, one
    /// buffer after another (colours stripped: only `displayed` is taken).
    pub async fn refresh_filters(&self) -> Result<(), String> {
        let conn = self.connection().await?;
        let held: Vec<(BufferId, usize)> = {
            let model = self.model.lock().unwrap();
            model.buffer_ids().into_iter().map(|id| (id, model.weechat_line_count(id))).filter(|(_, n)| *n > 0).collect()
        };
        for (id, count) in held {
            let count = i32::try_from(count).unwrap_or(i32::MAX);
            // A buffer closed meanwhile: skip it.
            let Ok(lines) = conn.lines(id, -count, Colors::Strip).await else { continue };
            let deltas = self.model.lock().unwrap().refresh_displayed(id, &lines);
            if !deltas.is_empty() {
                self.emit_deltas(deltas);
            }
        }
        // Search skips filtered lines: fetch them again next time.
        self.search_cache.lock().await.clear();
        Ok(())
    }

    /// Search the given buffers (G15): every line WeeChat holds, fetched once per connection
    /// (eight buffers at a time, colours stripped) and joined with the lines that arrived
    /// since. Free-content buffers are skipped (their lines are rows, not messages).
    ///
    /// With the local history on (G19), the lines it holds that are older than WeeChat's are
    /// searched too; offline, only the history and the lines shown.
    pub async fn search(&self, buffer_ids: Vec<BufferId>, q: SearchQuery) -> Result<SearchResults, String> {
        let history = self.history();
        let conn = match self.connection().await {
            Ok(c) => Some(c),
            Err(e) if history.is_none() => return Err(e),
            Err(_) => None,
        };
        let ids: Vec<BufferId> = {
            let model = self.model.lock().unwrap();
            buffer_ids.into_iter().filter(|id| model.meta(*id).is_some_and(|m| !m.free)).collect()
        };
        let missing: Vec<BufferId> = match &conn {
            Some(_) => {
                let cache = self.search_cache.lock().await;
                ids.iter().filter(|id| !cache.contains_key(id)).copied().collect()
            }
            None => vec![],
        };
        let fetched: Vec<(BufferId, weechat_api::Result<Vec<weechat_api::Line>>)> = futures_util::stream::iter(missing)
            .map(|id| {
                let conn = conn.clone().expect("fetched only when connected");
                async move { (id, conn.all_lines(id, Colors::Strip).await) }
            })
            .buffered(8)
            .collect()
            .await;
        let cached: Vec<(BufferId, Arc<Vec<LineView>>)> = {
            let mut cache = self.search_cache.lock().await;
            for (id, lines) in fetched {
                let lines = lines.map_err(|e| e.to_string())?;
                cache.insert(id, Arc::new(lines.iter().map(LineView::from_line).collect()));
            }
            ids.iter().map(|id| (*id, cache.get(id).cloned().unwrap_or_default())).collect()
        };
        let limit = if ids.len() > 1 { SEARCH_LIMIT_ALL } else { SEARCH_LIMIT_ONE };
        let q = SearchQuery { limit: limit + 1, ..q };
        let mut hits = Vec::new();
        for (id, fetched) in cached {
            // Lines that arrived after the fetch are in the model (all of them, offline).
            let newest = fetched.last().map(|l| l.id);
            let newer: Vec<LineView> = self
                .model
                .lock()
                .unwrap()
                .lines(id)
                .into_iter()
                .filter(|l| newest.is_none_or(|n| l.id > n))
                .collect();
            // Older than all of those: from the local history.
            let mut lines = Vec::new();
            if let (Some((store, profile)), Some(name)) = (history.clone(), self.buffer_name(id)) {
                let first = fetched.first().or(newer.first()).map(|l| l.date);
                let before = first.and_then(DateTime::from_timestamp_millis);
                if let Ok(Ok(stored)) = tokio::task::spawn_blocking(move || store.all(&profile, &name, before)).await {
                    lines.extend(stored.iter().map(LineView::from_line));
                }
            }
            lines.extend(fetched.iter().cloned().chain(newer));
            hits.extend(search(&lines, &q).into_iter().map(|hit| BufferHit { buffer_id: id, hit }));
        }
        hits.sort_by_key(|h| std::cmp::Reverse(h.hit.date));
        let truncated = hits.len() > limit;
        hits.truncate(limit);
        Ok(SearchResults { hits, truncated })
    }

    /// Run commands, in order, on a buffer given by full name (G18). The command text is
    /// never logged: it can hold a password for WeeChat's secure data.
    pub async fn run_commands(&self, buffer: &str, commands: &[String]) -> Result<(), String> {
        let conn = self.connection().await?;
        for cmd in commands {
            conn.input_by_name(buffer, cmd).await.map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    /// Whether WeeChat has a buffer with this full name.
    pub fn has_buffer(&self, name: &str) -> bool {
        self.model.lock().unwrap().find_by_name(name).is_some()
    }

    /// Versions and loaded scripts of the connected WeeChat. Scripts are fetched the first
    /// time and kept until the next (re)connection.
    pub async fn connection_info(&self) -> Result<ConnectionInfo, String> {
        let conn = self.connection().await?;
        let version = self.model.lock().unwrap().version.clone();
        let mut cached = self.scripts.lock().await;
        if cached.is_none() {
            *cached = Some(conn.scripts().await.map_err(|e| e.to_string())?);
        }
        Ok(ConnectionInfo {
            weechat_version: version.as_ref().map(|v| v.weechat_version.clone()),
            relay_api_version: version.map(|v| v.relay_api_version),
            scripts: cached.clone().unwrap_or_default(),
        })
    }

    /// Reconnecting: try again now instead of waiting for the next attempt.
    pub async fn retry_now(&self) {
        if let Some(a) = self.active.lock().await.as_ref() {
            a.session.retry_now();
        }
    }

    pub async fn complete(&self, buffer_id: BufferId, text: &str, position: usize) -> Result<Completion, String> {
        let conn = self.connection().await?;
        conn.completion(buffer_id, text, Some(position)).await.map_err(|e| e.to_string())
    }

    /// Keep the local history of the connected profile in `store` (`None`: stop writing).
    /// Set before connecting, for the history to be shown while connecting.
    pub fn set_history(&self, store: Option<Arc<Store>>) {
        *self.history.lock().unwrap() = store;
        // Turned on while connected: the buffers are known from now on.
        if let Some((store, profile)) = self.history() {
            let now = Utc::now().timestamp_millis();
            for b in self.descriptions.lock().unwrap().values() {
                store.write_buffer(&profile, b, now);
            }
        }
    }

    /// The history store and the profile it is kept for.
    fn history(&self) -> Option<(Arc<Store>, String)> {
        let store = self.history.lock().unwrap().clone()?;
        Some((store, self.status.lock().unwrap().profile_id.clone()?))
    }

    /// Write lines of a buffer to the local history, if it is kept.
    fn store_lines(&self, buffer_id: BufferId, lines: &[weechat_api::Line]) {
        if let Some((store, profile)) = self.history()
            && let Some(name) = self.buffer_name(buffer_id)
        {
            store.write_lines(&profile, &name, lines);
        }
    }

    fn store_buffer(&self, buffer: &weechat_api::Buffer) {
        let mut description = buffer.clone();
        description.lines = None;
        description.nicklist_root = None;
        self.descriptions.lock().unwrap().insert(buffer.id, description);
        if let Some((store, profile)) = self.history() {
            store.write_buffer(&profile, buffer, Utc::now().timestamp_millis());
            if let Some(lines) = &buffer.lines {
                store.write_lines(&profile, &buffer.name, lines);
            }
        }
    }

    /// While connecting, show the buffers kept in the local history with their last lines
    /// (G19); the sync replaces them.
    async fn show_history(&self) {
        let Some((store, profile)) = self.history() else { return };
        if !self.model.lock().unwrap().buffer_ids().is_empty() {
            return;
        }
        let read = tokio::task::spawn_blocking(move || -> blether_store::Result<Vec<weechat_api::Buffer>> {
            let mut buffers = Vec::new();
            for b in store.buffers(&profile)? {
                let mut meta = b.meta;
                meta.lines = Some(store.tail(&profile, &meta.name, INITIAL_LINES.unsigned_abs() as usize)?);
                buffers.push(meta);
            }
            buffers.sort_by_key(|b| b.number);
            Ok(buffers)
        })
        .await;
        let buffers = match read {
            Ok(Ok(b)) if !b.is_empty() => b,
            Ok(Err(e)) => return tracing::warn!("history: {e}"),
            _ => return,
        };
        let delta = {
            let mut model = self.model.lock().unwrap();
            // Synced meanwhile: WeeChat's buffers stay.
            if !model.buffer_ids().is_empty() {
                return;
            }
            model.reset(None, &buffers, &[], INITIAL_LINES)
        };
        self.emit_deltas(vec![delta]);
        self.set_status(|s| s.offline_history = true);
    }

    /// After a sync, per buffer loaded: fetch the lines since the newest stored one when the
    /// sync's lines do not reach back to it (catch-up, marked as away), then say whether the
    /// history has lines older than those loaded.
    async fn fill_from_history(&self, buffer_id: BufferId) {
        let Some((store, profile)) = self.history() else { return };
        let Some(name) = self.buffer_name(buffer_id) else { return };
        let Some((_, newest)) = self.stored.lock().unwrap().get(&name).copied() else { return };
        let mut fetched_more = false;
        loop {
            let (oldest, more, have) = {
                let model = self.model.lock().unwrap();
                (model.oldest(buffer_id), model.has_more(buffer_id), model.line_count(buffer_id))
            };
            let Some((_, oldest)) = oldest else { break };
            if !more || oldest <= newest || have >= CATCH_UP_LINES {
                break;
            }
            let Ok(conn) = self.connection().await else { return };
            let want = have + PAGE_LINES;
            let Ok(lines) = conn.lines(buffer_id, -(want as i32), Colors::Weechat).await else { return };
            store.write_lines(&profile, &name, &lines);
            let delta = self.model.lock().unwrap().prepend_lines(buffer_id, &lines, want);
            self.emit_deltas(delta.into_iter().collect());
            fetched_more = true;
        }
        let oldest = self.model.lock().unwrap().oldest(buffer_id);
        if fetched_more && let Some((_, oldest)) = oldest {
            let away = Away { after: newest, complete: oldest <= newest };
            let delta = self.model.lock().unwrap().set_away(buffer_id, away);
            self.emit_deltas(delta.into_iter().collect());
        }
        // Older lines than WeeChat's are in the history: there is more to scroll to.
        let stored_oldest = self.stored.lock().unwrap().get(&name).map(|(o, _)| *o);
        let older = match (oldest, stored_oldest) {
            (Some((_, loaded)), Some(stored)) => stored < loaded,
            (None, Some(_)) => true,
            _ => false,
        };
        if older && !self.model.lock().unwrap().has_more(buffer_id) {
            let delta = self.model.lock().unwrap().set_has_more(buffer_id, true);
            self.from_store.lock().unwrap().insert(buffer_id);
            self.emit_deltas(delta.into_iter().collect());
        }
    }

    /// Older lines from the local history (G19): the page before the oldest loaded line.
    async fn load_from_history(&self, buffer_id: BufferId) -> Result<bool, String> {
        let (store, profile) = self.history().ok_or("not connected")?;
        let name = self.buffer_name(buffer_id).ok_or("unknown buffer")?;
        let (oldest_id, oldest_ms) = self.model.lock().unwrap().oldest(buffer_id).unwrap_or((0, i64::MAX));
        let before = DateTime::from_timestamp_millis(oldest_ms).unwrap_or(DateTime::<Utc>::MAX_UTC);
        let (lines, more) = tokio::task::spawn_blocking(move || store.before(&profile, &name, before, PAGE_LINES))
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())?;
        // Ids of their own, below every loaded one (and below -1, "no line" for read markers).
        let base = oldest_id.min(0) - 2 - lines.len() as i64;
        let views: Vec<LineView> = lines
            .iter()
            .enumerate()
            .map(|(i, l)| LineView { id: base + i as i64 + 1, ..LineView::from_line(l) })
            .collect();
        let delta = self.model.lock().unwrap().prepend_views(buffer_id, views, more);
        self.from_store.lock().unwrap().insert(buffer_id);
        self.emit_deltas(delta.into_iter().collect());
        Ok(more)
    }

    /// Buffers (full names) to fetch with the sync besides the first ones: pinned buffers
    /// and the one to reopen. Read at the next connection.
    pub fn set_eager_names(&self, names: Vec<String>) {
        *self.eager_names.lock().unwrap() = names;
    }

    /// Fetch the lines and nicklist of a buffer synced without them (G24); nothing if they
    /// are loaded.
    pub async fn ensure_loaded(&self, buffer_id: BufferId) -> Result<(), String> {
        if self.model.lock().unwrap().is_loaded(buffer_id) {
            return Ok(());
        }
        let conn = self.connection().await?;
        let full = conn.buffer(buffer_id, INITIAL_LINES, true, Colors::Weechat).await.map_err(|e| e.to_string())?;
        let delta = self.model.lock().unwrap().load_buffer(&full, INITIAL_LINES);
        let Some(Delta::BufferLoaded { buffer }) = &delta else { return Ok(()) };
        self.record_mentions(buffer_id, &buffer.lines);
        self.store_lines(buffer_id, full.lines.as_deref().unwrap_or_default());
        self.emit_deltas(delta.into_iter().collect());
        self.fill_from_history(buffer_id).await;
        Ok(())
    }

    /// Fetch older lines; returns whether even older lines may exist.
    pub async fn load_more(&self, buffer_id: BufferId) -> Result<bool, String> {
        if !self.model.lock().unwrap().is_loaded(buffer_id) {
            self.ensure_loaded(buffer_id).await?;
            return Ok(self.model.lock().unwrap().has_more(buffer_id));
        }
        let conn = self.connection().await;
        if self.from_store.lock().unwrap().contains(&buffer_id) || (conn.is_err() && self.history().is_some()) {
            return self.load_from_history(buffer_id).await;
        }
        let conn = conn?;
        let have = self.model.lock().unwrap().line_count(buffer_id);
        let want = have + PAGE_LINES;
        let lines = conn.lines(buffer_id, -(want as i32), Colors::Weechat).await.map_err(|e| e.to_string())?;
        self.store_lines(buffer_id, &lines);
        let mut delta = self.model.lock().unwrap().prepend_lines(buffer_id, &lines, want);
        let mut has_more = matches!(delta, Some(Delta::LinesPrepended { has_more: true, .. }));
        // WeeChat has nothing older: the local history may.
        let oldest = self.model.lock().unwrap().oldest(buffer_id);
        if !has_more
            && let Some((store, profile)) = self.history()
            && let Some(name) = self.buffer_name(buffer_id)
        {
            // Nothing loaded (a cleared buffer): everything stored is older.
            let before = oldest.and_then(|(_, d)| DateTime::from_timestamp_millis(d)).unwrap_or(DateTime::<Utc>::MAX_UTC);
            let older = tokio::task::spawn_blocking(move || store.before(&profile, &name, before, 0))
                .await
                .is_ok_and(|r| r.is_ok_and(|(_, more)| more));
            if older {
                has_more = true;
                self.model.lock().unwrap().set_has_more(buffer_id, true);
                self.from_store.lock().unwrap().insert(buffer_id);
                if let Some(Delta::LinesPrepended { has_more: h, .. }) = &mut delta {
                    *h = true;
                }
            }
        }
        self.emit_deltas(delta.into_iter().collect());
        Ok(has_more)
    }

    /// An empty model for the next connection, keeping the read-state mode and the buffer
    /// being read.
    fn fresh_model(&self) -> Model {
        let mut model = Model::new();
        model.set_local_read(!self.sync_read_state());
        let view = *self.view.lock().unwrap();
        model.set_focused(view.buffer.filter(|_| view.focused));
        model
    }

    /// The UI reports which buffer is shown and whether the window has focus.
    pub async fn set_view(&self, buffer: Option<BufferId>, focused: bool) {
        let read = buffer.filter(|_| focused);
        let (previous, was_read) = {
            let mut v = self.view.lock().unwrap();
            let prev = (v.buffer, v.buffer.filter(|_| v.focused));
            *v = View { focused, buffer };
            self.model.lock().unwrap().set_focused(read);
            prev
        };
        // The buffer read until now no longer is (another one shown, or the window left):
        // what it got meanwhile was read.
        if let Some(prev) = was_read.filter(|p| Some(*p) != read) {
            self.flush_pending_read(Some(prev)).await;
        }
        if let Some(id) = buffer
            && let Err(e) = self.ensure_loaded(id).await
        {
            tracing::warn!("loading buffer {id}: {e}");
        }
        // Leaving a buffer: move WeeChat's read marker to its end (like switching in the TUI).
        if let Some(prev) = previous.filter(|p| Some(*p) != buffer)
            && self.sync_read_state()
            && let Ok(conn) = self.connection().await
        {
            let _ = conn.input(prev, "/buffer set unread").await;
        }
        if focused && let Some(id) = buffer {
            self.mark_read(id).await;
        }
    }

    /// A line arrived in the buffer being read: tell WeeChat it was read once its buffer has
    /// been quiet for [`READ_SYNC_DELAY`].
    fn read_later(&self, buffer_id: BufferId) {
        *self.pending_read.lock().unwrap() = Some((buffer_id, tokio::time::Instant::now() + READ_SYNC_DELAY));
        self.read_kick.notify_one();
    }

    /// Tell WeeChat now about lines read in `only` (any buffer if `None`), if some wait.
    async fn flush_pending_read(&self, only: Option<BufferId>) {
        let taken = {
            let mut pending = self.pending_read.lock().unwrap();
            match *pending {
                Some((id, _)) if only.is_none_or(|o| o == id) => pending.take().map(|(id, _)| id),
                _ => None,
            }
        };
        if let Some(id) = taken {
            self.sync_read(id).await;
        }
    }

    /// Lines of `buffer_id` were read in Blether: clear its counts, and WeeChat's with
    /// read-state sync on (its own hotlist counted them), or record the read locally.
    async fn sync_read(&self, buffer_id: BufferId) {
        if !self.sync_read_state() {
            let deltas = self.model.lock().unwrap().mark_read_local(buffer_id);
            self.emit_deltas(deltas);
            return;
        }
        let _reading = self.reading();
        let delta = self.model.lock().unwrap().clear_hotlist(buffer_id);
        self.emit_deltas(delta.into_iter().collect());
        if let Ok(conn) = self.connection().await {
            let _ = conn.input(buffer_id, "/hotlist remove").await;
        }
    }

    pub async fn mark_read(&self, buffer_id: BufferId) {
        if !self.sync_read_state() {
            // Blether only: WeeChat's hotlist and read marker stay as they are.
            let deltas = self.model.lock().unwrap().mark_read_local(buffer_id);
            self.emit_deltas(deltas);
            return;
        }
        let _reading = self.reading();
        let delta = self.model.lock().unwrap().clear_hotlist(buffer_id);
        if let Some(d) = delta {
            self.emit_deltas(vec![d]);
            if let Ok(conn) = self.connection().await {
                let _ = conn.input(buffer_id, "/hotlist remove").await;
            }
        }
    }

    /// Mark every buffer read. With read-state sync on, WeeChat is updated too: every read
    /// marker moves to the end and its hotlist is cleared (seen by the TUI and other clients).
    pub async fn mark_all_read(&self) -> Result<(), String> {
        let _reading = self.reading();
        let deltas = self.model.lock().unwrap().clear_all_hotlists();
        self.emit_deltas(deltas);
        self.shell.emit(UiEvent::AllRead);
        self.refresh_unread();
        if self.sync_read_state() {
            let conn = self.connection().await?;
            for cmd in ["/allbuf /buffer set unread", "/hotlist clear"] {
                conn.input_by_name("core.weechat", cmd).await.map_err(|e| e.to_string())?;
            }
        }
        Ok(())
    }

    /// Counts are being cleared as read, and WeeChat told, until the guard is dropped: a
    /// hotlist fetched before WeeChat heard would bring them back ([`hotlist_reconciler`]).
    fn reading(&self) -> Reading<'_> {
        self.reads_in_flight.fetch_add(1, Ordering::SeqCst);
        self.read_epoch.fetch_add(1, Ordering::SeqCst);
        Reading(self)
    }

    /// Replace the per-buffer notification overrides (all profiles, as in the settings).
    pub fn set_notify_overrides(&self, overrides: HashMap<String, HashMap<String, NotifyOverride>>) {
        *self.notify_overrides.lock().unwrap() = overrides;
    }

    /// The override of a buffer (by full name) in the connected profile.
    fn notify_override(&self, buffer: &str) -> Option<NotifyOverride> {
        let profile = self.status.lock().unwrap().profile_id.clone()?;
        self.notify_overrides.lock().unwrap().get(&profile)?.get(buffer).copied()
    }

    /// Replace the watch lists (all profiles, as in the settings).
    pub fn set_watch(&self, watch: HashMap<String, Vec<String>>) {
        *self.watch.lock().unwrap() = watch;
    }

    /// A line by a watched nick: a join, a message or a quit to tell about (G17). Muted
    /// buffers stay silent; a message that alerts by itself (a highlight), or one in the buffer
    /// being read, is not told twice. Joins and quits are gathered across buffers.
    fn watch_line(self: &Arc<Self>, buffer_id: BufferId, line: &LineView) {
        let Some(nick) = line.nick.as_deref() else { return };
        let watched = {
            let profile = self.status.lock().unwrap().profile_id.clone();
            let lists = self.watch.lock().unwrap();
            profile.and_then(|p| lists.get(&p)).is_some_and(|l| crate::watch::is_watched(l, nick))
        };
        if !watched {
            return;
        }
        let prefs = {
            let p = self.prefs.lock().unwrap();
            WatchPrefs { join: p.watch_join, message: p.watch_message, quit: p.watch_quit }
        };
        let Some(kind) = watch_kind(line, prefs) else { return };
        let Some((label, buffer_kind, name)) = self.model.lock().unwrap().meta(buffer_id).map(|m| (m.label.clone(), m.kind.clone(), m.name.clone()))
        else {
            return;
        };
        let over = self.notify_override(&name);
        if over == Some(NotifyOverride::Mute) {
            return;
        }
        if kind == WatchKind::Message {
            let view = *self.view.lock().unwrap();
            if alerts(line, &buffer_kind, over) || (view.focused && view.buffer == Some(buffer_id)) {
                return;
            }
        }
        let body = line.plain_text();
        let step = self.watch_state.lock().unwrap().on_event(nick, kind, buffer_id, &label, Instant::now());
        match step {
            WatchStep::Send => self.watch_alert(nick, kind, &[(buffer_id, label)], body),
            WatchStep::Gather => {
                let core = Arc::downgrade(self);
                let nick = nick.to_owned();
                tokio::spawn(async move {
                    tokio::time::sleep(crate::watch::GATHER).await;
                    let Some(core) = core.upgrade() else { return };
                    let buffers = core.watch_state.lock().unwrap().flush(&nick, kind);
                    if !buffers.is_empty() {
                        core.watch_alert(&nick, kind, &buffers, body);
                    }
                });
            }
            WatchStep::Nothing => {}
        }
    }

    fn watch_alert(&self, nick: &str, kind: WatchKind, buffers: &[(BufferId, String)], text: String) {
        let notify = self.prefs.lock().unwrap().notifications;
        let focused = self.view.lock().unwrap().focused;
        let sound = self.sound_for(focused);
        if !notify && sound.is_none() {
            return;
        }
        let labels: Vec<String> = buffers.iter().map(|(_, l)| l.clone()).collect();
        let mut body = if kind == WatchKind::Join { String::new() } else { text };
        if body.chars().count() > 300 {
            body = body.chars().take(300).collect::<String>() + "…";
        }
        self.shell.alert(Alert {
            title: crate::watch::title(nick, kind, &labels),
            body,
            buffer_id: buffers[0].0,
            nick: Some(nick.to_owned()),
            notify,
            sound,
            kind: AlertKind::Watch(kind),
        });
    }

    /// Report the lines that mention the user, whatever the view or a buffer's notification
    /// setting: they mentioned the user either way.
    fn record_mentions<'a>(&self, buffer_id: BufferId, lines: impl IntoIterator<Item = &'a LineView>) {
        let mut lines = lines.into_iter().filter(|l| l.highlight && l.displayed && !l.self_msg).peekable();
        if lines.peek().is_none() {
            return;
        }
        let Some(profile) = self.status.lock().unwrap().profile_id.clone() else { return };
        let Some((buffer, label)) = self.model.lock().unwrap().meta(buffer_id).map(|m| (m.name.clone(), m.label.clone())) else {
            return;
        };
        for l in lines {
            self.shell.mention(Mention {
                profile: profile.clone(),
                date: l.date,
                buffer: buffer.clone(),
                label: label.clone(),
                line_id: l.id,
                nick: l.nick.clone(),
                text: l.plain_text(),
            });
        }
    }

    fn handle_line(&self, buffer_id: BufferId, line: &LineView) -> bool {
        let view = *self.view.lock().unwrap();
        let viewing = view.focused && view.buffer == Some(buffer_id);
        if viewing || !line.displayed || line.self_msg {
            return viewing;
        }
        let meta = self.model.lock().unwrap().meta(buffer_id).map(|m| (m.label.clone(), m.kind.clone(), m.name.clone()));
        let (label, kind, name) = meta.unwrap_or_default();
        // Before the sound: `sound_for` counts the sounds it hands out.
        if !alerts(line, &kind, self.notify_override(&name)) {
            return viewing;
        }
        let private = line.notify_level == 2 || kind == "private";
        let notify = self.prefs.lock().unwrap().notifications;
        let sound = self.sound_for(view.focused);
        if !notify && sound.is_none() {
            return viewing;
        }
        let nick = line.nick.clone().unwrap_or_else(|| line.prefix.iter().map(|s| s.text.as_str()).collect());
        let title = if private && !line.highlight { nick.clone() } else { format!("{nick} in {label}") };
        let mut body = line.plain_text();
        if body.chars().count() > 300 {
            body = body.chars().take(300).collect::<String>() + "…";
        }
        self.shell.alert(Alert { title, body, buffer_id, nick: Some(nick), notify, sound, kind: AlertKind::Line });
        viewing
    }

    /// The sound for an alert now, if the preferences ask for one and the last sound was
    /// long enough ago ([`SOUND_INTERVAL`]).
    fn sound_for(&self, focused: bool) -> Option<Sound> {
        let sound = {
            let p = self.prefs.lock().unwrap();
            if focused && !p.sound_when_focused {
                return None;
            }
            match p.sound {
                SoundMode::Off => return None,
                SoundMode::Theme => Sound::Theme,
                SoundMode::File => Sound::File(p.sound_file.clone().filter(|f| !f.is_empty())?),
            }
        };
        let mut last = self.last_sound.lock().unwrap();
        let now = Instant::now();
        if last.is_some_and(|t| now.duration_since(t) < SOUND_INTERVAL) {
            return None;
        }
        *last = Some(now);
        Some(sound)
    }
}

/// Whether a new line (not one's own, not in the buffer being read) alerts: highlights and
/// private messages do, unless the buffer is muted; in an "always" buffer, ordinary messages
/// (notify level *message*) do too. Lines WeeChat tags `notify_none` never do: the backlog
/// the logger replays into a query it opens is tagged so.
pub fn alerts(line: &LineView, kind: &str, over: Option<NotifyOverride>) -> bool {
    if line.notify_level < 0 {
        return false;
    }
    let private = line.notify_level == 2 || kind == "private";
    match over {
        Some(NotifyOverride::Mute) => false,
        Some(NotifyOverride::Always) => line.highlight || private || line.notify_level >= 1,
        None => line.highlight || private,
    }
}

/// Most hits of a search in one buffer, and in several.
pub const SEARCH_LIMIT_ONE: usize = 2000;
pub const SEARCH_LIMIT_ALL: usize = 500;

/// A search hit and its buffer.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BufferHit {
    pub buffer_id: BufferId,
    #[serde(flatten)]
    pub hit: Hit,
}

/// Hits, newest first; `truncated` when there were more than the limit.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SearchResults {
    pub hits: Vec<BufferHit>,
    pub truncated: bool,
}

/// Split composer text into input commands (see [`Core::send_input`]).
pub fn split_input(text: &str, multiline: bool) -> Vec<String> {
    let text = text.trim_end_matches(['\n', '\r']);
    if multiline || !text.contains('\n') {
        return if text.is_empty() { vec![] } else { vec![text.to_owned()] };
    }
    text.lines()
        .enumerate()
        .filter(|(_, l)| !l.is_empty())
        .map(|(i, l)| if i > 0 && l.starts_with('/') { format!("/{l}") } else { l.to_owned() })
        .collect()
}

/// How long the connection must stay up after WeeChat answers following `/upgrade` before
/// the status stops saying it restarts ([`Core::check_restart`]).
const RESTART_SETTLE: Duration = Duration::from_secs(1);

/// Updates already queued are taken together: consecutive relay events go through
/// [`Core::handle_events`] at once and reach the page as one update; the others are handled
/// in their place.
async fn pump(core: std::sync::Weak<Core>, mut rx: mpsc::UnboundedReceiver<SessionUpdate>) {
    let mut updates = Vec::new();
    let mut events = Vec::new();
    while rx.recv_many(&mut updates, PUMP_BATCH).await > 0 {
        let Some(core) = core.upgrade() else { return };
        for update in updates.drain(..) {
            if let SessionUpdate::Event(ev) = update {
                events.push(ev);
                continue;
            }
            core.flush_events(&mut events).await;
            match update {
                SessionUpdate::Connecting { attempt } => core.set_status(|s| {
                    s.state = if attempt == 0 { ConnState::Connecting } else { ConnState::Reconnecting };
                    s.retry_in_ms = None;
                    s.latency_ms = None;
                }),
                SessionUpdate::Synced { version, buffers, hotlist } => {
                    *core.scripts.lock().await = None;
                    core.search_cache.lock().await.clear();
                    core.from_store.lock().unwrap().clear();
                    core.descriptions.lock().unwrap().clear();
                    // What the history held before this sync's lines are written (G19).
                    if let Some((store, profile)) = core.history() {
                        let stored = tokio::task::spawn_blocking(move || store.buffers(&profile)).await;
                        let stored: HashMap<String, (i64, i64)> = match stored {
                            Ok(Ok(b)) => b
                                .into_iter()
                                .filter_map(|b| Some((b.meta.name, (b.oldest?.timestamp_millis(), b.newest?.timestamp_millis()))))
                                .collect(),
                            _ => HashMap::new(),
                        };
                        *core.stored.lock().unwrap() = stored;
                    }
                    let delta = core.model.lock().unwrap().reset(Some(version.clone()), &buffers, &hotlist, INITIAL_LINES);
                    // Mentions made while Blether was away arrive here, not as new lines.
                    if let Delta::Reset { buffers, .. } = &delta {
                        for b in buffers {
                            core.record_mentions(b.meta.id, &b.lines);
                        }
                    }
                    core.emit_deltas(vec![delta]);
                    for b in &buffers {
                        core.store_buffer(b);
                    }
                    core.set_status(|s| {
                        s.state = ConnState::Connected;
                        s.offline_history = false;
                        s.reason = None;
                        s.message = None;
                        s.problem = None;
                        s.retry_in_ms = None;
                        s.weechat_version = Some(version.weechat_version.clone());
                    });
                    // The shown buffer is read.
                    let view = *core.view.lock().unwrap();
                    if let (true, Some(id)) = (view.focused, view.buffer) {
                        core.mark_read(id).await;
                    }
                    if core.history().is_some() {
                        let ids: Vec<BufferId> =
                            buffers.iter().filter(|b| b.lines.is_some()).map(|b| b.id).collect();
                        let weak = Arc::downgrade(&core);
                        tokio::spawn(async move {
                            for id in ids {
                                let Some(core) = weak.upgrade() else { return };
                                core.fill_from_history(id).await;
                            }
                        });
                    }
                }
                SessionUpdate::Event(_) => unreachable!("events are handled in batches"),
                SessionUpdate::Latency(d) => {
                    core.set_status(|s| {
                        if s.state == ConnState::Connected {
                            s.latency_ms = Some(d.as_millis() as u64);
                        }
                    });
                    core.check_restart();
                }
                SessionUpdate::Disconnected { error, fatal, retry_in } => {
                    // The relay stopped answering: through Blether's own SSH tunnel, the tunnel is
                    // likely dead too (its own keepalive is off: the relay's ping covers both), so
                    // reopen it rather than reconnect into it.
                    #[cfg(mobile)]
                    if error.as_deref() == Some(weechat_api::session::PING_TIMEOUT) {
                        core.network.send_modify(|n| *n += 1);
                    }
                    core.set_status(|s| {
                        s.state = if fatal.is_some() { ConnState::Failed } else { ConnState::Reconnecting };
                        s.latency_ms = None;
                        if fatal.is_some() {
                            s.reason = None;
                        }
                        s.message = match s.reason {
                            Some(reason) => Some(reason.message(retry_in)),
                            None => error,
                        };
                        s.problem = fatal.map(Problem::from);
                        s.retry_in_ms = retry_in.map(|d| d.as_millis() as u64);
                    });
                }
            }
        }
        core.flush_events(&mut events).await;
    }
}

/// When the pending read is due, if there is one (no lock is held after this returns).
fn pending_read_due(core: &std::sync::Weak<Core>) -> Option<tokio::time::Instant> {
    let core = core.upgrade()?;
    let pending = *core.pending_read.lock().unwrap();
    pending.map(|(_, due)| due)
}

/// Tell WeeChat about lines read in the buffer being read, once it has been quiet for
/// [`READ_SYNC_DELAY`] ([`Core::read_later`]).
async fn read_syncer(core: std::sync::Weak<Core>) {
    let kick = match core.upgrade() {
        Some(c) => c.read_kick.clone(),
        None => return,
    };
    loop {
        kick.notified().await;
        // Until the pending read is due: each new line moves the deadline.
        while let Some(due) = pending_read_due(&core) {
            if tokio::time::Instant::now() < due {
                tokio::time::sleep_until(due).await;
                continue;
            }
            let Some(c) = core.upgrade() else { return };
            let due_id = {
                let mut pending = c.pending_read.lock().unwrap();
                match *pending {
                    Some((id, due)) if tokio::time::Instant::now() >= due => pending.take().map(|_| id),
                    _ => None,
                }
            };
            if let Some(id) = due_id {
                c.sync_read(id).await;
                break;
            }
        }
    }
}

/// Keep local hotlist counts equal to WeeChat's: shortly after bursts of lines, and every minute
/// (every [`PING_OFF_SCREEN`] off screen, to wake a phone less). WeeChat sends no event when its
/// hotlist changes (a buffer read in another client), so this is how Blether learns of it.
async fn hotlist_reconciler(core: std::sync::Weak<Core>) {
    let kick = match core.upgrade() {
        Some(c) => c.hotlist_kick.clone(),
        None => return,
    };
    loop {
        let every = match core.upgrade() {
            Some(c) if c.off_screen.load(Ordering::Relaxed) => PING_OFF_SCREEN,
            Some(_) => Duration::from_secs(60),
            None => return,
        };
        tokio::select! {
            _ = kick.notified() => tokio::time::sleep(Duration::from_millis(800)).await,
            _ = tokio::time::sleep(every) => {}
        }
        let Some(core) = core.upgrade() else { return };
        let Ok(conn) = core.connection().await else { continue };
        let epoch = core.read_epoch.load(Ordering::SeqCst);
        if let Ok(entries) = conn.hotlist().await {
            let view = *core.view.lock().unwrap();
            let deltas = {
                let mut model = core.model.lock().unwrap();
                // Something was read meanwhile, or is being told to WeeChat: its answer may
                // predate it. Checked under the model's lock, which the read clears it under.
                let read = core.read_epoch.load(Ordering::SeqCst) != epoch || core.reads_in_flight.load(Ordering::SeqCst) > 0;
                (!read).then(|| model.set_hotlist(&entries))
            };
            let Some(mut deltas) = deltas else {
                core.hotlist_kick.notify_one();
                continue;
            };
            // Never show unread counts on the buffer being looked at.
            if let (true, Some(id)) = (view.focused, view.buffer) {
                deltas.retain(|d| !matches!(d, Delta::Hotlist { buffer_id, .. } if *buffer_id == id));
                let mut model = core.model.lock().unwrap();
                if model.local_read_mode() {
                    deltas.extend(model.mark_read_local(id));
                } else if let Some(d) = model.clear_hotlist(id) {
                    deltas.push(d);
                }
            }
            core.emit_deltas(deltas);
        }
    }
}

/// A read in flight ([`Core::reading`]); dropped once WeeChat was told, or the telling failed.
struct Reading<'a>(&'a Core);

impl Drop for Reading<'_> {
    fn drop(&mut self) {
        // The epoch first: a reconcile that finds none in flight then sees that one ended.
        self.0.read_epoch.fetch_add(1, Ordering::SeqCst);
        self.0.reads_in_flight.fetch_sub(1, Ordering::SeqCst);
    }
}

const SSH_CANCELLED: &str = "SSH login cancelled";

/// What to tell the user when the tunnel did not open.
fn ssh_error(login: &SshLogin, e: weechat_local::Error) -> String {
    if login.cancelled() {
        return SSH_CANCELLED.to_owned();
    }
    let message = e.to_string();
    if message.contains("Host key verification failed") {
        format!("{message}\nThe server's host key is not known yet: connect once with ssh in a terminal to check and accept it.")
    } else {
        message
    }
}

/// Re-open the SSH tunnel whenever ssh exits (the session keeps retrying the socket).
/// `login` and `_askpass` answer ssh's prompts for as long as the connection lives.
async fn supervise_tunnel(
    core: std::sync::Weak<Core>,
    mut tunnel: Tunnel,
    cfg: TunnelConfig,
    login: Arc<SshLogin>,
    _askpass: Option<AskpassServer>,
) {
    let mut backoff = Duration::from_secs(1);
    loop {
        let err = tunnel.wait_exit().await;
        // Drop the dead tunnel before opening a new one on the same socket path.
        drop(tunnel);
        if let Some(c) = core.upgrade() {
            c.set_status(|s| s.message = Some(format!("SSH tunnel closed: {err}")));
        } else {
            return;
        }
        tunnel = loop {
            tokio::time::sleep(backoff).await;
            let opened = Tunnel::open(&cfg).await;
            login.end_run(opened.is_ok()).await;
            match opened {
                Ok(t) => {
                    backoff = Duration::from_secs(1);
                    break t;
                }
                Err(e) => {
                    backoff = (backoff * 2).min(Duration::from_secs(60));
                    let Some(c) = core.upgrade() else { return };
                    if login.cancelled() {
                        // Asking again every few seconds would be worse: give up.
                        let id = login.profile_id.clone();
                        tokio::spawn(async move {
                            c.disconnect().await;
                            c.fail(&id, Problem::Setup { message: SSH_CANCELLED.to_owned() });
                        });
                        return;
                    }
                    c.set_status(|s| s.message = Some(format!("SSH: {}", ssh_error(&login, e))));
                }
            }
        };
    }
}

/// What the user is told when Blether's own SSH tunnel did not open (Android).
#[cfg(mobile)]
fn rust_tunnel_problem(login: &SshLogin, e: &blether_ssh::Error) -> Problem {
    use blether_ssh::Error;
    match e {
        Error::UnknownHostKey(fingerprint) => Problem::UnknownHostKey { fingerprint: fingerprint.clone() },
        Error::HostKeyChanged { .. } => Problem::Setup {
            message: format!("{e}. If the server's key really changed, edit the connection to confirm the new one."),
        },
        _ if login.cancelled() => Problem::Setup { message: SSH_CANCELLED.to_owned() },
        Error::Cancelled => Problem::Setup { message: SSH_CANCELLED.to_owned() },
        _ => Problem::Setup { message: e.to_string() },
    }
}

/// Reopen Blether's own SSH tunnel when it drops (Android), as [`supervise_tunnel`] does for
/// the desktop's; a refused host key or a cancelled sign-in ends the connection.
#[cfg(mobile)]
async fn supervise_rust_tunnel(core: std::sync::Weak<Core>, mut tunnel: blether_ssh::Tunnel, cfg: blether_ssh::Config, login: Arc<SshLogin>) {
    let Some(mut network) = core.upgrade().map(|c| c.network.subscribe()) else { return };
    let mut backoff = Duration::from_secs(1);
    // Reopen without waiting: the network changed, so the old session is gone for sure.
    let mut now = false;
    loop {
        let err = tokio::select! {
            e = tunnel.wait_exit() => e,
            _ = network.changed() => {
                now = true;
                "the network changed".to_owned()
            }
        };
        drop(tunnel);
        if let Some(c) = core.upgrade() {
            c.set_status(|s| s.message = Some(format!("SSH tunnel closed: {err}")));
        } else {
            return;
        }
        tunnel = loop {
            if !std::mem::take(&mut now) {
                tokio::select! {
                    _ = tokio::time::sleep(backoff) => {}
                    _ = network.changed() => backoff = Duration::from_secs(1),
                }
            }
            let opened = blether_ssh::Tunnel::open(&cfg).await;
            login.end_run(opened.is_ok()).await;
            match opened {
                Ok(t) => {
                    backoff = Duration::from_secs(1);
                    // The relay connection waits between attempts too: through the new
                    // tunnel, now.
                    if let Some(c) = core.upgrade() {
                        c.retry_now().await;
                    }
                    break t;
                }
                Err(e) => {
                    backoff = (backoff * 2).min(Duration::from_secs(60));
                    let Some(c) = core.upgrade() else { return };
                    // Asking again every few seconds would not help these: give up.
                    use blether_ssh::Error as E;
                    let fatal = login.cancelled()
                        || matches!(e, E::UnknownHostKey(_) | E::HostKeyChanged { .. } | E::Cancelled | E::Auth(_) | E::KeyRefused(_) | E::KeyNeeded(_) | E::Key(_));
                    if fatal {
                        let problem = rust_tunnel_problem(&login, &e);
                        let id = login.profile_id.clone();
                        tokio::spawn(async move {
                            c.disconnect().await;
                            c.fail(&id, problem);
                        });
                        return;
                    }
                    c.set_status(|s| s.message = Some(format!("SSH: {e}")));
                }
            }
        };
    }
}

/// Build credentials for a profile from stored secrets plus an optional typed TOTP code.
pub fn credentials(profile: &Profile, password: String, totp_code: Option<String>) -> Credentials {
    let totp = match (totp_code.filter(|c| !c.trim().is_empty()), profile.has_totp_secret) {
        (Some(code), _) => Totp::Code(code),
        (None, true) => crate::secrets::get(&profile.id, crate::secrets::Kind::TotpSecret).map_or(Totp::None, Totp::Secret),
        (None, false) => Totp::None,
    };
    Credentials { password, totp }
}

#[cfg(test)]
mod tests {
    use super::{ConnState, Status, alerts, is_filter_command, split_input};
    use crate::settings::NotifyOverride::{Always, Mute};
    use weechat_model::LineView;

    fn line(highlight: bool, notify_level: i8) -> LineView {
        LineView {
            id: 1,
            y: -1,
            date: 0,
            displayed: true,
            highlight,
            notify_level,
            prefix: vec![],
            message: vec![],
            tags: vec![],
            nick: Some("bob".into()),
            self_msg: false,
            event: false,
        }
    }

    #[test]
    fn filter_commands_are_recognised() {
        for yes in ["/filter add j * irc_join *", "/FILTER toggle", "/filter", "  /filter del j"] {
            assert!(is_filter_command(yes), "{yes}");
        }
        for no in ["/filters", "filter add", "/say /filter", "/fset filter"] {
            assert!(!is_filter_command(no), "{no}");
        }
    }

    #[test]
    fn per_buffer_notification_overrides() {
        let (highlight, private, message, low) = (line(true, 3), line(false, 2), line(false, 1), line(false, 0));
        // As in the settings: highlights and private messages only.
        assert!(alerts(&highlight, "channel", None) && alerts(&private, "channel", None));
        assert!(!alerts(&message, "channel", None) && !alerts(&low, "channel", None));
        assert!(alerts(&low, "private", None), "anything in a query, as before");
        let backlog = line(false, -1);
        for over in [None, Some(Always)] {
            assert!(!alerts(&backlog, "private", over), "the logger's backlog in a new query");
        }
        // Muted: nothing, not even highlights or queries.
        for l in [&highlight, &private, &message] {
            assert!(!alerts(l, "channel", Some(Mute)));
        }
        assert!(!alerts(&message, "private", Some(Mute)));
        // Always: ordinary messages too, but not joins and other low lines.
        assert!(alerts(&message, "channel", Some(Always)) && alerts(&highlight, "channel", Some(Always)));
        assert!(!alerts(&low, "channel", Some(Always)));
    }

    #[test]
    fn status_carries_the_latency() {
        let s = Status { state: ConnState::Connected, latency_ms: Some(42), ..Status::default() };
        let v = serde_json::to_value(&s).unwrap();
        assert_eq!(v["latency_ms"], 42);
        assert_eq!(v["state"], "connected");
        assert!(serde_json::to_value(Status::default()).unwrap()["latency_ms"].is_null());
    }

    #[test]
    fn split_multiline_input() {
        assert_eq!(split_input("hello", false), vec!["hello"]);
        assert_eq!(split_input("/join #a", false), vec!["/join #a"]);
        assert_eq!(split_input("a\n\n/b\nc\n", false), vec!["a", "//b", "c"]);
        assert_eq!(split_input("a\nb", true), vec!["a\nb"]);
        assert!(split_input("\n", false).is_empty());
    }
}
