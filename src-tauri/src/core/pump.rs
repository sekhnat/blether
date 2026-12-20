//! The event pump: session updates and relay events into the model, deltas to the page.

use super::*;

impl Core {
    /// WeeChat answered a ping after announcing `/upgrade`. In a real restart its
    /// `upgrade_ended` (sent before that answer) follows at once and the connection drops; if
    /// it is still up a moment later, WeeChat did not restart (`/upgrade -save`, or an upgrade
    /// that failed), and the status stops saying so.
    pub(super) fn check_restart(self: &Arc<Self>) {
        let restarting = |s: &Status| s.state == ConnState::Connected && s.reason == Some(DropReason::Restarting);
        if !restarting(&self.state().status) {
            return;
        }
        let weak = Arc::downgrade(self);
        tokio::spawn(async move {
            tokio::time::sleep(RESTART_SETTLE).await;
            let Some(core) = weak.upgrade() else { return };
            if restarting(&core.state().status) {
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
            let model = &mut self.state().model;
            events.iter().flat_map(|ev| model.apply(ev)).collect()
        };
        // After the model has them: a waiter reads the buffer or finds it by name.
        self.replies.events(events);
        for ev in events {
            match ev {
                Event::LineAdded { buffer_id, line } | Event::LineDataChanged { buffer_id, line } => {
                    self.store_lines(*buffer_id, std::slice::from_ref(line));
                }
                // WeeChat's own input line is not kept in the history: nothing to write per key.
                Event::BufferChanged {
                    change: weechat_api::event::BufferChange::InputTextChanged | weechat_api::event::BufferChange::InputCursorMoved,
                    ..
                } => {}
                Event::BufferOpened(b) | Event::BufferChanged { buffer: b, .. } => self.store_buffer(b),
                Event::BufferClosed { buffer_id } => {
                    self.state().descriptions.remove(buffer_id);
                }
                _ => {}
            }
        }
        for d in &deltas {
            if let Delta::LinesCleared { buffer_id } | Delta::BufferClosed { buffer_id } = d {
                self.state().search_cache.remove(*buffer_id);
            }
            if let Delta::BufferClosed { .. } = d {
                self.refresh_numbers_soon();
            }
        }
        for ev in events {
            if let Event::LineAdded { buffer_id, .. } = ev
                && self.state().model.meta(*buffer_id).is_some_and(|m| m.free)
            {
                self.refresh_free_soon(*buffer_id);
            }
        }
        let answers = self.secure_lines(events);
        // The buffers being read that got lines (one per pane at most).
        let mut viewed_line: Vec<BufferId> = Vec::new();
        for d in &deltas {
            if let Delta::LineAdded { buffer_id, line } = d {
                self.record_mentions(*buffer_id, [line.as_ref()]);
                self.saw_line(line.date);
                self.watch_line(*buffer_id, line);
                if self.handle_line(*buffer_id, line) && !viewed_line.contains(buffer_id) {
                    viewed_line.push(*buffer_id);
                }
            }
        }
        for &id in &viewed_line {
            self.read_later(id);
        }
        // (WeeChat's answers to Blether's `/secure decrypt` change no count worth fetching.)
        if events.iter().any(
            |ev| matches!(ev, Event::LineAdded { buffer_id, line } if !viewed_line.contains(buffer_id) && !answers.contains(&(*buffer_id, line.id))),
        ) {
            self.hotlist_kick.notify_one();
        }
        deltas
    }

    /// Fetch a free buffer's lines again in a moment ([`REFRESH_SETTLE`]), once for the lines
    /// that come meanwhile: WeeChat sends no event when one of its rows is cleared, or the last
    /// one freed, which scripts do while they redraw.
    pub(super) fn refresh_free_soon(self: &Arc<Self>, buffer_id: BufferId) {
        if !self.state().free_refresh.insert(buffer_id) {
            return;
        }
        let weak = Arc::downgrade(self);
        let task = tokio::spawn(async move {
            tokio::time::sleep(REFRESH_SETTLE).await;
            let Some(core) = weak.upgrade() else { return };
            core.state().free_refresh.remove(&buffer_id);
            core.refresh_free(buffer_id).await;
        });
        self.state().keep_task(task.abort_handle());
    }

    /// Fetch a free buffer's lines again (as many as are held, at least a sync's), for those
    /// WeeChat cleared without an event.
    pub(super) async fn refresh_free(&self, buffer_id: BufferId) {
        let held = {
            let model = &self.state().model;
            if !model.meta(buffer_id).is_some_and(|m| m.free) || !model.is_loaded(buffer_id) {
                return;
            }
            model.line_count(buffer_id)
        };
        let count = -i32::try_from(held.max(INITIAL_LINES.unsigned_abs() as usize)).unwrap_or(i32::MAX);
        let Ok(conn) = self.connection().await else { return };
        // Closed meanwhile: nothing to do.
        let Ok(lines) = conn.lines(buffer_id, count, Colors::Weechat).await else { return };
        let delta = self.state().model.replace_lines(buffer_id, &lines, count);
        if let Some(delta) = delta {
            self.state().search_cache.remove(buffer_id);
            self.emit_deltas(vec![delta]);
        }
    }

    /// Fetch the buffer numbers again in a moment ([`REFRESH_SETTLE`]): when a buffer closes,
    /// WeeChat lowers the numbers of those after it without an event.
    pub(super) fn refresh_numbers_soon(self: &Arc<Self>) {
        if std::mem::replace(&mut self.state().numbers_refresh, true) {
            return;
        }
        let weak = Arc::downgrade(self);
        let task = tokio::spawn(async move {
            tokio::time::sleep(REFRESH_SETTLE).await;
            let Some(core) = weak.upgrade() else { return };
            core.state().numbers_refresh = false;
            let Ok(conn) = core.connection().await else { return };
            match conn.buffers(0, false, Colors::Strip).await {
                Ok(listed) => {
                    let deltas = core.state().model.set_numbers(&listed);
                    core.emit_deltas(deltas);
                }
                Err(e) => tracing::warn!("fetching the buffer numbers: {e}"),
            }
        });
        self.state().keep_task(task.abort_handle());
    }

    /// [`Core::handle_events`] and send the result, if there are events; empties `events`.
    pub(super) async fn flush_events(self: &Arc<Self>, events: &mut Vec<Event>) {
        if events.is_empty() {
            return;
        }
        let deltas = self.handle_events(events).await;
        events.clear();
        self.emit_deltas(deltas);
    }

    /// A fresh full state from WeeChat (each connection and reconnection). In this order:
    pub(super) async fn on_synced(
        self: &Arc<Self>,
        version: weechat_api::Version,
        buffers: Vec<weechat_api::Buffer>,
        hotlist: Vec<weechat_api::HotlistEntry>,
    ) {
        // 1. Forget what was known of the previous connection.
        self.state().scripts = None;
        self.state().search_cache.clear();
        self.state().pages.clear();
        self.state().from_store.clear();
        self.state().descriptions.clear();
        // 2. What the history held before this sync's lines are written (G19).
        if let Some((store, profile)) = self.history() {
            let stored = tokio::task::spawn_blocking(move || store.buffers(&profile)).await;
            let stored: HashMap<String, (i64, i64)> = match stored {
                Ok(Ok(b)) => {
                    b.into_iter().filter_map(|b| Some((b.meta.name, (b.oldest?.timestamp_millis(), b.newest?.timestamp_millis())))).collect()
                }
                _ => HashMap::new(),
            };
            self.state().stored = stored;
        }
        // 3. The model starts over; the page gets the new state as one Reset.
        let delta = self.state().model.reset(Some(version.clone()), &buffers, &hotlist, INITIAL_LINES);
        // Mentions made while Blether was away arrive here, not as new lines.
        if let Delta::Reset { buffers, .. } = &delta {
            for b in buffers {
                self.record_mentions(b.meta.id, &b.lines);
            }
            // And what was missed meanwhile, told now if off screen (A1).
            self.notify_missed(buffers);
        }
        self.emit_deltas(vec![delta]);
        // 4. The buffers and their lines go to the history (after step 2 read it).
        for b in &buffers {
            self.store_buffer(b);
        }
        // 5. Connected.
        self.set_status(|s| {
            s.state = ConnState::Connected;
            s.offline_history = false;
            s.reason = None;
            s.message = None;
            s.problem = None;
            s.retry_in_ms = None;
            s.weechat_version = Some(version.weechat_version.clone());
        });
        // The password typed for this connection worked: kept now.
        let typed = self.typed_password.lock().take();
        if let Some(t) = typed {
            self.shell.keep_password(&t.profile_id, t.password, t.remember);
        }
        // 6. WeeChat's secured data, left encrypted?
        self.secure_synced(&buffers);
        // 7. The shown buffer is read: in the background, so that the pump goes on with what
        // WeeChat sends (and a disconnect) instead of waiting for WeeChat's answers.
        let read = self.state().view.read();
        if !read.is_empty() {
            let weak = Arc::downgrade(self);
            let task = tokio::spawn(async move {
                for id in read {
                    let Some(core) = weak.upgrade() else { return };
                    core.mark_read(id).await;
                }
            });
            self.state().keep_task(task.abort_handle());
        }
        // 8. Lines older than WeeChat's, from the history, in the background.
        if self.history().is_some() {
            let ids: Vec<BufferId> = buffers.iter().filter(|b| b.lines.is_some()).map(|b| b.id).collect();
            let weak = Arc::downgrade(self);
            let task = tokio::spawn(async move {
                for id in ids {
                    let Some(core) = weak.upgrade() else { return };
                    core.fill_from_history(id).await;
                }
            });
            // One at a time: a sync after a reconnection starts over, ending the last one's.
            let mut state = self.state();
            if let Some(old) = state.history_fill.replace(task.abort_handle()) {
                old.abort();
            }
            state.keep_task(task.abort_handle());
        }
    }

    pub(super) fn emit_deltas(&self, deltas: Vec<Delta>) {
        let hot_changed = deltas.iter().any(|d| matches!(d, Delta::Hotlist { .. } | Delta::Reset { .. } | Delta::BufferClosed { .. }));
        if !deltas.is_empty() {
            self.shell.emit(UiEvent::Deltas { deltas });
        }
        if hot_changed {
            let total = self.state().model.total_unread();
            self.shell.unread_changed(total);
        }
    }
}

/// The most relay updates the event pump takes at once.
pub(super) const PUMP_BATCH: usize = 512;

/// How long the connection must stay up after WeeChat answers following `/upgrade` before
/// the status stops saying it restarts ([`Core::check_restart`]).
pub(super) const RESTART_SETTLE: Duration = Duration::from_secs(1);

/// Updates already queued are taken together: consecutive relay events go through
/// [`Core::handle_events`] at once and reach the page as one update; the others are handled
/// in their place.
pub(super) async fn pump(core: std::sync::Weak<Core>, mut rx: mpsc::Receiver<SessionUpdate>) {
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
                SessionUpdate::Synced { version, buffers, hotlist } => core.on_synced(version, buffers, hotlist).await,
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
