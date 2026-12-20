//! Reconnecting session: handshake → WebSocket → race-free initial sync → event stream,
//! with keepalive pings and exponential backoff. After every (re)connection the owner
//! receives a full snapshot ([`SessionUpdate::Synced`]) and must replace its state.

use std::time::Duration;

use std::sync::Arc;

use tokio::sync::{Notify, mpsc, watch};

use crate::auth::{Credentials, HashAlgo};
use crate::connection::{Connection, EVENTS_QUEUED, Eager, FELL_BEHIND, Incoming};
use crate::error::{Error, Result};
use crate::event::Event;
use crate::transport::{CertProblem, Endpoint};
use crate::types::{Buffer, Colors, HotlistEntry, Version};
use crate::{MIN_RELAY_API_VERSION, http};

/// The error of a connection dropped because a ping went unanswered.
pub const PING_TIMEOUT: &str = "ping timeout";

/// After an `upgrade` event, the next ping goes out this soon: `/upgrade -save` (and an
/// upgrade that failed) announce it too, but WeeChat goes on, and answers.
pub const UPGRADE_CHECK: Duration = Duration::from_secs(3);

#[derive(Debug, Clone)]
pub struct SessionConfig {
    pub endpoint: Endpoint,
    pub credentials: Credentials,
    /// Lines fetched per buffer on sync (negative = last N).
    pub initial_lines: i32,
    pub colors: Colors,
    /// Buffers whose lines are fetched on sync; `None` = all. The others arrive without
    /// lines (`Buffer::lines == None`).
    pub eager: Option<Eager>,
    /// Algorithms offered in the handshake (strongest first).
    pub hash_algos: Vec<HashAlgo>,
    pub ping_interval: Duration,
    pub ping_timeout: Duration,
    /// How long a ping asked for with [`Session::ping_now`] may take.
    pub probe_timeout: Duration,
    pub max_backoff: Duration,
}

impl SessionConfig {
    pub fn new(endpoint: Endpoint, credentials: Credentials) -> Self {
        Self {
            endpoint,
            credentials,
            initial_lines: -300,
            colors: Colors::Weechat,
            eager: None,
            // `plain` is only offered on transports that are already private.
            hash_algos: HashAlgo::ALL.to_vec(),
            ping_interval: Duration::from_secs(30),
            ping_timeout: Duration::from_secs(15),
            probe_timeout: Duration::from_secs(5),
            max_backoff: Duration::from_secs(60),
        }
    }
}

#[derive(Debug)]
pub enum SessionUpdate {
    Connecting { attempt: u32 },
    /// Fresh full state; replaces anything known before.
    Synced { version: Version, buffers: Vec<Buffer>, hotlist: Vec<HotlistEntry> },
    Event(Event),
    Latency(Duration),
    /// Connection lost. `retry_in == None` means a permanent error (bad password,
    /// untrusted certificate, …): the session has stopped and needs user action.
    Disconnected { error: Option<String>, fatal: Option<FatalError>, retry_in: Option<Duration> },
}

/// Errors that stop the session until the user changes something.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FatalError {
    Auth(String),
    TotpRequired,
    TotpInvalid,
    NoCommonHashAlgo,
    UntrustedCertificate { fingerprint_sha256: String, pinned: Option<String>, reason: CertProblem },
    UnsupportedVersion(String),
}

fn fatal(e: &Error) -> Option<FatalError> {
    Some(match e {
        Error::Auth(m) => FatalError::Auth(m.clone()),
        Error::TotpRequired => FatalError::TotpRequired,
        Error::TotpInvalid => FatalError::TotpInvalid,
        Error::NoCommonHashAlgo => FatalError::NoCommonHashAlgo,
        Error::UntrustedCertificate { fingerprint_sha256, pinned, reason } => FatalError::UntrustedCertificate {
            fingerprint_sha256: fingerprint_sha256.clone(),
            pinned: pinned.clone(),
            reason: *reason,
        },
        Error::UnsupportedVersion { found, .. } => FatalError::UnsupportedVersion(found.clone()),
        _ => return None,
    })
}

/// Handle to a running session task.
pub struct Session {
    conn: watch::Receiver<Option<Connection>>,
    stop: watch::Sender<bool>,
    retry: Arc<Notify>,
    /// Bumped by [`Session::reconnect_now`]; a change since the attempt began drops the connection.
    reconnect: watch::Sender<u64>,
    /// The keepalive ping's interval ([`Session::set_ping_interval`]).
    ping_interval: watch::Sender<Duration>,
    /// Asks for a ping now ([`Session::ping_now`]).
    probe: Arc<Notify>,
}

impl Session {
    /// The updates are bounded ([`EVENTS_QUEUED`]): events past it close the connection,
    /// to be made again and synced (see [`crate::connection::FELL_BEHIND`]); the session's own
    /// news (connecting, synced, disconnected) waits for room instead.
    pub fn start(config: SessionConfig) -> (Session, mpsc::Receiver<SessionUpdate>) {
        let (conn_tx, conn_rx) = watch::channel(None);
        let (stop_tx, stop_rx) = watch::channel(false);
        let (up_tx, up_rx) = mpsc::channel(EVENTS_QUEUED);
        let retry = Arc::new(Notify::new());
        let (reconnect, reconnect_rx) = watch::channel(0);
        let (ping_interval, ping_rx) = watch::channel(config.ping_interval);
        let probe = Arc::new(Notify::new());
        let control = Control { stop: stop_rx, retry: retry.clone(), reconnect: reconnect_rx, ping_interval: ping_rx, probe: probe.clone() };
        tokio::spawn(run(config, conn_tx, up_tx, control));
        (Session { conn: conn_rx, stop: stop_tx, retry, reconnect, ping_interval, probe }, up_rx)
    }

    /// The current live connection, if synced.
    pub fn connection(&self) -> Option<Connection> {
        self.conn.borrow().clone()
    }

    /// Wait until a connection is available (or the session stops).
    pub async fn wait_connected(&self) -> Option<Connection> {
        let mut rx = self.conn.clone();
        loop {
            if let Some(c) = rx.borrow_and_update().clone() {
                return Some(c);
            }
            rx.changed().await.ok()?;
        }
    }

    pub fn stop(&self) {
        let _ = self.stop.send(true);
    }

    /// Waiting between two attempts: try again now (a "Reconnect now" button). Asked while
    /// connected or connecting, the next wait is skipped.
    pub fn retry_now(&self) {
        self.retry.notify_one();
    }

    /// The network changed under the connection (a phone moving from Wi-Fi to mobile data):
    /// drop it and connect again now, rather than wait for a ping to time out; while waiting
    /// between attempts, try now.
    pub fn reconnect_now(&self) {
        self.reconnect.send_modify(|n| *n += 1);
        self.retry.notify_one();
    }

    /// Ping every `interval` from now on (a phone off screen pings less often).
    pub fn set_ping_interval(&self, interval: Duration) {
        self.ping_interval.send_if_modified(|i| std::mem::replace(i, interval) != interval);
    }

    /// Ping now, allowing [`SessionConfig::probe_timeout`] for the answer: a connection that
    /// may have died unnoticed (a phone back on screen) is replaced at once if it did. Asked
    /// while not connected, the next connection is pinged as soon as it is made.
    pub fn ping_now(&self) {
        self.probe.notify_one();
    }
}

/// What a [`Session`] handle asks of its task.
struct Control {
    stop: watch::Receiver<bool>,
    retry: Arc<Notify>,
    reconnect: watch::Receiver<u64>,
    ping_interval: watch::Receiver<Duration>,
    probe: Arc<Notify>,
}

impl Drop for Session {
    fn drop(&mut self) {
        self.stop();
    }
}

async fn connect_once(
    cfg: &SessionConfig,
) -> Result<(Connection, mpsc::Receiver<Incoming>, Version, Vec<Buffer>, Vec<HotlistEntry>)> {
    let mut offer = cfg.hash_algos.clone();
    if !cfg.endpoint.is_secure() {
        offer.retain(|a| *a != HashAlgo::Plain);
    }
    let params = http::handshake(&cfg.endpoint, &offer).await?;
    let (conn, rx) = Connection::connect(&cfg.endpoint, &params, &cfg.credentials).await?;
    let version = conn.version().await?;
    if version.relay_api_version_number < MIN_RELAY_API_VERSION {
        conn.close();
        return Err(Error::UnsupportedVersion { found: version.relay_api_version, min: MIN_RELAY_API_VERSION });
    }
    let (buffers, hotlist) = conn.sync(cfg.initial_lines, cfg.colors, cfg.eager.as_ref()).await?;
    Ok((conn, rx, version, buffers, hotlist))
}

/// One keepalive ping; false if it got no answer within `timeout`.
async fn ping(conn: &Connection, timeout: Duration, up: &mpsc::Sender<SessionUpdate>) -> bool {
    match tokio::time::timeout(timeout, conn.ping()).await {
        Ok(Ok(rtt)) => {
            // Shown in the status bar: one missed is no loss.
            let _ = up.try_send(SessionUpdate::Latency(rtt));
            true
        }
        _ => false,
    }
}

async fn run(cfg: SessionConfig, conn_tx: watch::Sender<Option<Connection>>, up: mpsc::Sender<SessionUpdate>, control: Control) {
    let Control { mut stop, retry, mut reconnect, ping_interval: mut ping_every, probe } = control;
    let mut attempt: u32 = 0;
    loop {
        if *stop.borrow() {
            return;
        }
        let _ = up.send(SessionUpdate::Connecting { attempt }).await;
        reconnect.borrow_and_update();
        let result = tokio::select! {
            r = connect_once(&cfg) => r,
            _ = stop.changed() => return,
        };
        let mut immediate_retry = false;
        let error = match result {
            Err(e) => {
                if let Some(f) = fatal(&e) {
                    let _ = up.send(SessionUpdate::Disconnected { error: Some(e.to_string()), fatal: Some(f), retry_in: None }).await;
                    return;
                }
                Some(e.to_string())
            }
            Ok((conn, mut rx, version, buffers, hotlist)) => {
                attempt = 0;
                conn_tx.send_replace(Some(conn.clone()));
                let _ = up.send(SessionUpdate::Synced { version, buffers, hotlist }).await;
                let every = *ping_every.borrow_and_update();
                let mut ping_timer = tokio::time::interval_at(tokio::time::Instant::now() + every, every);
                let reason = loop {
                    tokio::select! {
                        msg = rx.recv() => match msg {
                            Some(Incoming::Event(ev)) => {
                                let after_upgrade = matches!(ev, Event::UpgradeEnded);
                                let quit = matches!(ev, Event::Quit);
                                if matches!(ev, Event::Upgrade) {
                                    ping_timer.reset_after(UPGRADE_CHECK);
                                }
                                if let Err(mpsc::error::TrySendError::Full(_)) = up.try_send(SessionUpdate::Event(ev)) {
                                    tracing::warn!("{FELL_BEHIND} ({EVENTS_QUEUED} updates waiting): reconnecting");
                                    immediate_retry = true;
                                    conn.close();
                                    break Some(FELL_BEHIND.to_owned());
                                }
                                if after_upgrade {
                                    // Pointers/ids survive /upgrade but resync to be safe.
                                    immediate_retry = true;
                                    conn.close();
                                    break Some("WeeChat upgraded".to_owned());
                                }
                                if quit {
                                    break Some("WeeChat quit".to_owned());
                                }
                            }
                            Some(Incoming::Closed(r)) => break r.or_else(|| Some("connection closed".into())),
                            None => break Some("connection closed".into()),
                        },
                        _ = ping_timer.tick() => {
                            if !ping(&conn, cfg.ping_timeout, &up).await {
                                conn.close();
                                break Some(PING_TIMEOUT.into());
                            }
                        }
                        _ = probe.notified() => {
                            ping_timer.reset();
                            if !ping(&conn, cfg.probe_timeout, &up).await {
                                conn.close();
                                break Some(PING_TIMEOUT.into());
                            }
                        }
                        Ok(()) = ping_every.changed() => {
                            let every = *ping_every.borrow_and_update();
                            ping_timer = tokio::time::interval_at(tokio::time::Instant::now() + every, every);
                        }
                        _ = reconnect.changed() => {
                            immediate_retry = true;
                            conn.close();
                            break Some("the network changed".to_owned());
                        }
                        _ = stop.changed() => {
                            conn.close();
                            conn_tx.send_replace(None);
                            return;
                        }
                    }
                };
                conn_tx.send_replace(None);
                reason
            }
        };
        let delay = if immediate_retry {
            Duration::from_millis(200)
        } else {
            let secs = 1u64 << attempt.min(6);
            Duration::from_secs(secs).min(cfg.max_backoff)
        };
        attempt = attempt.saturating_add(1);
        let _ = up.send(SessionUpdate::Disconnected { error, fatal: None, retry_in: Some(delay) }).await;
        tokio::select! {
            _ = tokio::time::sleep(delay) => {}
            _ = retry.notified() => {}
            _ = stop.changed() => return,
        }
    }
}
