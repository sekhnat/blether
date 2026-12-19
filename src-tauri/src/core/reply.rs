//! Commands whose answer WeeChat prints in a buffer (`/filter list`, `/help`, `/mode`,
//! NickServ's replies): run one at a time per buffer, so that two answers never mix, and read
//! back when the relay says lines came, not on a timer.

use tokio::sync::broadcast::{self, error::RecvError};
use weechat_api::Line;

use super::*;

/// How long a wait for buffer events lasts before the buffer is read anyway: should an event
/// be missed (a buffer the relay sends no lines of), the answer is still found.
const FALLBACK: Duration = Duration::from_millis(500);
/// The most lines of an answer read back: enough for long ones (`/help` of a command), and
/// for what else prints in the buffer meanwhile.
const ANSWER_MAX: i32 = 1000;

pub(super) struct Replies {
    /// Buffers that got lines, or opened or closed, as the events come.
    changed: broadcast::Sender<BufferId>,
    /// One per buffer full name: held from a command to the end of its answer.
    locks: Mutex<HashMap<String, Arc<AsyncMutex<()>>>>,
}

impl Replies {
    pub(super) fn new() -> Replies {
        Replies { changed: broadcast::channel(256).0, locks: Mutex::new(HashMap::new()) }
    }

    /// Tell those waiting what the relay's events changed.
    pub(super) fn events(&self, events: &[Event]) {
        if self.changed.receiver_count() == 0 {
            return;
        }
        for ev in events {
            let id = match ev {
                Event::LineAdded { buffer_id, .. } | Event::LineDataChanged { buffer_id, .. } | Event::BufferClosed { buffer_id } => *buffer_id,
                Event::BufferOpened(b) => b.id,
                _ => continue,
            };
            let _ = self.changed.send(id);
        }
    }

    fn lock(&self, buffer: &str) -> Arc<AsyncMutex<()>> {
        self.locks.lock().entry(buffer.to_owned()).or_default().clone()
    }
}

/// Buffer events from when it was made ([`Core::buffer_events`]).
pub(super) struct BufferEvents(broadcast::Receiver<BufferId>);

impl BufferEvents {
    /// Wait until a buffer `wanted` says yes to changes, [`FALLBACK`] passes, or `until`.
    pub(super) async fn wait(&mut self, wanted: impl Fn(BufferId) -> bool, until: Instant) {
        let stop = until.min(Instant::now() + FALLBACK);
        let _ = tokio::time::timeout_at(tokio::time::Instant::from_std(stop), async {
            loop {
                match self.0.recv().await {
                    Ok(id) if wanted(id) => return,
                    Ok(_) => {}
                    // Too many to keep up with: read the buffer now.
                    Err(RecvError::Lagged(_)) => return,
                    Err(RecvError::Closed) => std::future::pending::<()>().await,
                }
            }
        })
        .await;
    }
}

/// The messages of lines.
pub(super) fn messages(lines: &[Line]) -> Vec<String> {
    lines.iter().map(|l| l.message.clone()).collect()
}

impl Core {
    /// Buffer events from now on: made before a command is sent, none of its answer is missed.
    pub(super) fn buffer_events(&self) -> BufferEvents {
        BufferEvents(self.replies.changed.subscribe())
    }

    /// Held while a command runs in `buffer` (full name) and its answer is read.
    pub(super) async fn reply_turn(&self, buffer: &str) -> tokio::sync::OwnedMutexGuard<()> {
        self.replies.lock(buffer).lock_owned().await
    }

    /// Run `cmd` in `buffer` and return the lines it adds there (colours stripped) once `done`
    /// says WeeChat's answer is all there, or an error after `wait`. One command at a time per
    /// buffer. The lines stay in the buffer, as when typed.
    pub(super) async fn run_for_reply(&self, buffer: &str, cmd: &str, wait: Duration, done: impl Fn(&[Line]) -> bool) -> Result<Vec<Line>, String> {
        let _turn = self.reply_turn(buffer).await;
        let conn = self.connection().await?;
        let id = self.state().model.find_by_name(buffer).ok_or_else(|| format!("WeeChat has no buffer {buffer}"))?;
        let mut events = self.buffer_events();
        let last = conn.lines(id, -1, Colors::Strip).await.map_err(|e| e.to_string())?.last().map_or(-1, |l| l.id);
        conn.input(id, cmd).await.map_err(|e| e.to_string())?;
        let deadline = Instant::now() + wait;
        loop {
            events.wait(|b| b == id, deadline).await;
            let lines = conn.lines(id, -ANSWER_MAX, Colors::Strip).await.map_err(|e| e.to_string())?;
            let new: Vec<Line> = lines.into_iter().filter(|l| l.id > last).collect();
            if done(&new) {
                return Ok(new);
            }
            if Instant::now() >= deadline {
                return Err(format!("WeeChat did not answer {cmd}"));
            }
        }
    }
}
