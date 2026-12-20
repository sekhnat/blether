//! Blether's local history (spec ergonomics-and-history G19): every line seen, per profile
//! and buffer (by full name, which survives WeeChat restarts), in one SQLite file.
//!
//! - One writing connection, owned by a dedicated thread (SQLite is not async). Writes are
//!   queued and committed in batches ([`BATCH_LINES`] lines or [`BATCH_DELAY`]). Lines are
//!   read through a second, read-only connection, which sees what is committed;
//!   [`Store::buffers`] commits what is queued first.
//! - Lines are kept as WeeChat sent them ([`Line`], colour codes included), keyed by
//!   `(profile, buffer, date, line id)`: line ids restart with WeeChat, the date makes the key
//!   unique. Writing a line again replaces it (a line WeeChat changed).
//! - The file is created with mode 0600 in a 0700 directory; SQLite gives its `-wal` and
//!   `-shm` files the same mode.

use std::fs::{DirBuilder, OpenOptions};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};
use std::sync::mpsc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use weechat_api::{Buffer, Line};

/// Queued lines that trigger a commit.
pub const BATCH_LINES: usize = 200;
/// Longest time a queued line waits for its commit.
pub const BATCH_DELAY: Duration = Duration::from_secs(2);
/// How long a write waits for another writer (a second Blether, a backup tool) to let go of
/// the file before its commit fails.
const BUSY_TIMEOUT: Duration = if cfg!(test) { Duration::from_millis(200) } else { Duration::from_secs(5) };
/// Commits tried for the same queued writes before they are dropped: they are kept through a
/// busy file or a full disk, but not for ever.
const COMMIT_TRIES: u32 = 5;
/// Queued lines past which writes that cannot be committed are dropped, whatever the tries.
const MAX_QUEUED_LINES: usize = 50_000;

const SCHEMA_VERSION: i32 = 2;
const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS lines (
    profile TEXT NOT NULL,
    buffer TEXT NOT NULL,
    date_us INTEGER NOT NULL,
    line_id INTEGER NOT NULL,
    date_printed_us INTEGER NOT NULL,
    y INTEGER NOT NULL,
    displayed INTEGER NOT NULL,
    highlight INTEGER NOT NULL,
    notify_level INTEGER NOT NULL,
    prefix TEXT NOT NULL,
    message TEXT NOT NULL,
    tags TEXT NOT NULL,
    PRIMARY KEY (profile, buffer, date_us, line_id)
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS buffers (
    profile TEXT NOT NULL,
    name TEXT NOT NULL,
    meta TEXT NOT NULL,
    seen_ms INTEGER NOT NULL,
    PRIMARY KEY (profile, name)
) WITHOUT ROWID;
";

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("history file: {0}")]
    Io(#[from] std::io::Error),
    #[error("history database: {0}")]
    Sql(#[from] rusqlite::Error),
    #[error("history database is closed")]
    Closed,
    #[error("history file was written by a newer version of Blether (version {0})")]
    Newer(i32),
    #[error("history file could not be cleaned up from an older version; it is not read until it is")]
    NotCleaned,
}

/// Where a page of older lines ends ([`Store::before`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Before {
    /// Older than a stored line, by its date and id: lines sharing a date are told apart by
    /// id, so pages neither skip nor repeat one.
    Line(DateTime<Utc>, i64),
    /// Older than a line shown from WeeChat, whose date is known to the millisecond: within
    /// that millisecond, older lines are those of a lower id.
    Shown { ms: i64, id: i64 },
    /// Older than every line.
    End,
}

impl Before {
    /// `(date_us < a OR (date_us < b AND line_id < id))`.
    fn bounds(self) -> (i64, i64, i64) {
        match self {
            Before::Line(date, id) => {
                let us = date.timestamp_micros();
                (us, us.saturating_add(1), id)
            }
            Before::Shown { ms, id } => {
                let us = ms.saturating_mul(1000);
                (us, us.saturating_add(1000), id)
            }
            Before::End => (i64::MAX, i64::MIN, 0),
        }
    }
}

/// A buffer known to the history, with the dates of its oldest and newest stored lines.
#[derive(Debug, Clone, PartialEq)]
pub struct StoredBuffer {
    /// As WeeChat last described it, without lines or nicklist.
    pub meta: Buffer,
    /// When a line of it was last stored (ms since the epoch).
    pub seen_ms: i64,
    pub oldest: Option<DateTime<Utc>>,
    pub newest: Option<DateTime<Utc>>,
}

type Job = Box<dyn FnOnce(&mut Connection) + Send>;

enum Op {
    Write(Write),
    Run(Job),
}

enum Write {
    Buffer { profile: String, meta: Box<Buffer>, seen_ms: i64 },
    Lines { profile: String, buffer: String, lines: Vec<Line> },
}

/// Handle to the history file. Cheap to share behind an `Arc`; dropping the last handle
/// commits what is queued and closes the file.
pub struct Store {
    tx: Option<mpsc::SyncSender<Op>>,
    thread: Option<JoinHandle<()>>,
    path: PathBuf,
    /// Writes let go because [`WRITES_QUEUED`] were waiting.
    dropped: AtomicU64,
    /// A second, read-only connection for the lines the page reads (WAL lets it read while
    /// the writer commits, trims or compacts): those reads no longer wait behind the writes.
    /// They see what is committed, not what is still queued ([`Store::buffers`] commits it).
    reader: std::sync::Mutex<Connection>,
    /// An older file's clean-up ([`forget_unkept_lines`]): [`CLEANING`] (reads wait behind it
    /// on the writer's thread, so that what it removes is never read), [`CLEAN`], or
    /// [`UNCLEAN`] when it failed (nothing is read; it is tried again at the next open).
    cleanup: Arc<AtomicU8>,
}

/// Writes waiting for the store's thread at most. It takes them as they come and commits
/// them in batches; they only pile up while it is held up (compacting the file at start
/// takes seconds on a phone). Past this, a write is let go: the lines are WeeChat's, and the
/// next sync writes them again.
pub const WRITES_QUEUED: usize = 8192;

const CLEANING: u8 = 0;
const CLEAN: u8 = 1;
const UNCLEAN: u8 = 2;

impl Store {
    /// Open (or create) the history file.
    pub fn open(path: &Path) -> Result<Store> {
        // A bare file name has the empty path as parent: the current directory, left as it is.
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
            // Made private if it was not (created by an older version, or by hand).
            std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
        }
        // Created private before SQLite opens it; SQLite then never widens it. One there
        // already is made private too, with its journal files.
        OpenOptions::new().write(true).create(true).truncate(false).mode(0o600).open(path)?;
        for suffix in ["", "-wal", "-shm"] {
            let mut file = path.as_os_str().to_owned();
            file.push(suffix);
            match std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                r => r?,
            }
        }
        let mut conn = Connection::open(path)?;
        conn.busy_timeout(BUSY_TIMEOUT)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        // Deleted lines (a purge, a profile removed) are overwritten, not left in free pages.
        conn.pragma_update(None, "secure_delete", true)?;
        let version: i32 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
        if version > SCHEMA_VERSION {
            return Err(Error::Newer(version));
        }
        if version < 1 {
            let tx = conn.transaction()?;
            tx.execute_batch(SCHEMA)?;
            tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
            tx.commit()?;
        }
        // Done by the store's thread before anything queued: compacting a large file takes
        // seconds on a phone, and the caller is starting the app.
        let forget = (1..2).contains(&version);
        let reader = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
        reader.busy_timeout(BUSY_TIMEOUT)?;
        let (tx, rx) = mpsc::sync_channel(WRITES_QUEUED);
        let cleanup = Arc::new(AtomicU8::new(if forget { CLEANING } else { CLEAN }));
        let done = cleanup.clone();
        let thread = std::thread::Builder::new().name("blether-store".into()).spawn(move || {
            if forget {
                let state = match forget_unkept_lines(&mut conn) {
                    Ok(()) => CLEAN,
                    Err(e) => {
                        tracing::error!("history: removing lines no longer kept failed ({e}); not read until it is done");
                        UNCLEAN
                    }
                };
                done.store(state, Ordering::SeqCst);
            }
            writer(conn, rx)
        })?;
        Ok(Store {
            tx: Some(tx),
            thread: Some(thread),
            path: path.to_owned(),
            dropped: AtomicU64::new(0),
            reader: std::sync::Mutex::new(reader),
            cleanup,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Queue a buffer's description (without its lines and nicklist) for writing; `seen_ms`
    /// is when it was seen. Never blocks.
    pub fn write_buffer(&self, profile: &str, meta: &Buffer, seen_ms: i64) {
        let mut meta = meta.clone();
        meta.lines = None;
        meta.nicklist_root = None;
        self.send(Write::Buffer { profile: profile.to_owned(), meta: Box::new(meta), seen_ms });
    }

    /// Queue lines of a buffer (by full name) for writing. Never blocks.
    pub fn write_lines(&self, profile: &str, buffer: &str, lines: &[Line]) {
        if !lines.is_empty() {
            self.send(Write::Lines { profile: profile.to_owned(), buffer: buffer.to_owned(), lines: lines.to_vec() });
        }
    }

    fn send(&self, w: Write) {
        if let Some(tx) = &self.tx
            && let Err(mpsc::TrySendError::Full(_)) = tx.try_send(Op::Write(w))
        {
            let n = self.dropped.fetch_add(1, Ordering::Relaxed) + 1;
            // The first, then ever fewer: 1, 2, 4, 8…
            if n.is_power_of_two() {
                tracing::warn!("history: {n} writes let go, {WRITES_QUEUED} waiting already");
            }
        }
    }

    /// Writes let go so far because too many were waiting.
    pub fn dropped(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed)
    }

    /// Run `f` on the writer thread after committing what is queued, and wait for it.
    fn run<T: Send + 'static>(&self, f: impl FnOnce(&mut Connection) -> rusqlite::Result<T> + Send + 'static) -> Result<T> {
        let (tx, rx) = mpsc::channel();
        let job: Job = Box::new(move |c| {
            let _ = tx.send(f(c));
        });
        self.tx.as_ref().ok_or(Error::Closed)?.send(Op::Run(job)).map_err(|_| Error::Closed)?;
        Ok(rx.recv().map_err(|_| Error::Closed)??)
    }

    /// Run `f` on the read-only connection, at once (not after what is queued); on the
    /// writer's thread while an older file is being cleaned up.
    fn read<T: Send + 'static>(&self, f: impl FnOnce(&Connection) -> rusqlite::Result<T> + Send + 'static) -> Result<T> {
        if self.cleanup.load(Ordering::SeqCst) == CLEANING {
            // Run after the clean-up, which then has ended one way or the other.
            let read = self.run(move |c| f(c));
            self.cleaned()?;
            return read;
        }
        self.cleaned()?;
        let reader = self.reader.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        Ok(f(&reader)?)
    }

    /// Nothing is read from a file whose clean-up failed: it may hold what is no longer kept.
    fn cleaned(&self) -> Result<()> {
        match self.cleanup.load(Ordering::SeqCst) {
            UNCLEAN => Err(Error::NotCleaned),
            _ => Ok(()),
        }
    }

    /// Commit everything queued.
    pub fn flush(&self) -> Result<()> {
        self.run(|_| Ok(()))
    }

    /// The buffers of a profile, by name. After what is queued, and committing it: it is read
    /// when connecting, for what the last connection kept (reads that follow it see that too).
    pub fn buffers(&self, profile: &str) -> Result<Vec<StoredBuffer>> {
        let profile = profile.to_owned();
        let buffers = self.run(move |c| {
            let mut st = c.prepare_cached(
                "SELECT b.meta, b.seen_ms,
                    (SELECT MIN(date_us) FROM lines l WHERE l.profile = b.profile AND l.buffer = b.name),
                    (SELECT MAX(date_us) FROM lines l WHERE l.profile = b.profile AND l.buffer = b.name)
                 FROM buffers b WHERE b.profile = ?1 ORDER BY b.name",
            )?;
            let rows = st.query_map(params![profile], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, Option<i64>>(2)?, r.get::<_, Option<i64>>(3)?))
            })?;
            let mut out = Vec::new();
            for row in rows {
                let (meta, seen_ms, oldest, newest) = row?;
                // A description this version cannot read is skipped, not fatal.
                let Ok(meta) = serde_json::from_str::<Buffer>(&meta) else { continue };
                out.push(StoredBuffer {
                    meta,
                    seen_ms,
                    oldest: oldest.and_then(DateTime::from_timestamp_micros),
                    newest: newest.and_then(DateTime::from_timestamp_micros),
                });
            }
            Ok(out)
        });
        self.cleaned()?;
        buffers
    }

    /// The newest `n` lines of a buffer, oldest first.
    pub fn tail(&self, profile: &str, buffer: &str, n: usize) -> Result<Vec<Line>> {
        let (profile, buffer) = (profile.to_owned(), buffer.to_owned());
        self.read(move |c| {
            let mut st = c.prepare_cached(&format!(
                "SELECT {COLUMNS} FROM lines WHERE profile = ?1 AND buffer = ?2 ORDER BY date_us DESC, line_id DESC LIMIT ?3"
            ))?;
            let mut lines = st.query_map(params![profile, buffer, n as i64], line_from_row)?.collect::<rusqlite::Result<Vec<_>>>()?;
            lines.reverse();
            Ok(lines)
        })
    }

    /// Up to `n` lines of a buffer older than `before`, oldest first, and whether there are
    /// even older ones. Read page by page, newest first, by giving the oldest line's date and
    /// id as the next `before` ([`Before::Line`]).
    pub fn before(&self, profile: &str, buffer: &str, before: Before, n: usize) -> Result<(Vec<Line>, bool)> {
        let (profile, buffer) = (profile.to_owned(), buffer.to_owned());
        let (a, b, id) = before.bounds();
        self.read(move |c| {
            let mut st = c.prepare_cached(&format!(
                "SELECT {COLUMNS} FROM lines WHERE profile = ?1 AND buffer = ?2 AND (date_us < ?3 OR (date_us < ?4 AND line_id < ?5))
                 ORDER BY date_us DESC, line_id DESC LIMIT ?6"
            ))?;
            let mut lines = st.query_map(params![profile, buffer, a, b, id, n as i64 + 1], line_from_row)?.collect::<rusqlite::Result<Vec<_>>>()?;
            let more = lines.len() > n;
            lines.truncate(n);
            lines.reverse();
            Ok((lines, more))
        })
    }

    /// Every stored line of a buffer, oldest first.
    pub fn all(&self, profile: &str, buffer: &str) -> Result<Vec<Line>> {
        let (profile, buffer) = (profile.to_owned(), buffer.to_owned());
        self.read(move |c| {
            let mut st = c.prepare_cached(&format!("SELECT {COLUMNS} FROM lines WHERE profile = ?1 AND buffer = ?2 ORDER BY date_us, line_id"))?;
            st.query_map(params![profile, buffer], line_from_row)?.collect()
        })
    }

    /// The date of the newest stored line of a buffer.
    pub fn newest(&self, profile: &str, buffer: &str) -> Result<Option<DateTime<Utc>>> {
        let (profile, buffer) = (profile.to_owned(), buffer.to_owned());
        self.read(move |c| {
            let us: Option<i64> = c
                .query_row("SELECT MAX(date_us) FROM lines WHERE profile = ?1 AND buffer = ?2", params![profile, buffer], |r| r.get(0))
                .optional()?
                .flatten();
            Ok(us.and_then(DateTime::from_timestamp_micros))
        })
    }

    /// Number of stored lines of a profile.
    pub fn count(&self, profile: &str) -> Result<i64> {
        let profile = profile.to_owned();
        self.read(move |c| c.query_row("SELECT COUNT(*) FROM lines WHERE profile = ?1", params![profile], |r| r.get(0)))
    }

    /// Delete lines older than `days` days (0 keeps everything). Returns how many went.
    pub fn purge(&self, days: u32, now: DateTime<Utc>) -> Result<usize> {
        if days == 0 {
            return Ok(0);
        }
        // So many days that nothing is that old.
        let Some(limit) = chrono::TimeDelta::try_days(days.into()).and_then(|d| now.checked_sub_signed(d)) else { return Ok(0) };
        let limit = limit.timestamp_micros();
        self.run(move |c| {
            let n = c.execute("DELETE FROM lines WHERE date_us < ?1", params![limit])?;
            // Buffers left without lines, unless seen lately (one just described has none yet).
            c.execute(
                "DELETE FROM buffers WHERE seen_ms < ?1
                 AND NOT EXISTS (SELECT 1 FROM lines l WHERE l.profile = buffers.profile AND l.buffer = buffers.name)",
                params![limit / 1000],
            )?;
            Ok(n)
        })
    }

    /// Delete everything stored for a profile, and give the space back.
    pub fn delete_profile(&self, profile: &str) -> Result<()> {
        let profile = profile.to_owned();
        self.run(move |c| {
            // Both or neither: buffers without lines, or lines without their buffer, are not
            // left behind by a failure half-way.
            let tx = c.transaction()?;
            tx.execute("DELETE FROM lines WHERE profile = ?1", params![profile])?;
            tx.execute("DELETE FROM buffers WHERE profile = ?1", params![profile])?;
            tx.commit()?;
            c.execute_batch("VACUUM; PRAGMA wal_checkpoint(TRUNCATE);")?;
            Ok(())
        })
    }
}

impl Drop for Store {
    fn drop(&mut self) {
        drop(self.tx.take());
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// Version 2: lines are no longer kept for free buffers (the /secure buffer showed decrypted
/// secrets in them) nor when tagged `no_log`. Remove those an older version wrote, overwriting
/// the freed pages and compacting the file so that nothing of them stays on disk.
fn forget_unkept_lines(conn: &mut Connection) -> rusqlite::Result<()> {
    let tx = conn.transaction()?;
    tx.execute(
        "DELETE FROM lines WHERE buffer = 'core.secured_data'
            OR tags LIKE '%\"no_log\"%'
            OR EXISTS (SELECT 1 FROM buffers b WHERE b.profile = lines.profile AND b.name = lines.buffer
                       AND json_extract(b.meta, '$.type') = 'free')",
        [],
    )?;
    tx.pragma_update(None, "user_version", 2)?;
    tx.commit()?;
    // Removed: what is left is compacting, which secure_delete makes less needed (the freed
    // pages are overwritten already). Its failure is not the lines' failure.
    if let Err(e) = conn.execute_batch("VACUUM; PRAGMA wal_checkpoint(TRUNCATE);") {
        tracing::warn!("history: compacting after removing lines no longer kept: {e}");
    }
    Ok(())
}

const COLUMNS: &str = "line_id, y, date_us, date_printed_us, displayed, highlight, notify_level, prefix, message, tags";

fn line_from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Line> {
    let date = |us: i64| DateTime::from_timestamp_micros(us).unwrap_or_default();
    Ok(Line {
        id: r.get(0)?,
        y: r.get(1)?,
        date: date(r.get(2)?),
        date_printed: date(r.get(3)?),
        displayed: r.get(4)?,
        highlight: r.get(5)?,
        notify_level: r.get(6)?,
        prefix: r.get(7)?,
        message: r.get(8)?,
        tags: serde_json::from_str(&r.get::<_, String>(9)?).unwrap_or_default(),
    })
}

/// The writer thread: queue writes, commit them in batches, run reads after a commit.
fn writer(mut conn: Connection, rx: mpsc::Receiver<Op>) {
    let mut queue = Queue::default();
    let mut since: Option<Instant> = None;
    loop {
        let op = match since {
            Some(t) => match rx.recv_timeout(BATCH_DELAY.saturating_sub(t.elapsed())) {
                Ok(op) => Some(op),
                Err(mpsc::RecvTimeoutError::Timeout) => None,
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            },
            None => match rx.recv() {
                Ok(op) => Some(op),
                Err(_) => break,
            },
        };
        match op {
            Some(Op::Write(w)) => {
                queue.push(w);
                since.get_or_insert_with(Instant::now);
                if queue.lines < BATCH_LINES {
                    continue;
                }
            }
            Some(Op::Run(job)) => {
                queue.commit(&mut conn);
                job(&mut conn);
            }
            None => {}
        }
        queue.commit(&mut conn);
        // What could not be committed is tried again after the delay.
        since = (!queue.writes.is_empty()).then(Instant::now);
    }
    queue.commit(&mut conn);
}

/// Writes not committed yet.
#[derive(Default)]
struct Queue {
    writes: Vec<Write>,
    /// Lines (and buffers) in `writes`.
    lines: usize,
    /// Commits of `writes` that failed.
    failed: u32,
}

impl Queue {
    fn push(&mut self, w: Write) {
        self.lines += match &w {
            Write::Lines { lines, .. } => lines.len(),
            Write::Buffer { .. } => 1,
        };
        self.writes.push(w);
    }

    /// Commit what is queued. On failure it stays queued for the next commit, unless it was
    /// tried [`COMMIT_TRIES`] times or grew past [`MAX_QUEUED_LINES`].
    fn commit(&mut self, conn: &mut Connection) {
        if self.writes.is_empty() {
            return;
        }
        match write_all(conn, &self.writes) {
            Ok(()) => {}
            Err(e) => {
                self.failed += 1;
                if self.failed < COMMIT_TRIES && self.lines <= MAX_QUEUED_LINES {
                    tracing::warn!("history: writing failed ({e}); trying again");
                    return;
                }
                tracing::error!("history: writing failed {} times ({e}); {} lines not kept", self.failed, self.lines);
            }
        }
        *self = Queue::default();
    }
}

fn write_all(conn: &mut Connection, queued: &[Write]) -> rusqlite::Result<()> {
    let tx = conn.transaction()?;
    {
        let mut line = tx.prepare_cached(
            "INSERT OR REPLACE INTO lines (profile, buffer, date_us, line_id, date_printed_us, y, displayed, highlight,
                 notify_level, prefix, message, tags)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
        )?;
        let mut buffer = tx.prepare_cached("INSERT OR REPLACE INTO buffers (profile, name, meta, seen_ms) VALUES (?1, ?2, ?3, ?4)")?;
        for w in queued {
            let (profile, name, lines) = match w {
                Write::Buffer { profile, meta, seen_ms } => {
                    let json = serde_json::to_string(meta).unwrap_or_default();
                    buffer.execute(params![profile, meta.name, json, seen_ms])?;
                    continue;
                }
                Write::Lines { profile, buffer, lines } => (profile, buffer, lines),
            };
            for l in lines {
                line.execute(params![
                    profile,
                    name,
                    l.date.timestamp_micros(),
                    l.id,
                    l.date_printed.timestamp_micros(),
                    l.y,
                    l.displayed,
                    l.highlight,
                    l.notify_level,
                    l.prefix,
                    l.message,
                    serde_json::to_string(&l.tags).unwrap_or_default(),
                ])?;
            }
        }
    }
    tx.commit()
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    fn buffer(name: &str) -> Buffer {
        Buffer { id: 7, name: name.into(), short_name: name.into(), number: 3, lines: Some(vec![]), ..Default::default() }
    }

    fn line(id: i64, secs: i64, text: &str) -> Line {
        Line {
            id,
            date: DateTime::from_timestamp(secs, 123_456_000).unwrap(),
            date_printed: DateTime::from_timestamp(secs, 0).unwrap(),
            displayed: true,
            highlight: text.contains("me"),
            notify_level: 1,
            prefix: "\u{19}F09bob".into(),
            message: text.into(),
            tags: vec!["irc_privmsg".into(), "nick_bob".into()],
            ..Default::default()
        }
    }

    /// Write, and commit: reads see only what is committed.
    fn write(store: &Store, profile: &str, b: &Buffer, lines: &[Line], seen_ms: i64) {
        store.write_buffer(profile, b, seen_ms);
        store.write_lines(profile, &b.name, lines);
        let _ = store.flush();
    }

    /// What the last connection wrote is known when connecting again, even while still queued.
    #[test]
    fn buffers_are_read_after_what_is_queued_and_the_lines_then_too() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("history.db")).unwrap();
        let b = buffer("irc.libera.#rust");
        store.write_buffer("p", &b, 1);
        store.write_lines("p", &b.name, &[line(1, 100, "before leaving")]);
        let stored = store.buffers("p").unwrap();
        assert_eq!(stored.len(), 1);
        assert!(stored[0].newest.is_some());
        assert_eq!(store.tail("p", &b.name, 10).unwrap().len(), 1);
    }

    fn mode(p: &Path) -> u32 {
        std::fs::metadata(p).unwrap().permissions().mode() & 0o777
    }

    #[test]
    fn writes_past_the_bound_are_let_go_while_the_thread_is_held_up() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("history.db")).unwrap();
        let b = buffer("irc.libera.#rust");
        // Hold the thread up (as compacting the file at start does).
        let (held, release) = mpsc::channel::<()>();
        let (started, running) = mpsc::channel::<()>();
        store
            .tx
            .as_ref()
            .unwrap()
            .send(Op::Run(Box::new(move |_| {
                started.send(()).unwrap();
                let _ = release.recv();
            })))
            .unwrap();
        running.recv().unwrap();
        for i in 0..WRITES_QUEUED as i64 + 5 {
            store.write_lines("p", &b.name, &[line(i, 100 + i, "x")]);
        }
        assert_eq!(store.dropped(), 5, "never waits, never holds more");
        drop(held);
        // What was queued is written.
        store.flush().unwrap();
        assert_eq!(store.count("p").unwrap(), WRITES_QUEUED as i64);
    }

    #[test]
    fn pages_go_back_through_lines_sharing_a_date() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("history.db")).unwrap();
        let b = buffer("irc.libera.#rust");
        // Ten lines, three of each date but the last.
        let lines: Vec<Line> = (0..10).map(|i| line(i, 100 + i / 3, &format!("l{i}"))).collect();
        write(&store, "p", &b, &lines, 5);
        let mut before = Before::End;
        let mut read = Vec::new();
        loop {
            let (page, more) = store.before("p", "irc.libera.#rust", before, 4).unwrap();
            let oldest = page.first().unwrap();
            before = Before::Line(oldest.date, oldest.id);
            read.splice(0..0, page.into_iter().map(|l| l.id));
            if !more {
                break;
            }
        }
        assert_eq!(read, (0..10).collect::<Vec<_>>(), "every line once, in order");
        // Before a date: none of that date.
        let (page, _) = store.before("p", "irc.libera.#rust", Before::Line(line(0, 101, "").date, i64::MIN), 10).unwrap();
        assert_eq!(page.iter().map(|l| l.id).collect::<Vec<_>>(), [0, 1, 2]);
    }

    /// The page shows WeeChat's lines with their date to the millisecond: the stored lines
    /// below the oldest one shown include those earlier in the same millisecond.
    #[test]
    fn the_page_below_a_shown_line_keeps_the_lines_of_its_millisecond() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("history.db")).unwrap();
        let b = buffer("irc.libera.#rust");
        let at = |id: i64, us: i64| Line { date: DateTime::from_timestamp_micros(100_123_000 + us).unwrap(), ..line(id, 0, &format!("l{id}")) };
        write(&store, "p", &b, &[at(2, -900), at(3, 100), at(4, 300), at(5, 456), at(6, 456), at(7, 999)], 5);
        // Line 5 is the oldest shown: 100.123 s.
        let (page, more) = store.before("p", &b.name, Before::Shown { ms: 100_123, id: 5 }, 10).unwrap();
        assert_eq!(page.iter().map(|l| l.id).collect::<Vec<_>>(), [2, 3, 4]);
        assert!(!more);
        let (page, _) = store.before("p", &b.name, Before::Line(at(4, 300).date, 4), 10).unwrap();
        assert_eq!(page.iter().map(|l| l.id).collect::<Vec<_>>(), [2, 3]);
    }

    /// A history from a newer Blether is not opened (and so not changed).
    #[test]
    fn a_newer_history_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.db");
        drop(Store::open(&path).unwrap());
        Connection::open(&path).unwrap().pragma_update(None, "user_version", SCHEMA_VERSION + 1).unwrap();
        assert!(matches!(Store::open(&path), Err(Error::Newer(v)) if v == SCHEMA_VERSION + 1));
    }

    #[test]
    fn trimming_by_more_days_than_dates_have_keeps_everything() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("history.db")).unwrap();
        write(&store, "p", &buffer("b"), &[line(1, 100, "x")], 1);
        assert_eq!(store.purge(u32::MAX, Utc::now()).unwrap(), 0);
        assert_eq!(store.count("p").unwrap(), 1);
    }

    /// A history made before files were private, or by hand, is made private when opened.
    #[test]
    fn an_existing_history_is_made_private() {
        let dir = tempfile::tempdir().unwrap();
        let sub = dir.path().join("blether");
        std::fs::create_dir(&sub).unwrap();
        std::fs::set_permissions(&sub, std::fs::Permissions::from_mode(0o755)).unwrap();
        let path = sub.join("history.db");
        std::fs::write(&path, b"").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        drop(Store::open(&path).unwrap());
        assert_eq!(mode(&sub), 0o700);
        assert_eq!(mode(&path), 0o600);
        assert!(Store::open(Path::new("")).is_err(), "no file, no store");
    }

    #[test]
    fn lines_round_trip_privately_and_writing_twice_keeps_one() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("blether/history.db");
        let store = Store::open(&path).unwrap();
        let b = buffer("irc.libera.#rust");
        write(&store, "p", &b, &[line(1, 100, "one"), line(2, 200, "two")], 5);
        write(&store, "p", &b, &[line(2, 200, "two edited"), line(3, 300, "hi me")], 6);
        // The same ids after a WeeChat restart, at other dates: other lines.
        write(&store, "p", &b, &[line(1, 400, "four")], 7);
        write(&store, "q", &buffer("irc.oftc.#a"), &[line(1, 100, "elsewhere")], 8);
        assert_eq!(store.count("p").unwrap(), 4);

        let all = store.all("p", "irc.libera.#rust").unwrap();
        assert_eq!(all.iter().map(|l| l.message.as_str()).collect::<Vec<_>>(), ["one", "two edited", "hi me", "four"]);
        assert_eq!(all[2], line(3, 300, "hi me"), "every field comes back, to the microsecond");
        assert_eq!(store.tail("p", "irc.libera.#rust", 2).unwrap().iter().map(|l| l.id).collect::<Vec<_>>(), [3, 1]);
        let (older, more) = store.before("p", "irc.libera.#rust", Before::Line(line(3, 300, "").date, i64::MIN), 1).unwrap();
        assert_eq!((older.iter().map(|l| l.message.as_str()).collect::<Vec<_>>(), more), (vec!["two edited"], true));
        let (older, more) = store.before("p", "irc.libera.#rust", Before::Line(line(3, 300, "").date, i64::MIN), 5).unwrap();
        assert_eq!((older.len(), more), (2, false));
        assert_eq!(store.newest("p", "irc.libera.#rust").unwrap(), Some(line(1, 400, "").date));
        assert_eq!(store.newest("p", "nothing").unwrap(), None);

        let buffers = store.buffers("p").unwrap();
        assert_eq!(buffers.len(), 1);
        assert_eq!(buffers[0].meta.name, "irc.libera.#rust");
        assert_eq!(buffers[0].meta.lines, None, "stored without lines");
        assert_eq!(buffers[0].seen_ms, 7);
        assert_eq!(buffers[0].oldest, Some(line(1, 100, "").date));

        assert_eq!(mode(&path), 0o600);
        assert_eq!(mode(path.parent().unwrap()), 0o700);
        assert_eq!(mode(&path.with_extension("db-wal")), 0o600);
        drop(store);

        let store = Store::open(&path).unwrap();
        assert_eq!(store.count("p").unwrap(), 4, "kept on disk");
    }

    #[test]
    fn purges_by_age_and_deletes_a_profile() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.db");
        let store = Store::open(&path).unwrap();
        let now = DateTime::from_timestamp(100 * 86_400, 0).unwrap();
        let day = |d: i64| d * 86_400;
        write(&store, "p", &buffer("old"), &[line(1, day(5), "old")], 1);
        write(&store, "p", &buffer("new"), &[line(1, day(95), "new"), line(2, day(20), "older")], 1);
        write(&store, "q", &buffer("new"), &[line(1, day(50), "q")], 1);
        // Described just now, no lines yet: stays.
        store.write_buffer("p", &buffer("described"), now.timestamp_millis());
        assert_eq!(store.purge(0, now).unwrap(), 0, "0 days keeps everything");
        assert_eq!(store.purge(60, now).unwrap(), 2, "days 5 and 20 go, days 50 and 95 stay");
        assert_eq!(store.buffers("p").unwrap().iter().map(|b| b.meta.name.as_str()).collect::<Vec<_>>(), ["described", "new"]);
        assert_eq!(store.count("p").unwrap(), 1);

        for i in 0..1000 {
            write(&store, "q", &buffer("big"), &[line(i, day(99), &"x".repeat(200))], 1);
        }
        store.flush().unwrap();
        let size = || [path.clone(), path.with_extension("db-wal")].iter().map(|p| std::fs::metadata(p).map_or(0, |m| m.len())).sum::<u64>();
        let full = size();
        store.delete_profile("q").unwrap();
        assert_eq!(store.count("q").unwrap(), 0);
        assert!(store.buffers("q").unwrap().is_empty());
        assert_eq!(store.count("p").unwrap(), 1, "other profiles stay");
        assert!(size() < full / 4, "space given back: {} of {full}", size());
    }

    #[test]
    fn writes_are_committed_after_the_delay_without_a_read() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.db");
        let store = Store::open(&path).unwrap();
        write(&store, "p", &buffer("b"), &[line(1, 100, "soon")], 1);
        std::thread::sleep(BATCH_DELAY + Duration::from_millis(500));
        // Another connection sees it: committed by the writer on its own.
        let other = Connection::open(&path).unwrap();
        let n: i64 = other.query_row("SELECT COUNT(*) FROM lines", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 1);
    }

    /// Lines whose commit failed (another writer held the file past the busy timeout) are
    /// kept and written by a later commit, not dropped.
    #[test]
    fn lines_are_kept_when_the_file_is_busy() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.db");
        let store = Store::open(&path).unwrap();
        store.flush().unwrap();
        let other = Connection::open(&path).unwrap();
        other.execute_batch("BEGIN EXCLUSIVE").unwrap();
        write(&store, "p", &buffer("b"), &[line(1, 100, "while busy")], 1);
        // Commits (and fails: the file is busy), then reads what is committed.
        assert_eq!(store.count("p").unwrap(), 0);
        other.execute_batch("COMMIT").unwrap();
        store.flush().unwrap();
        assert_eq!(store.count("p").unwrap(), 1, "written once the file is free");
        assert_eq!(store.buffers("p").unwrap().len(), 1);
    }

    /// A history written before version 2 loses, once, the lines of free buffers (the /secure
    /// buffer's decrypted values) and lines tagged `no_log`; the rest stays.
    #[test]
    fn opening_an_older_history_forgets_free_buffer_and_no_log_lines() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.db");
        {
            let store = Store::open(&path).unwrap();
            let mut secure = buffer("core.secured_data");
            secure.kind = weechat_api::BufferType::Free;
            write(&store, "p", &secure, &[line(6, 1000, "  tk_secret = \"s3cr3t-value\"")], 1);
            let mut fset = buffer("fset.fset");
            fset.kind = weechat_api::BufferType::Free;
            write(&store, "p", &fset, &[line(0, 1000, "weechat.look.x")], 1);
            let mut private = line(1, 1000, "private");
            private.tags = vec!["no_log".into()];
            write(&store, "p", &buffer("irc.libera.#a"), &[private, line(2, 1001, "kept")], 1);
            store.flush().unwrap();
        }
        Connection::open(&path).unwrap().pragma_update(None, "user_version", 1).unwrap();

        let store = Store::open(&path).unwrap();
        assert!(store.all("p", "core.secured_data").unwrap().is_empty());
        assert!(store.all("p", "fset.fset").unwrap().is_empty());
        let kept: Vec<String> = store.all("p", "irc.libera.#a").unwrap().into_iter().map(|l| l.message).collect();
        assert_eq!(kept, ["kept"]);
        drop(store);
        let bytes = std::fs::read(&path).unwrap();
        assert!(!bytes.windows(12).any(|w| w == b"s3cr3t-value"), "nothing left on disk");
        let version: i32 = Connection::open(&path).unwrap().pragma_query_value(None, "user_version", |r| r.get(0)).unwrap();
        assert_eq!(version, SCHEMA_VERSION);
    }

    /// Blether opens the history while starting; an older file's clean-up (seconds on a
    /// phone) is not waited for there: Android's page found the app not started yet.
    #[test]
    fn opening_an_older_history_does_not_wait_for_its_cleanup() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.db");
        {
            let store = Store::open(&path).unwrap();
            let mut private = line(1, 1000, "private");
            private.tags = vec!["no_log".into()];
            write(&store, "p", &buffer("irc.libera.#a"), &[private, line(2, 1001, "kept")], 1);
            store.flush().unwrap();
        }
        Connection::open(&path).unwrap().pragma_update(None, "user_version", 1).unwrap();
        // Another writer holds the file, so the clean-up cannot run yet.
        let other = Connection::open(&path).unwrap();
        other.execute_batch("BEGIN EXCLUSIVE").unwrap();

        let started = Instant::now();
        let store = Store::open(&path).unwrap();
        assert!(started.elapsed() < Duration::from_secs(1), "opened in {:?}", started.elapsed());

        other.execute_batch("COMMIT").unwrap();
        let kept: Vec<String> = store.all("p", "irc.libera.#a").unwrap().into_iter().map(|l| l.message).collect();
        assert_eq!(kept, ["kept"], "done before what was asked after it");
    }

    /// An older history whose clean-up fails is not read: it may hold decrypted secrets. The
    /// clean-up is tried again at the next open.
    #[test]
    fn an_older_history_not_cleaned_up_is_not_read() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.db");
        {
            let store = Store::open(&path).unwrap();
            let mut private = line(1, 1000, "private");
            private.tags = vec!["no_log".into()];
            write(&store, "p", &buffer("irc.libera.#a"), &[private, line(2, 1001, "kept")], 1);
        }
        Connection::open(&path).unwrap().pragma_update(None, "user_version", 1).unwrap();
        // Another writer holds the file past the busy timeout: the clean-up fails.
        let other = Connection::open(&path).unwrap();
        other.execute_batch("BEGIN EXCLUSIVE").unwrap();
        let store = Store::open(&path).unwrap();
        assert!(matches!(store.all("p", "irc.libera.#a"), Err(Error::NotCleaned)));
        assert!(matches!(store.buffers("p"), Err(Error::NotCleaned)));
        assert!(matches!(store.before("p", "irc.libera.#a", Before::End, 10), Err(Error::NotCleaned)));
        other.execute_batch("COMMIT").unwrap();
        drop(store);

        let store = Store::open(&path).unwrap();
        let kept: Vec<String> = store.all("p", "irc.libera.#a").unwrap().into_iter().map(|l| l.message).collect();
        assert_eq!(kept, ["kept"]);
    }
}
