//! Authenticated WebSocket connection to `/api`.
//!
//! Requests are JSON objects `{request, body, request_id}`; several requests can be sent
//! in one frame as a JSON array and the relay executes them in order (used for the
//! race-free initial sync). Responses are matched by `request_id`, which this client
//! always sets (the relay echoes `null` otherwise). Frames with `code == 0` are events.

use parking_lot::Mutex;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde::de::DeserializeOwned;
use serde_json::value::RawValue;
use serde_json::{Value, json};
use tokio::sync::{mpsc, oneshot};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::tungstenite::{self, Message};

use crate::auth::{AuthParams, Credentials};
use crate::error::{Error, Result};
use crate::event::{Event, RawFrame};
use crate::transport::Endpoint;
use crate::types::*;

const REQUEST_TIMEOUT: Duration = Duration::from_secs(60);
/// Connecting, TLS, a proxy and the WebSocket handshake together: a relay (or a network)
/// that accepts the connection and then says nothing is given up on.
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);
/// A frame not taken by the network in this long (a peer that stopped reading): the
/// connection is closed.
const WRITE_TIMEOUT: Duration = Duration::from_secs(30);
/// How long closing waits for the close frame to go out.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(5);

/// A request to send over the WebSocket.
#[derive(Debug, Clone)]
pub struct Request {
    pub method: &'static str,
    pub path: String,
    pub body: Option<Value>,
}

impl Request {
    pub fn get(path: impl Into<String>) -> Self {
        Self { method: "GET", path: path.into(), body: None }
    }
    pub fn post(path: impl Into<String>, body: Value) -> Self {
        Self { method: "POST", path: path.into(), body: Some(body) }
    }
    fn line(&self) -> String {
        format!("{} {}", self.method, self.path)
    }
}

/// What the connection pushes to its owner.
#[derive(Debug)]
pub enum Incoming {
    Event(Event),
    /// The socket closed; no more frames will arrive. Carries a reason when known.
    Closed(Option<String>),
}

type Pending = Arc<Mutex<HashMap<String, oneshot::Sender<RawFrame>>>>;

/// Removes its requests from [`Pending`] when dropped: answers nobody waits for any more.
struct Forget<'a> {
    pending: &'a Pending,
    ids: Vec<String>,
}

impl Drop for Forget<'_> {
    fn drop(&mut self) {
        if !self.ids.is_empty() {
            let mut pending = self.pending.lock();
            for id in &self.ids {
                pending.remove(id);
            }
        }
    }
}

/// Events read from WeeChat and not yet taken (by the session): past this many, the
/// connection has fallen too far behind and is closed, to be made again and synced, rather
/// than holding without limit what WeeChat sends (a netsplit in many big channels is tens of
/// thousands at once, taken in well within this when nothing holds the reader of them up).
pub const EVENTS_QUEUED: usize = 32_768;

/// Why a connection that fell behind its events was closed.
pub const FELL_BEHIND: &str = "Blether fell behind WeeChat's events";

/// Handle to a live connection. Cheap to clone; the socket closes when [`Connection::close`]
/// is called or every handle is dropped.
#[derive(Clone)]
pub struct Connection {
    out: mpsc::UnboundedSender<Message>,
    pending: Pending,
    next_id: Arc<AtomicU64>,
    /// Set when the socket can no longer be used: the server closed it or it broke (the
    /// reader ended), a write failed, or [`Connection::close`] was sent.
    closed: Arc<AtomicBool>,
}

impl Connection {
    /// Open and authenticate the WebSocket. `params` come from [`crate::http::handshake`].
    /// Frames going out are not bounded: each request waits for its answer, so there are
    /// never more than the requests being made at once.
    pub async fn connect(endpoint: &Endpoint, params: &AuthParams, creds: &Credentials) -> Result<(Connection, mpsc::Receiver<Incoming>)> {
        tokio::time::timeout(CONNECT_TIMEOUT, Self::connect_within(endpoint, params, creds)).await.map_err(|_| Error::Timeout)?
    }

    async fn connect_within(endpoint: &Endpoint, params: &AuthParams, creds: &Credentials) -> Result<(Connection, mpsc::Receiver<Incoming>)> {
        let stream = endpoint.connect().await?;
        let mut req = format!("ws://{}{}", endpoint.host_header(), endpoint.http_path("/api")).into_client_request()?;
        for (k, v) in creds.headers_blocking(params).await? {
            req.headers_mut().insert(k, HeaderValue::from_str(&v).map_err(|e| Error::Auth(e.to_string()))?);
        }
        let mut config = WebSocketConfig::default();
        config.max_message_size = Some(crate::http::MAX_RESPONSE_BYTES);
        config.max_frame_size = Some(crate::http::MAX_RESPONSE_BYTES);
        let (ws, _resp) = match tokio_tungstenite::client_async_with_config(req, stream, Some(config)).await {
            Ok(ok) => ok,
            Err(tungstenite::Error::Http(resp)) => {
                let status = resp.status().as_u16();
                let text = resp
                    .body()
                    .as_deref()
                    .and_then(|b| serde_json::from_slice::<Value>(b).ok())
                    .and_then(|v| v.get("error").and_then(Value::as_str).map(str::to_owned))
                    .unwrap_or_else(|| format!("HTTP {status}"));
                return Err(match (status, text.as_str()) {
                    (401, "Missing TOTP") => Error::TotpRequired,
                    (401, "Invalid TOTP") => Error::TotpInvalid,
                    (401, _) => Error::Auth(text),
                    _ => Error::Http(text),
                });
            }
            Err(e) => return Err(e.into()),
        };

        let (mut sink, mut source) = ws.split();
        let (out_tx, mut out_rx) = mpsc::unbounded_channel::<Message>();
        let (in_tx, in_rx) = mpsc::channel::<Incoming>(EVENTS_QUEUED);
        let pending: Pending = Arc::default();
        let closed = Arc::new(AtomicBool::new(false));

        // Dropped when the writer ends (the close frame sent, or a write failed): the reader
        // then stops too, which drops the socket. WeeChat does not answer a close frame, so
        // waiting for its own would only keep the client counted against
        // `relay.network.max_clients`, and a reader left running keeps the socket open for good.
        let (writer_done_tx, mut writer_done) = oneshot::channel::<()>();
        let writer_closed = closed.clone();
        tokio::spawn(async move {
            let _done = writer_done_tx;
            while let Some(msg) = out_rx.recv().await {
                let is_close = matches!(msg, Message::Close(_));
                let limit = if is_close { CLOSE_TIMEOUT } else { WRITE_TIMEOUT };
                if !matches!(tokio::time::timeout(limit, sink.send(msg)).await, Ok(Ok(()))) || is_close {
                    break;
                }
            }
            writer_closed.store(true, Ordering::SeqCst);
            let _ = tokio::time::timeout(CLOSE_TIMEOUT, sink.close()).await;
        });

        let reader_pending = pending.clone();
        // Weak, so that the writer ends (and closes the socket) once every handle is dropped.
        let reader_out = out_tx.downgrade();
        let reader_closed = closed.clone();
        tokio::spawn(async move {
            let reason = loop {
                let next = tokio::select! {
                    next = source.next() => next,
                    _ = &mut writer_done => break None,
                };
                let msg = match next {
                    None => break None,
                    Some(Err(e)) => break Some(e.to_string()),
                    Some(Ok(m)) => m,
                };
                let kept_up = match msg {
                    Message::Text(t) => dispatch(&t, &reader_pending, &in_tx),
                    Message::Binary(b) => match std::str::from_utf8(&b) {
                        Ok(s) => dispatch(s, &reader_pending, &in_tx),
                        Err(_) => continue,
                    },
                    Message::Ping(p) => {
                        if let Some(out) = reader_out.upgrade() {
                            let _ = out.send(Message::Pong(p));
                        }
                        continue;
                    }
                    Message::Close(frame) => break frame.map(|f| f.reason.to_string()).filter(|r| !r.is_empty()),
                    _ => continue,
                };
                if !kept_up {
                    if let Some(out) = reader_out.upgrade() {
                        let _ = out.send(Message::Close(None));
                    }
                    break Some(FELL_BEHIND.to_owned());
                }
            };
            reader_closed.store(true, Ordering::SeqCst);
            // Fail all outstanding requests.
            reader_pending.lock().clear();
            // Waited for: the session takes the events before it, and then this.
            let _ = in_tx.send(Incoming::Closed(reason)).await;
        });

        Ok((Connection { out: out_tx, pending, next_id: Arc::new(AtomicU64::new(1)), closed }, in_rx))
    }

    /// Send several requests in one frame (executed in order by the relay) and wait for
    /// every response. Error responses are returned as frames, not as `Err`.
    pub async fn batch(&self, requests: &[Request]) -> Result<Vec<RawFrame>> {
        if self.is_closed() {
            return Err(Error::Closed);
        }
        if requests.is_empty() {
            return Ok(Vec::new());
        }
        // Whatever ends the wait (an answer missing, a timeout, the caller giving up and
        // dropping this future), no request of it stays waiting for its answer.
        let mut forget = Forget { pending: &self.pending, ids: Vec::with_capacity(requests.len()) };
        let mut receivers = Vec::with_capacity(requests.len());
        let mut payload = Vec::with_capacity(requests.len());
        for r in requests {
            let id = format!("r{}", self.next_id.fetch_add(1, Ordering::Relaxed));
            let (tx, rx) = oneshot::channel();
            self.pending.lock().insert(id.clone(), tx);
            let mut obj = json!({ "request": r.line(), "request_id": id });
            if let Some(b) = &r.body {
                obj["body"] = b.clone();
            }
            payload.push(obj);
            forget.ids.push(id.clone());
            receivers.push((id, rx));
        }
        let frame = if payload.len() == 1 { payload.pop().unwrap() } else { Value::Array(payload) };
        let sent = self.out.send(Message::Text(frame.to_string().into()));
        // Closed meanwhile: the reader may have failed the pending requests before these were added.
        if sent.is_err() || self.is_closed() {
            return Err(Error::Closed);
        }

        // One deadline for the whole batch, not one per response.
        let deadline = tokio::time::Instant::now() + REQUEST_TIMEOUT;
        let mut frames = Vec::with_capacity(receivers.len());
        for (_, rx) in receivers {
            match tokio::time::timeout_at(deadline, rx).await {
                Ok(Ok(f)) => frames.push(f),
                Ok(Err(_)) => return Err(Error::Closed),
                Err(_) => return Err(Error::Timeout),
            }
        }
        // All answered: nothing left to forget.
        forget.ids.clear();
        Ok(frames)
    }

    /// Requests waiting for an answer (tests).
    #[doc(hidden)]
    pub fn waiting(&self) -> usize {
        self.pending.lock().len()
    }

    /// Send one request; error codes (≥ 400) become [`Error::Request`].
    pub async fn request(&self, request: Request) -> Result<RawFrame> {
        let frame = self.batch(std::slice::from_ref(&request)).await?.pop().ok_or(Error::Closed)?;
        check(frame)
    }

    async fn request_json<T: DeserializeOwned>(&self, request: Request) -> Result<T> {
        Ok(self.request(request).await?.body()?)
    }

    pub async fn version(&self) -> Result<Version> {
        self.request_json(Request::get("/api/version")).await
    }

    /// All buffers. `lines`: negative = last N lines, 0 = none, positive = first N. Free
    /// buffers get the same count (WeeChat would send them all their lines).
    pub async fn buffers(&self, lines: i32, nicks: bool, colors: Colors) -> Result<Vec<Buffer>> {
        self.request_json(Request::get(buffers_path(lines, nicks, colors))).await
    }

    pub async fn buffer(&self, id: BufferId, lines: i32, nicks: bool, colors: Colors) -> Result<Buffer> {
        self.request_json(Request::get(format!("/api/buffers/{id}?lines={lines}&lines_free={lines}&nicks={nicks}&colors={}", colors.as_str()))).await
    }

    /// Every line WeeChat holds for a buffer (no `lines` parameter), for searching.
    pub async fn all_lines(&self, id: BufferId, colors: Colors) -> Result<Vec<Line>> {
        self.request_json(Request::get(format!("/api/buffers/{id}/lines?colors={}", colors.as_str()))).await
    }

    /// Lines of a buffer (`count` negative = last N lines).
    pub async fn lines(&self, id: BufferId, count: i32, colors: Colors) -> Result<Vec<Line>> {
        self.request_json(Request::get(format!("/api/buffers/{id}/lines?lines={count}&colors={}", colors.as_str()))).await
    }

    pub async fn nicks(&self, id: BufferId, colors: Colors) -> Result<NickGroup> {
        self.request_json(Request::get(format!("/api/buffers/{id}/nicks?colors={}", colors.as_str()))).await
    }

    pub async fn hotlist(&self) -> Result<Vec<HotlistEntry>> {
        self.request_json(Request::get("/api/hotlist")).await
    }

    pub async fn scripts(&self) -> Result<Vec<Script>> {
        self.request_json(Request::get("/api/scripts")).await
    }

    /// Execute a command or send text on a buffer (`POST /api/input`).
    ///
    /// The relay answers 204 *before* running the command: WeeChat schedules it on the
    /// next main-loop iteration (`delay` option of `command_options`). Observe the effect
    /// through events, or poll, rather than assuming it is done when this returns.
    /// Note: when both are given the relay prefers `buffer_name` over `buffer_id`.
    pub async fn input(&self, buffer_id: BufferId, command: &str) -> Result<()> {
        self.request(Request::post("/api/input", json!({ "buffer_id": buffer_id, "command": command }))).await?;
        Ok(())
    }

    /// Same as [`Connection::input`], addressing the buffer by full name.
    pub async fn input_by_name(&self, buffer_name: &str, command: &str) -> Result<()> {
        self.request(Request::post("/api/input", json!({ "buffer_name": buffer_name, "command": command }))).await?;
        Ok(())
    }

    /// Completion of `command` at character `position` (`None` = end of string).
    pub async fn completion(&self, buffer_id: BufferId, command: &str, position: Option<usize>) -> Result<Completion> {
        let mut body = json!({ "buffer_id": buffer_id, "command": command });
        if let Some(p) = position {
            body["position"] = json!(p);
        }
        self.request_json(Request::post("/api/completion", body)).await
    }

    /// Round-trip ping; returns the latency.
    pub async fn ping(&self) -> Result<Duration> {
        let start = std::time::Instant::now();
        self.request(Request::post("/api/ping", json!({ "data": "rtt" }))).await?;
        Ok(start.elapsed())
    }

    /// Fetch every buffer with its last `lines` lines and its nicklist, and start receiving
    /// events. Same as [`Connection::sync`] with every buffer eager, without the hotlist.
    pub async fn initial_sync(&self, lines: i32, colors: Colors) -> Result<Vec<Buffer>> {
        Ok(self.sync(lines, colors, None).await?.0)
    }

    /// Start receiving events and fetch the buffer list and the hotlist, then the last
    /// `lines` lines and the nicklist of the buffers `eager` selects (every buffer when
    /// `None`). The others are returned without lines (`lines == None`); fetch them later with
    /// [`Connection::buffer`].
    ///
    /// The buffer list (without lines or nicks), the subscription and the hotlist go in a
    /// single frame, so that no buffer is opened unseen between them. Lines and nicks are then
    /// fetched per buffer, [`SYNC_FETCHES`] at a time: WeeChat 4.10.5 disconnects a client
    /// that has more than 8 MiB queued when another message is added, which a single reply
    /// with every buffer's lines can exceed. Events received meanwhile may repeat what a
    /// fetched buffer already contains; applying them is idempotent except for new lines,
    /// which the model skips by id.
    pub async fn sync(&self, lines: i32, colors: Colors, eager: Option<&Eager>) -> Result<(Vec<Buffer>, Vec<HotlistEntry>)> {
        let frames = self
            .batch(&[
                Request::get(buffers_path(0, false, colors)),
                Request::post("/api/sync", json!({ "sync": true, "nicks": true, "input": true, "colors": colors.as_str() })),
                Request::get("/api/hotlist"),
            ])
            .await?;
        let mut it = frames.into_iter();
        let list = check(it.next().ok_or(Error::Closed)?)?;
        check(it.next().ok_or(Error::Closed)?)?;
        let hotlist = check(it.next().ok_or(Error::Closed)?)?;
        let list: Vec<Buffer> = list.body()?;
        let hotlist: Vec<HotlistEntry> = hotlist.body()?;

        let wanted = match eager {
            None => vec![true; list.len()],
            Some(e) => e.select(&list, &hotlist),
        };
        let fetched = self.fetch_eager(&list, &wanted, lines, colors).await;
        Ok((merge_fetched(list, &wanted, fetched)?, hotlist))
    }

    /// The buffers of `list` that `wanted` selects, with their last `lines` lines and their
    /// nicklist, [`SYNC_FETCHES`] at a time; one result per selected buffer, in order.
    async fn fetch_eager(&self, list: &[Buffer], wanted: &[bool], lines: i32, colors: Colors) -> Vec<Result<Buffer>> {
        let requests: Vec<_> = list.iter().zip(wanted).filter(|(_, w)| **w).map(|(b, _)| self.buffer(b.id, lines, true, colors)).collect();
        futures_util::stream::iter(requests).buffered(SYNC_FETCHES).collect().await
    }

    /// Close the socket gracefully.
    pub fn close(&self) {
        let _ = self.out.send(Message::Close(None));
    }

    /// The socket is closed or broken: requests fail with [`Error::Closed`] from now on.
    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::SeqCst) || self.out.is_closed()
    }
}

/// The listed buffers, each replaced by its fetch when it was `wanted`. One closed since it
/// was listed (the relay refused its fetch) is kept without lines: its `BufferClosed` event
/// follows. So is one whose fetch this client cannot decode: one buffer must not fail the
/// sync, which would fail again on every reconnect.
fn merge_fetched(list: Vec<Buffer>, wanted: &[bool], fetched: Vec<Result<Buffer>>) -> Result<Vec<Buffer>> {
    let mut fetched = fetched.into_iter();
    let mut buffers = Vec::with_capacity(list.len());
    for (mut listed, &want) in list.into_iter().zip(wanted) {
        if !want {
            listed.lines = None;
            listed.nicklist_root = None;
            buffers.push(listed);
            continue;
        }
        match fetched.next().expect("one fetch per eager buffer") {
            Ok(full) => buffers.push(full),
            Err(Error::Request { .. }) => {
                listed.lines = Some(Vec::new());
                buffers.push(listed);
            }
            Err(Error::Json(e)) => {
                tracing::warn!("buffer {}: cannot decode its lines: {e}", listed.name);
                listed.lines = Some(Vec::new());
                buffers.push(listed);
            }
            Err(e) => return Err(e),
        }
    }
    Ok(buffers)
}

/// Buffers fetched at once during [`Connection::sync`].
pub const SYNC_FETCHES: usize = 8;

/// Which buffers [`Connection::sync`] fetches lines for at once; the others wait until
/// they are needed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Eager {
    /// The first buffers by number.
    pub first: usize,
    /// Buffers by full name (pinned ones, the buffer to reopen).
    pub names: Vec<String>,
    /// Buffers by full name fetched when the hotlist has any message for them, not only
    /// private ones or highlights (those that alert on every message).
    pub on_message: Vec<String>,
}

impl Eager {
    /// For each listed buffer, whether to fetch its lines now: the first [`Eager::first`] by
    /// number, those named, those with private messages or highlights in the hotlist (so
    /// mentions made while away are seen at once), and those of [`Eager::on_message`] with
    /// messages in it.
    pub fn select(&self, list: &[Buffer], hotlist: &[HotlistEntry]) -> Vec<bool> {
        let mut by_number: Vec<usize> = (0..list.len()).collect();
        by_number.sort_by_key(|&i| list[i].number);
        let mut wanted = vec![false; list.len()];
        for &i in by_number.iter().take(self.first) {
            wanted[i] = true;
        }
        for (i, b) in list.iter().enumerate() {
            let hot = hotlist.iter().find(|h| h.buffer_id == b.id).map_or([0; 4], |h| h.count);
            let on_message = self.on_message.contains(&b.name) && hot[1] > 0;
            if self.names.contains(&b.name) || hot[2] > 0 || hot[3] > 0 || on_message {
                wanted[i] = true;
            }
        }
        wanted
    }
}

fn buffers_path(lines: i32, nicks: bool, colors: Colors) -> String {
    format!("/api/buffers?lines={lines}&lines_free={lines}&nicks={nicks}&colors={}", colors.as_str())
}

fn check(frame: RawFrame) -> Result<RawFrame> {
    if frame.code >= 400 {
        let error = frame.body_value().get("error").and_then(Value::as_str).map(str::to_owned);
        return Err(Error::Request { code: frame.code, message: frame.message, request: frame.request.unwrap_or_default(), error });
    }
    Ok(frame)
}

/// The frames of a WebSocket message: one, or an array of them (the answer to a batch).
/// Public for the benchmarks.
#[doc(hidden)]
pub fn decode(text: &str) -> Vec<RawFrame> {
    // Each frame of an array read on its own: one of an unexpected shape leaves the others.
    // Borrowed from the text, not copied or made into a JSON tree.
    let frames: Vec<&RawValue> = if text.trim_start().starts_with('[') {
        match serde_json::from_str(text) {
            Ok(frames) => frames,
            Err(e) => {
                tracing::warn!("invalid JSON frame from relay: {e}");
                return Vec::new();
            }
        }
    } else {
        match serde_json::from_str(text) {
            Ok(frame) => vec![frame],
            Err(e) => {
                tracing::warn!("invalid JSON frame from relay: {e}");
                return Vec::new();
            }
        }
    };
    frames
        .into_iter()
        .filter_map(|raw| match serde_json::from_str(raw.get()) {
            Ok(f) => Some(f),
            Err(e) => {
                tracing::warn!("unexpected frame shape: {e}");
                None
            }
        })
        .collect()
}

/// Hand a message's frames on: events to the session, answers to who asked. False when the
/// events queued are at their bound ([`EVENTS_QUEUED`]).
fn dispatch(text: &str, pending: &Pending, events: &mpsc::Sender<Incoming>) -> bool {
    for frame in decode(text) {
        if frame.is_event() {
            match Event::from_frame(frame) {
                Ok(ev) => {
                    if let Err(mpsc::error::TrySendError::Full(_)) = events.try_send(Incoming::Event(ev)) {
                        tracing::warn!("{FELL_BEHIND} ({EVENTS_QUEUED} waiting): reconnecting");
                        return false;
                    }
                }
                Err(e) => tracing::warn!("cannot decode event: {e}"),
            }
        } else if let Some(id) = frame.request_id.clone() {
            if let Some(tx) = pending.lock().remove(&id) {
                let _ = tx.send(frame);
            }
        } else {
            tracing::debug!("uncorrelated response: {} {}", frame.code, frame.message);
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::HashAlgo;

    fn plain() -> AuthParams {
        AuthParams { algo: HashAlgo::Plain, iterations: 0, totp_required: false }
    }

    /// A relay that takes the connection and then says nothing is given up on.
    #[tokio::test(start_paused = true)]
    async fn a_relay_that_never_answers_the_handshake_is_given_up() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            let mut held = Vec::new();
            while let Ok((s, _)) = listener.accept().await {
                held.push(s);
            }
        });
        let started = tokio::time::Instant::now();
        let r = Connection::connect(&Endpoint::tcp("127.0.0.1", port, None), &plain(), &Credentials::new("pw")).await;
        assert!(matches!(r, Err(Error::Timeout)), "{:?}", r.err());
        assert!(started.elapsed() >= CONNECT_TIMEOUT);
    }

    /// A WebSocket relay that never answers a request.
    async fn silent_relay() -> Endpoint {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            while let Ok((s, _)) = listener.accept().await {
                tokio::spawn(async move {
                    let Ok(mut ws) = tokio_tungstenite::accept_async(s).await else { return };
                    while let Some(Ok(_)) = ws.next().await {}
                });
            }
        });
        Endpoint::tcp("127.0.0.1", port, None)
    }

    /// A batch its caller stopped waiting for leaves no request waiting behind it; an empty
    /// one is answered at once.
    #[tokio::test]
    async fn a_batch_given_up_forgets_its_requests() {
        let (conn, _rx) = Connection::connect(&silent_relay().await, &plain(), &Credentials::new("pw")).await.unwrap();
        assert!(conn.batch(&[]).await.unwrap().is_empty());
        let requests = [Request::get("/api/version"), Request::get("/api/buffers")];
        let asked = conn.batch(&requests);
        assert!(tokio::time::timeout(Duration::from_millis(200), asked).await.is_err());
        assert_eq!(conn.waiting(), 0);
        conn.close();
    }

    #[test]
    fn events_past_the_bound_tell_the_reader_to_stop() {
        let (tx, mut rx) = mpsc::channel(2);
        let pending = Pending::default();
        let ev = r#"{"code":0,"message":"","event_name":"upgrade","body":null}"#;
        assert!(dispatch(&format!("[{ev},{ev}]"), &pending, &tx));
        assert!(!dispatch(ev, &pending, &tx), "a third waiting is past the bound");
        // Taken: room again.
        assert!(matches!(rx.try_recv(), Ok(Incoming::Event(Event::Upgrade))));
        assert!(dispatch(ev, &pending, &tx));
        // Answers are not queued: they go to who asked, whatever is waiting.
        let (answer_tx, mut answer) = oneshot::channel();
        pending.lock().insert("9".into(), answer_tx);
        assert!(dispatch(r#"{"code":200,"message":"OK","request_id":"9"}"#, &pending, &tx));
        assert_eq!(answer.try_recv().unwrap().code, 200);
    }

    #[test]
    fn frames_are_read_one_by_one_their_bodies_when_asked() {
        // One frame, with and without a body.
        let one = decode(r#"{"code":200,"message":"OK","request_id":"1","body":{"weechat_version":"4.5"}}"#);
        assert_eq!(one.len(), 1);
        assert_eq!(one[0].body_value()["weechat_version"], "4.5");
        let empty = decode(r#" {"code":204,"message":"No Content","request_id":"2"}"#);
        assert_eq!(empty[0].body_value(), Value::Null);
        assert_eq!(empty[0].body::<Option<i32>>().unwrap(), None);
        // An array (a batch's answer): one of an unexpected shape leaves the others.
        let batch = decode(
            r#" [{"code":200,"message":"OK","request_id":"3","body":[1,2]}, {"code":"x"}, {"code":200,"message":"OK","request_id":"4","body":null}]"#,
        );
        assert_eq!(batch.iter().map(|f| f.request_id.as_deref()).collect::<Vec<_>>(), [Some("3"), Some("4")]);
        assert_eq!(batch[0].body::<Vec<i32>>().unwrap(), [1, 2]);
        // Not JSON: nothing, and no panic.
        assert!(decode("[{").is_empty());
        assert!(decode("").is_empty());
        // An error's message is read from its body.
        let err = check(decode(r#"{"code":404,"message":"Not Found","request":"GET /api/x","body":{"error":"no such buffer"}}"#).pop().unwrap());
        assert!(matches!(err, Err(Error::Request { code: 404, error: Some(e), .. }) if e == "no such buffer"));
    }

    fn buffer(id: BufferId, number: i32, name: &str) -> Buffer {
        Buffer { id, number, name: name.into(), ..Default::default() }
    }

    #[test]
    fn eager_takes_the_first_by_number_the_named_and_those_with_mentions() {
        let list = vec![buffer(1, 4, "d"), buffer(2, 1, "a"), buffer(3, 3, "c"), buffer(4, 2, "b"), buffer(5, 5, "e"), buffer(6, 6, "f")];
        let hot = |id, count| HotlistEntry { buffer_id: id, count, ..Default::default() };
        let hotlist = vec![hot(5, [3, 9, 0, 0]), hot(6, [0, 0, 1, 0]), hot(1, [0, 0, 0, 0])];
        let eager = Eager { first: 2, names: vec!["c".into()], on_message: vec!["d".into()] };
        // a (1) and b (2) by number, c by name, f for its private message; e only has messages,
        // and d, which would alert on them, has none.
        assert_eq!(eager.select(&list, &hotlist), vec![false, true, true, true, false, true]);
        let hotlist = vec![hot(1, [0, 0, 0, 2])];
        assert_eq!(Eager::default().select(&list, &hotlist), vec![true, false, false, false, false, false]);
        // Messages in a buffer that alerts on each: fetched.
        let hotlist = vec![hot(5, [3, 9, 0, 0])];
        let eager = Eager { on_message: vec!["e".into()], ..Eager::default() };
        assert_eq!(eager.select(&list, &hotlist), vec![false, false, false, false, true, false]);
    }
}
