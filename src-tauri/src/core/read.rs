//! Read state: the buffer shown, reads told to WeeChat, and the hotlist kept in step with it.

use super::*;

impl Core {
    pub(super) fn sync_read_state(&self) -> bool {
        self.mirrors().prefs.sync_read_state
    }

    /// Re-send the unread total to the shell (after indicator settings change).
    pub fn refresh_unread(&self) {
        let total = self.state().model.total_unread();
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

    /// The UI reports which buffer is shown (and, in a split view, the other pane's: `beside`)
    /// and whether the window has focus.
    ///
    /// Views come quickly one after the other (a buffer still loading when another is
    /// chosen): only the latest tells WeeChat what was read and which buffers were left, once
    /// those before it are done telling it, so that WeeChat ends up as the last view says.
    pub async fn set_view(&self, buffer: Option<BufferId>, beside: Option<BufferId>, focused: bool) {
        let view = View { focused, buffer, beside };
        let read = view.read();
        let shown = |id: BufferId| buffer == Some(id) || beside == Some(id);
        let (epoch, was_read) = {
            let mut state = self.state();
            let v = state.view;
            state.view = view;
            state.model.set_focused(&read);
            // Leaving a buffer: WeeChat's read marker moves to its end (like switching in the
            // TUI), told below by the latest view.
            for prev in v.buffer.into_iter().chain(v.beside) {
                if !state.left.contains(&prev) {
                    state.left.push(prev);
                }
            }
            state.left.retain(|b| !shown(*b));
            (self.view_epoch.fetch_add(1, Ordering::SeqCst) + 1, v.read())
        };
        // A buffer read until now no longer is (another one shown, or the window left): what
        // it got meanwhile was read.
        for prev in was_read.into_iter().filter(|p| !read.contains(p)) {
            self.flush_pending_read(Some(prev)).await;
        }
        for id in buffer.into_iter().chain(beside) {
            let loaded = self.state().model.is_loaded(id);
            if let Err(e) = self.ensure_loaded(id).await {
                tracing::warn!("loading buffer {id}: {e}");
            }
            // A free buffer shown again: rows WeeChat cleared meanwhile sent no event.
            if loaded {
                self.refresh_free(id).await;
            }
        }
        let _sends = self.view_sends.lock().await;
        if self.view_epoch.load(Ordering::SeqCst) != epoch {
            // Another view came meanwhile: it tells WeeChat.
            return;
        }
        let left = std::mem::take(&mut self.state().left);
        for prev in left {
            if self.sync_read_state()
                && let Ok(conn) = self.connection().await
            {
                let _ = conn.input(prev, "/buffer set unread").await;
            }
        }
        for id in read {
            self.mark_read(id).await;
        }
    }

    /// A line arrived in the buffer being read: tell WeeChat it was read once its buffer has
    /// been quiet for [`READ_SYNC_DELAY`].
    pub(super) fn read_later(&self, buffer_id: BufferId) {
        let due = tokio::time::Instant::now() + READ_SYNC_DELAY;
        {
            let pending = &mut self.state().pending_read;
            pending.retain(|(id, _)| *id != buffer_id);
            pending.push((buffer_id, due));
        }
        self.read_kick.notify_one();
    }

    /// Tell WeeChat now about lines read in `only` (any buffer if `None`), if some wait.
    pub(super) async fn flush_pending_read(&self, only: Option<BufferId>) {
        let taken: Vec<BufferId> = {
            let pending = &mut self.state().pending_read;
            let taken = pending.iter().filter(|(id, _)| only.is_none_or(|o| o == *id)).map(|(id, _)| *id).collect();
            pending.retain(|(id, _)| only.is_some_and(|o| o != *id));
            taken
        };
        for id in taken {
            self.sync_read(id).await;
        }
    }

    /// Lines of `buffer_id` were read in Blether: clear its counts, and WeeChat's with
    /// read-state sync on (its own hotlist counted them), or record the read locally.
    pub(super) async fn sync_read(&self, buffer_id: BufferId) {
        if !self.sync_read_state() {
            let deltas = self.state().model.mark_read_local(buffer_id);
            self.emit_deltas(deltas);
            return;
        }
        let _reading = self.reading();
        let delta = self.state().model.clear_hotlist(buffer_id);
        self.emit_deltas(delta.into_iter().collect());
        if let Ok(conn) = self.connection().await {
            let _ = conn.input(buffer_id, "/hotlist remove").await;
        }
    }

    pub async fn mark_read(&self, buffer_id: BufferId) {
        if !self.sync_read_state() {
            // Blether only: WeeChat's hotlist and read marker stay as they are.
            let deltas = self.state().model.mark_read_local(buffer_id);
            self.emit_deltas(deltas);
            return;
        }
        let _reading = self.reading();
        let delta = self.state().model.clear_hotlist(buffer_id);
        self.emit_deltas(delta.into_iter().collect());
        // Even with no counts here (a buffer being read counts nothing), WeeChat's hotlist
        // may hold it.
        if let Ok(conn) = self.connection().await {
            let _ = conn.input(buffer_id, "/hotlist remove").await;
        }
    }

    /// Mark every buffer read. With read-state sync on, WeeChat is updated too: every read
    /// marker moves to the end and its hotlist is cleared (seen by the TUI and other clients).
    pub async fn mark_all_read(&self) -> Result<(), String> {
        let _reading = self.reading();
        let deltas = self.state().model.clear_all_hotlists();
        self.emit_deltas(deltas);
        self.shell.emit(UiEvent::AllRead);
        self.refresh_unread();
        if self.sync_read_state() {
            let conn = self.connection().await?;
            for cmd in ["/allbuf /buffer set unread", "/hotlist clear"] {
                conn.input_by_name(CORE, cmd).await.map_err(|e| e.to_string())?;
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
    core.state().pending_read.iter().map(|(_, due)| *due).min()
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
            let due_ids: Vec<BufferId> = {
                let pending = &mut c.state().pending_read;
                let now = tokio::time::Instant::now();
                let due = pending.iter().filter(|(_, due)| now >= *due).map(|(id, _)| *id).collect();
                pending.retain(|(_, due)| now < *due);
                due
            };
            // Then on to the next one due, if another buffer waits.
            for id in due_ids {
                c.sync_read(id).await;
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
            // The counts, and the buffers being looked at, under one lock: a buffer opened
            // meanwhile is either looked at here or clears its counts after.
            let deltas = {
                let mut state = core.state();
                // Something was read meanwhile, or is being told to WeeChat: its answer may
                // predate it. Checked under the model's lock, which the read clears it under.
                let read = core.read_epoch.load(Ordering::SeqCst) != epoch || core.reads_in_flight.load(Ordering::SeqCst) > 0;
                (!read).then(|| {
                    let view = state.view;
                    let model = &mut state.model;
                    let mut deltas = model.set_hotlist(&entries);
                    // Never show unread counts on the buffers being looked at.
                    for id in view.read() {
                        deltas.retain(|d| !matches!(d, Delta::Hotlist { buffer_id, .. } if *buffer_id == id));
                        if model.local_read_mode() {
                            deltas.extend(model.mark_read_local(id));
                        } else if let Some(d) = model.clear_hotlist(id) {
                            deltas.push(d);
                        }
                    }
                    deltas
                })
            };
            let Some(deltas) = deltas else {
                core.hotlist_kick.notify_one();
                continue;
            };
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
