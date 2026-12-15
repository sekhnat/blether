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
        for ev in events {
            match ev {
                Event::LineAdded { buffer_id, line } | Event::LineDataChanged { buffer_id, line } => {
                    self.store_lines(*buffer_id, std::slice::from_ref(line));
                }
                // WeeChat's own input line is not kept in the history: nothing to write per key.
                Event::BufferChanged { change: weechat_api::event::BufferChange::InputTextChanged | weechat_api::event::BufferChange::InputCursorMoved, .. } => {}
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
        if events.iter().any(|ev| {
            matches!(ev, Event::LineAdded { buffer_id, line } if !viewed_line.contains(buffer_id) && !answers.contains(&(*buffer_id, line.id)))
        }) {
            self.hotlist_kick.notify_one();
        }
        deltas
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
pub(super) async fn pump(core: std::sync::Weak<Core>, mut rx: mpsc::UnboundedReceiver<SessionUpdate>) {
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
                    core.state().scripts = None;
                    core.state().search_cache.clear();
                    core.state().pages.clear();
                    core.state().from_store.clear();
                    core.state().descriptions.clear();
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
                        core.state().stored = stored;
                    }
                    let delta = core.state().model.reset(Some(version.clone()), &buffers, &hotlist, INITIAL_LINES);
                    // Mentions made while Blether was away arrive here, not as new lines.
                    if let Delta::Reset { buffers, .. } = &delta {
                        for b in buffers {
                            core.record_mentions(b.meta.id, &b.lines);
                        }
                        // And what was missed meanwhile, told now if off screen (A1).
                        core.notify_missed(buffers);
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
                    // WeeChat's secured data, left encrypted?
                    core.secure_synced(&buffers);
                    // The shown buffer is read.
                    let read = core.state().view.read();
                    for id in read {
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
