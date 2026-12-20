use parking_lot::Mutex;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use blether_store::{Before, Store};
use chrono::{DateTime, Utc};
use futures_util::StreamExt;
use serde::Serialize;
use tokio::sync::{Mutex as AsyncMutex, Notify, mpsc, oneshot};
use weechat_api::auth::Totp;
use weechat_api::session::{FatalError, SessionUpdate};
use weechat_api::{BufferId, Colors, Completion, Credentials, Eager, Endpoint, Event, Proxy, Script, Session, SessionConfig, TlsConfig};
use weechat_local::headless::Managed;
use weechat_local::ssh::askpass::AskpassServer;
use weechat_local::ssh::{self, RemoteTarget, Tunnel, TunnelConfig};
use weechat_model::search::search;
pub use weechat_model::search::{Hit, SearchQuery};
use weechat_model::{Away, Delta, Hotlist, LineView, Model};

pub use crate::mentions::Mention;
use crate::settings::{NotifyOverride, Prefs, Profile, SoundMode, Target};
use crate::ssh_login::{SshAnswer, SshLogin, SshPrompt};
pub use crate::watch::WatchKind;
use crate::watch::{Step as WatchStep, WatchPrefs, WatchState, watch_kind};

/// WeeChat's core buffer: where most commands are run and print, and options are set.
const CORE: &str = "core.weechat";

mod admin;
mod alerts;
mod connect;
mod history;
mod manage;
mod options;
mod pump;
mod read;
mod reply;
mod search;
mod secure;

pub use alerts::*;
pub use connect::*;
use pump::*;
use read::*;
pub use search::*;
pub use secure::SecurePrompt;
use secure::SecureState;

/// Lines fetched per buffer on (re)connection.
pub const INITIAL_LINES: i32 = -300;

/// How often the relay is pinged while Blether is on screen (the session's default)…
pub const PING_ON_SCREEN: Duration = Duration::from_secs(30);
/// …and while it is off screen (Android, [`Core::set_off_screen`]).
pub const PING_OFF_SCREEN: Duration = Duration::from_secs(120);
/// Lines fetched by the first "load more" step of a buffer; each next step asks for twice as
/// many, up to [`PAGE_LINES_MAX`] (the relay has no offset: every step fetches what is loaded
/// too, so growing pages reach a buffer's beginning in fewer, smaller requests).
pub const PAGE_LINES: usize = 400;
pub const PAGE_LINES_MAX: usize = 3200;

/// The page after `last` ([`PAGE_LINES`] first).
pub fn next_page(last: Option<usize>) -> usize {
    last.map_or(PAGE_LINES, |p| (p * 2).min(PAGE_LINES_MAX))
}
/// Buffers, first by number, whose lines come with the sync; the others are fetched when
/// first shown (G24).
pub const EAGER_FIRST: usize = 25;
/// Lines fetched at most per buffer to fill the gap since the last visit (G19).
pub const CATCH_UP_LINES: usize = weechat_model::MAX_LINES;
/// Lines notified at most per buffer for what arrived while Blether was disconnected (A1):
/// as many as an Android notification lists.
pub const MISSED_ALERTS: usize = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Default, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ConnState {
    #[default]
    Idle,
    Connecting,
    Connected,
    Reconnecting,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Problem {
    Auth {
        message: String,
    },
    /// The profile does not remember its password and none was given for this session.
    PasswordRequired,
    TotpRequired,
    TotpInvalid,
    /// The relay's certificate is not trusted. `pinned`: the fingerprint trusted before, when
    /// there is one (the certificate changed: renewed, or someone is in between).
    UntrustedCertificate {
        fingerprint: String,
        pinned: Option<String>,
        reason: weechat_api::CertProblem,
    },
    /// Android: the SSH server's host key is not confirmed yet (`SHA256:…`).
    UnknownHostKey {
        fingerprint: String,
    },
    UnsupportedVersion {
        version: String,
    },
    NoCommonHashAlgo,
    Setup {
        message: String,
    },
}

impl From<FatalError> for Problem {
    fn from(f: FatalError) -> Self {
        match f {
            FatalError::Auth(message) => Problem::Auth { message },
            FatalError::TotpRequired => Problem::TotpRequired,
            FatalError::TotpInvalid => Problem::TotpInvalid,
            FatalError::NoCommonHashAlgo => Problem::NoCommonHashAlgo,
            FatalError::UntrustedCertificate { fingerprint_sha256, pinned, reason } => {
                Problem::UntrustedCertificate { fingerprint: fingerprint_sha256, pinned, reason }
            }
            FatalError::UnsupportedVersion(version) => Problem::UnsupportedVersion { version },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Default, schemars::JsonSchema)]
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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, schemars::JsonSchema)]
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
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Default, schemars::JsonSchema)]
pub struct ConnectionInfo {
    pub weechat_version: Option<String>,
    pub relay_api_version: Option<String>,
    /// Scripts loaded in WeeChat.
    pub scripts: Vec<Script>,
}

/// Events pushed to the UI.
#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum UiEvent {
    Status {
        status: Status,
    },
    /// Model changes, in order: the page applies them all, then shows the result once.
    Deltas {
        deltas: Vec<Delta>,
    },
    /// ssh asks for a password or passphrase: show a pop-up, answer with
    /// [`Core::answer_ssh_prompt`].
    SshPrompt {
        prompt: SshPrompt,
    },
    /// The prompt was answered or withdrawn: close its pop-up.
    SshPromptDone {
        id: u64,
    },
    /// WeeChat's secured data is still encrypted: ask for its passphrase, answer with
    /// [`Core::answer_secure_prompt`].
    SecurePrompt {
        prompt: SecurePrompt,
    },
    /// The data was decrypted, or the question dropped: close the pop-up.
    SecurePromptDone {
        id: u64,
    },
    /// A profile changed outside the connection form (e.g. an SSH secret was saved).
    Profile {
        profile: Profile,
    },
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
    /// Android: something shared into Blether from another app (Share → Blether): `text` for a
    /// buffer's message box, or `path`, a copy of a shared file, to upload. The page asks which
    /// buffer. (Declared everywhere, as the page's types come from here.)
    #[cfg_attr(desktop, allow(dead_code))]
    Share {
        #[serde(skip_serializing_if = "Option::is_none")]
        text: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        path: Option<String>,
        /// A file was shared but could not be read.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        unreadable: bool,
    },
    /// A notification's "Mark read": the buffer was marked read.
    MarkRead {
        buffer_id: BufferId,
    },
    /// An `irc://` link to open (Blether is the desktop's handler for them).
    IrcLink {
        link: crate::irc_link::IrcLink,
    },
    /// Everything was marked read (from the window or the tray): mentions count as seen.
    AllRead,
    /// Android's font size changed (its scale, 1 = default): the page's text follows it.
    /// (Sent only on Android; declared everywhere, as the page's types come from here.)
    #[cfg_attr(desktop, allow(dead_code))]
    SystemFontScale {
        scale: f32,
    },
}

/// What the page receives: an event, and the connection (profile id) it is about; none for
/// the app's own events. Buffer ids in it are the app's ([`crate::connections::Ids`]).
#[derive(Debug, Clone, Serialize)]
pub struct PageEvent {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profile_id: Option<String>,
    #[serde(flatten)]
    pub event: UiEvent,
}

/// `UiEvent & { profile_id?: string }` for the page's types (a derived schema would repeat
/// every event).
impl schemars::JsonSchema for PageEvent {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "PageEvent".into()
    }

    fn json_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        let event = generator.subschema_for::<UiEvent>();
        schemars::json_schema!({
            "description": "What the page receives: an event, and the connection (profile id) it is about; none for the app's own events.",
            "allOf": [
                { "type": "object", "properties": { "profile_id": { "type": "string" } } },
                event,
            ],
        })
    }
}

/// How long after a `/filter` command its lines are fetched again.
const FILTER_SETTLE: Duration = Duration::from_millis(300);
/// How long a free buffer's lines, or the buffer numbers after a close, wait before they are
/// fetched again: a redraw or a series of closes is done by then, and fetched once.
const REFRESH_SETTLE: Duration = Duration::from_millis(300);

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
    /// WeeChat's `/secure` passphrase was saved for a profile, or removed.
    fn secure_passphrase_saved(&self, _profile_id: &str, _saved: bool) {}
    /// A relay password typed for this connection worked (the sync came): keep it, in the
    /// keyring when `remember`, else for this session.
    fn keep_password(&self, _profile_id: &str, _password: String, _remember: bool) {}
    /// A line mentioned the user (mention history, G16). The same line can come again (in a
    /// resync, or as WeeChat's backlog after a restart): the receiver drops duplicates.
    fn mention(&self, _mention: Mention) {}
    /// The newest line date (ms, WeeChat's clock) a connection to the profile has seen, kept
    /// across runs: lines after it that arrive with a sync off screen are notified (A1).
    fn alerted_until(&self, _profile_id: &str) -> Option<i64> {
        None
    }
    fn set_alerted_until(&self, _profile_id: &str, _date: i64) {}
}

#[derive(Debug, Clone, Copy, Default)]
struct View {
    focused: bool,
    /// The buffer shown (in a split view, the pane being typed in).
    buffer: Option<BufferId>,
    /// The other pane's buffer in a split view (W3).
    beside: Option<BufferId>,
}

impl View {
    /// The buffers being read: those shown, while the window has the focus.
    fn read(&self) -> Vec<BufferId> {
        if !self.focused {
            return Vec::new();
        }
        self.buffer.into_iter().chain(self.beside.filter(|b| Some(*b) != self.buffer)).collect()
    }

    fn reads(&self, id: BufferId) -> bool {
        self.focused && (self.buffer == Some(id) || self.beside == Some(id))
    }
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

/// What belongs to the connection, under one lock ([`Core::state`]). The lock is never held
/// across an `.await`, and [`Mirrors`] is never locked while it is held.
#[derive(Default)]
struct State {
    model: Model,
    status: Status,
    view: View,
    /// Scripts loaded in WeeChat, asked for once per connection.
    scripts: Option<Vec<Script>>,
    /// The alerts about watched nicks in progress (G17).
    watch_state: WatchState,
    /// Every line of the buffers searched (G15), fetched once per connection.
    search_cache: SearchCache,
    /// The local history to keep for the connected profile (G19), if it is on.
    history: Option<Arc<Store>>,
    /// Per buffer (full name), the dates (ms) of its oldest and newest stored lines before the
    /// last sync: what the history held from earlier visits.
    stored: HashMap<String, (i64, i64)>,
    /// Buffers whose oldest lines now come from the local history: older ones too, below the
    /// date and id of the oldest line read from it (`None`: below the oldest line shown).
    from_store: HashMap<BufferId, Option<(DateTime<Utc>, i64)>>,
    /// Each buffer as WeeChat last described it (without lines), for the history to show it
    /// offline even when turned on after the sync.
    descriptions: HashMap<BufferId, weechat_api::Buffer>,
    /// Buffers being read got lines that WeeChat does not know were read yet, and when to
    /// tell it ([`READ_SYNC_DELAY`] after the last one; [`read_syncer`] does). One per pane.
    pending_read: Vec<(BufferId, tokio::time::Instant)>,
    last_sound: Option<Instant>,
    /// The last page of older lines asked for, per buffer ([`next_page`]); reset at each sync.
    pages: HashMap<BufferId, usize>,
    /// The profile connected to and the newest line date seen from it ([`Core::notify_missed`]),
    /// kept through a disconnect.
    alerted: Option<(String, i64)>,
    /// Free buffers to fetch again shortly ([`Core::refresh_free_soon`]).
    free_refresh: HashSet<BufferId>,
    /// The buffer numbers are to be fetched again shortly ([`Core::refresh_numbers_soon`]).
    numbers_refresh: bool,
    /// Work started for the connection in the background (refreshes, filling buffers from the
    /// history): ended with it.
    background: Vec<tokio::task::AbortHandle>,
    /// The latest sync's filling of buffers from the history ([`Core::fill_from_history`]).
    history_fill: Option<tokio::task::AbortHandle>,
    /// The buffers left (no longer shown) that WeeChat was not told about yet: the last of
    /// views switched quickly tells it ([`Core::set_view`]).
    left: Vec<BufferId>,
}

impl State {
    /// Forget the connection: the model (for an empty one), the status and what was kept
    /// about its buffers.
    fn clear_connection(&mut self, model: Model) {
        self.model = model;
        self.status = Status::default();
        self.scripts = None;
        self.watch_state = WatchState::default();
        self.search_cache.clear();
        self.stored.clear();
        self.from_store.clear();
        self.descriptions.clear();
        self.pending_read.clear();
        self.pages.clear();
        self.free_refresh.clear();
        self.numbers_refresh = false;
        for task in self.background.drain(..) {
            task.abort();
        }
        self.left.clear();
        self.history_fill = None;
    }

    /// Keep a background task of the connection, to end with it.
    fn keep_task(&mut self, task: tokio::task::AbortHandle) {
        self.background.retain(|t| !t.is_finished());
        self.background.push(task);
    }
}

/// Blether's settings as the core reads them ([`Core::mirrors`]), set by the page.
struct Mirrors {
    prefs: Prefs,
    /// Watched nicks per profile id (settings' `watch`).
    watch: HashMap<String, Vec<String>>,
    /// Per-buffer notification overrides (settings' `notify_overrides`: profile id → buffer
    /// full name → override), read for the connected profile.
    notify_overrides: HashMap<String, HashMap<String, NotifyOverride>>,
    /// Buffers (full names) whose lines are fetched with the sync besides the first
    /// [`EAGER_FIRST`]: the pinned ones and the one to reopen (G24).
    eager_names: Vec<String>,
}

pub struct Core {
    shell: Arc<dyn Shell>,
    state: Mutex<State>,
    mirrors: Mutex<Mirrors>,
    active: AsyncMutex<Option<Active>>,
    /// Connection attempts, counted: bumped by each connect and disconnect, so an attempt
    /// still signing in knows it was replaced ([`Core::connect`]).
    attempt: AtomicU64,
    /// Woken at each bump of `attempt`: what an attempt waits for ends when it is replaced.
    attempt_kick: Notify,
    /// Closed for good ([`Core::close`]): it never connects again.
    closed: AtomicBool,
    /// Bumped by each [`Core::set_view`]: only the latest tells WeeChat what was read or left.
    view_epoch: AtomicU64,
    /// Held while a view tells WeeChat what was read or left, so that views do it in order.
    view_sends: AsyncMutex<()>,
    hotlist_kick: Arc<Notify>,
    /// Bumped when Blether clears counts as read, before and once WeeChat was told: a hotlist
    /// fetched across a bump may predate the read, and is not applied ([`hotlist_reconciler`]).
    read_epoch: AtomicU64,
    /// Reads being told to WeeChat ([`Core::reading`]): none is applied over them either.
    reads_in_flight: AtomicUsize,
    /// SSH prompts waiting for the user.
    ssh_prompts: Mutex<HashMap<u64, PendingPrompt>>,
    next_prompt: AtomicU64,
    /// WeeChat's secured data, for the connection ([`secure`]): taken alone, briefly.
    secure: Mutex<SecureState>,
    /// Program ssh runs to ask for passwords (`SSH_ASKPASS`): this binary.
    askpass_program: Mutex<Option<PathBuf>>,
    /// Bumped when the device's network changes ([`Core::network_changed`], Android), or
    /// when the relay stopped answering through Blether's own SSH tunnel: either way the
    /// tunnel is reopened.
    network: tokio::sync::watch::Sender<u64>,
    /// Blether is off screen (Android): the relay is pinged less often ([`PING_OFF_SCREEN`]).
    off_screen: AtomicBool,
    read_kick: Arc<Notify>,
    /// A relay password typed for the connection being made, kept ([`Shell::keep_password`])
    /// once its sync comes, which means WeeChat accepted it; dropped by a disconnect.
    typed_password: Mutex<Option<TypedPassword>>,
    /// Commands whose answer is read back from a buffer ([`reply`]).
    replies: reply::Replies,
}

/// See [`Core::connect`]'s `typed`.
struct TypedPassword {
    profile_id: String,
    password: String,
    remember: bool,
}

impl Core {
    pub fn new(shell: Arc<dyn Shell>, prefs: Prefs) -> Arc<Core> {
        let mut state = State::default();
        state.model.set_local_read(!prefs.sync_read_state);
        Arc::new(Core {
            shell,
            state: Mutex::new(state),
            mirrors: Mutex::new(Mirrors { prefs, watch: HashMap::new(), notify_overrides: HashMap::new(), eager_names: Vec::new() }),
            active: AsyncMutex::new(None),
            attempt: AtomicU64::new(0),
            attempt_kick: Notify::new(),
            closed: AtomicBool::new(false),
            view_epoch: AtomicU64::new(0),
            view_sends: AsyncMutex::new(()),
            hotlist_kick: Arc::new(Notify::new()),
            read_epoch: AtomicU64::new(0),
            reads_in_flight: AtomicUsize::new(0),
            ssh_prompts: Mutex::new(HashMap::new()),
            next_prompt: AtomicU64::new(1),
            secure: Mutex::new(SecureState::default()),
            askpass_program: Mutex::new(std::env::current_exe().ok()),
            network: tokio::sync::watch::channel(0).0,
            off_screen: AtomicBool::new(false),
            typed_password: Mutex::new(None),
            read_kick: Arc::new(Notify::new()),
            replies: reply::Replies::new(),
        })
    }

    /// The connection's state, locked. Not across an `.await`, and not while [`Core::mirrors`]
    /// is locked.
    fn state(&self) -> parking_lot::MutexGuard<'_, State> {
        self.state.lock()
    }

    /// The settings the core reads, locked (briefly: nothing else is locked under it).
    fn mirrors(&self) -> parking_lot::MutexGuard<'_, Mirrors> {
        self.mirrors.lock()
    }

    pub fn set_prefs(&self, prefs: Prefs) {
        let deltas = self.state().model.set_local_read(!prefs.sync_read_state);
        self.mirrors().prefs = prefs;
        self.emit_deltas(deltas);
        if !self.state().model.local_read_mode() {
            // Back to WeeChat's counts.
            self.hotlist_kick.notify_one();
        }
    }

    /// Full name of a buffer (`irc.libera.#weechat`), stable across WeeChat restarts.
    pub fn buffer_name(&self, id: BufferId) -> Option<String> {
        self.state().model.meta(id).map(|m| m.name.clone())
    }

    /// Report a problem that stops connecting before any attempt (e.g. no password).
    pub fn fail(&self, profile_id: &str, problem: Problem) {
        if self.closed.load(Ordering::SeqCst) {
            return;
        }
        self.set_status(|s| {
            *s = Status { state: ConnState::Failed, profile_id: Some(profile_id.to_owned()), problem: Some(problem), ..Status::default() }
        });
    }

    /// Nothing is kept about a connection: true after [`Core::disconnect`] (for tests).
    #[doc(hidden)]
    pub fn holds_no_connection(&self) -> bool {
        let state = self.state();
        state.model.buffer_ids().is_empty()
            && state.status == Status::default()
            && state.scripts.is_none()
            && state.watch_state.is_empty()
            && state.search_cache.is_empty()
            && state.stored.is_empty()
            && state.from_store.is_empty()
            && state.descriptions.is_empty()
            && state.pending_read.is_empty()
            && state.pages.is_empty()
    }

    pub fn status(&self) -> Status {
        self.state().status.clone()
    }

    fn set_status(&self, f: impl FnOnce(&mut Status)) {
        let status = {
            let s = &mut self.state().status;
            f(s);
            s.clone()
        };
        self.shell.emit(UiEvent::Status { status });
    }

    /// Full current state for a (re)attaching UI.
    pub fn snapshot(&self) -> Delta {
        let state = self.state();
        Delta::Reset { buffers: state.model.snapshots(), version: state.model.version.clone() }
    }

    /// Send text or a command. Multi-line text on buffers without multiline input is sent
    /// line by line, and continuation lines starting with `/` are escaped so they are
    /// sent as text rather than executed.
    ///
    /// After a `/filter` command, the lines shown are fetched again for their new `displayed`
    /// (in the background: WeeChat tells clients nothing when its filters change).
    pub async fn send_input(self: &Arc<Self>, buffer_id: BufferId, text: &str) -> Result<(), String> {
        let conn = self.connection().await?;
        let multiline = self.state().model.meta(buffer_id).is_some_and(|m| m.input_multiline);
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
            let model = &self.state().model;
            model.buffer_ids().into_iter().map(|id| (id, model.weechat_line_count(id))).filter(|(_, n)| *n > 0).collect()
        };
        for (id, count) in held {
            let count = i32::try_from(count).unwrap_or(i32::MAX);
            // A buffer closed meanwhile: skip it.
            let Ok(lines) = conn.lines(id, -count, Colors::Strip).await else { continue };
            let deltas = self.state().model.refresh_displayed(id, &lines);
            if !deltas.is_empty() {
                self.emit_deltas(deltas);
            }
        }
        // Search skips filtered lines: fetch them again next time.
        self.state().search_cache.clear();
        Ok(())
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
        self.state().model.find_by_name(name).is_some()
    }

    /// Versions and loaded scripts of the connected WeeChat. Scripts are fetched the first
    /// time and kept until the next (re)connection.
    pub async fn connection_info(&self) -> Result<ConnectionInfo, String> {
        let conn = self.connection().await?;
        let version = self.state().model.version.clone();
        // Asked for without the lock held; two asking at once both fetch them.
        let cached = self.state().scripts.clone();
        let scripts = match cached {
            Some(scripts) => scripts,
            None => {
                let scripts = conn.scripts().await.map_err(|e| e.to_string())?;
                self.state().scripts = Some(scripts.clone());
                scripts
            }
        };
        Ok(ConnectionInfo {
            weechat_version: version.as_ref().map(|v| v.weechat_version.clone()),
            relay_api_version: version.map(|v| v.relay_api_version),
            scripts,
        })
    }

    pub async fn complete(&self, buffer_id: BufferId, text: &str, position: usize) -> Result<Completion, String> {
        let conn = self.connection().await?;
        conn.completion(buffer_id, text, Some(position)).await.map_err(|e| e.to_string())
    }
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

#[cfg(test)]
mod tests {
    use super::{ConnState, INITIAL_LINES, PAGE_LINES_MAX, Status, alerts, is_filter_command, next_page, split_input};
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
        // …but joins, parts, quits and nick changes, nowhere and with any override.
        let event = LineView { event: true, ..line(false, 0) };
        let event_highlight = LineView { event: true, ..line(true, 3) };
        for over in [None, Some(Always)] {
            for kind in ["private", "channel"] {
                assert!(!alerts(&event, kind, over) && !alerts(&event_highlight, kind, over), "{kind} {over:?}");
            }
        }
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

    /// The requests that load a buffer holding `holds` lines to its beginning, from the lines
    /// fetched at connecting: the relay answers with at most what it holds, and fewer than
    /// asked means there is nothing older.
    fn requests(holds: usize) -> Vec<usize> {
        let (mut have, mut last, mut asked) = (INITIAL_LINES.unsigned_abs() as usize, None, Vec::new());
        loop {
            let page = next_page(last);
            last = Some(page);
            let want = have + page;
            asked.push(want);
            have = want.min(holds);
            if have < want {
                return asked;
            }
        }
    }

    #[test]
    fn pages_double_up_to_a_bound() {
        assert_eq!(requests(4096), [700, 1500, 3100, 6300]);
        assert_eq!(requests(4096).iter().sum::<usize>(), 11_600);
        assert_eq!(requests(2000), [700, 1500, 3100]);
        assert_eq!(next_page(Some(PAGE_LINES_MAX)), PAGE_LINES_MAX);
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
