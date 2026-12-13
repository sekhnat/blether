//! Read state: the buffer shown, reads told to WeeChat, and the hotlist kept in step with it.

use super::*;

impl Core {
    pub(super) fn sync_read_state(&self) -> bool {
        self.prefs.lock().unwrap().sync_read_state
    }

    /// Re-send the unread total to the shell (after indicator settings change).
    pub fn refresh_unread(&self) {
        let total = self.model.lock().unwrap().total_unread();
        self.shell.unread_changed(total);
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
    pub(super) fn read_later(&self, buffer_id: BufferId) {
        *self.pending_read.lock().unwrap() = Some((buffer_id, tokio::time::Instant::now() + READ_SYNC_DELAY));
        self.read_kick.notify_one();
    }

    /// Tell WeeChat now about lines read in `only` (any buffer if `None`), if some wait.
    pub(super) async fn flush_pending_read(&self, only: Option<BufferId>) {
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
    pub(super) async fn sync_read(&self, buffer_id: BufferId) {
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
    pub(super) fn reading(&self) -> Reading<'_> {
        self.reads_in_flight.fetch_add(1, Ordering::SeqCst);
        self.read_epoch.fetch_add(1, Ordering::SeqCst);
        Reading(self)
    }
}

/// How long the buffer being read stays quiet before WeeChat is told it was read
/// (`/hotlist remove`): once per burst of lines rather than once per line.
pub const READ_SYNC_DELAY: Duration = Duration::from_secs(2);

/// When the pending read is due, if there is one (no lock is held after this returns).
pub(super) fn pending_read_due(core: &std::sync::Weak<Core>) -> Option<tokio::time::Instant> {
    let core = core.upgrade()?;
    let pending = *core.pending_read.lock().unwrap();
    pending.map(|(_, due)| due)
}

/// Tell WeeChat about lines read in the buffer being read, once it has been quiet for
/// [`READ_SYNC_DELAY`] ([`Core::read_later`]).
pub(super) async fn read_syncer(core: std::sync::Weak<Core>) {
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
pub(super) async fn hotlist_reconciler(core: std::sync::Weak<Core>) {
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
pub(super) struct Reading<'a>(&'a Core);

impl Drop for Reading<'_> {
    fn drop(&mut self) {
        // The epoch first: a reconcile that finds none in flight then sees that one ended.
        self.0.read_epoch.fetch_add(1, Ordering::SeqCst);
        self.0.reads_in_flight.fetch_sub(1, Ordering::SeqCst);
    }
}
