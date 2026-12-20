//! Lines: loading older ones from WeeChat, and the history kept on this computer.

use super::*;

impl Core {
    /// Commit the lines queued for the local history (before Blether ends).
    pub fn flush_history(&self) {
        let store = self.state().history.clone();
        if let Some(store) = store
            && let Err(e) = store.flush()
        {
            tracing::warn!("history: {e}");
        }
    }

    /// Keep the local history of the connected profile in `store` (`None`: stop writing).
    /// Set before connecting, for the history to be shown while connecting.
    pub fn set_history(&self, store: Option<Arc<Store>>) {
        if store.is_none() {
            // Off: older lines come from WeeChat again, and nothing is known of the history.
            self.state().from_store.clear();
            self.state().stored.clear();
        }
        self.state().history = store;
        // Turned on while connected: the buffers are known from now on.
        if let Some((store, profile)) = self.history() {
            let now = Utc::now().timestamp_millis();
            for b in self.state().descriptions.values() {
                store.write_buffer(&profile, b, now);
            }
        }
    }

    /// The history store and the profile it is kept for.
    pub(super) fn history(&self) -> Option<(Arc<Store>, String)> {
        let store = self.state().history.clone()?;
        Some((store, self.state().status.profile_id.clone()?))
    }

    /// Write lines of a buffer to the local history, if it is kept. A free buffer's lines are
    /// never kept (see [`kept`]).
    pub(super) fn store_lines(&self, buffer_id: BufferId, lines: &[weechat_api::Line]) {
        if self.state().model.meta(buffer_id).is_some_and(|m| m.free) {
            return;
        }
        if let Some((store, profile)) = self.history()
            && let Some(name) = self.buffer_name(buffer_id)
        {
            store.write_lines(&profile, &name, &kept(lines));
        }
    }

    pub(super) fn store_buffer(&self, buffer: &weechat_api::Buffer) {
        if weechat_model::Model::left_out(buffer) {
            return;
        }
        let mut description = buffer.clone();
        description.lines = None;
        description.nicklist_root = None;
        self.state().descriptions.insert(buffer.id, description);
        if let Some((store, profile)) = self.history() {
            store.write_buffer(&profile, buffer, Utc::now().timestamp_millis());
            if let Some(lines) = &buffer.lines
                && buffer.kind != weechat_api::BufferType::Free
            {
                store.write_lines(&profile, &buffer.name, &kept(lines));
            }
        }
    }

    /// While connecting (`attempt`), show the buffers kept in the local history with their
    /// last lines (G19); the sync replaces them.
    pub(super) async fn show_history(&self, attempt: u64) {
        let Some((store, profile)) = self.history() else { return };
        if !self.state().model.buffer_ids().is_empty() {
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
            let model = &mut self.state().model;
            // Synced meanwhile: WeeChat's buffers stay. Disconnected meanwhile: nothing to show.
            if !model.buffer_ids().is_empty() || self.attempt.load(Ordering::SeqCst) != attempt {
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
    pub(super) async fn fill_from_history(&self, buffer_id: BufferId) {
        if self.history().is_none() {
            return;
        }
        let Some(name) = self.buffer_name(buffer_id) else { return };
        let Some((_, newest)) = self.state().stored.get(&name).copied() else { return };
        let mut fetched_more = false;
        loop {
            let (oldest, more, have) = {
                let model = &self.state().model;
                (model.oldest(buffer_id), model.has_more(buffer_id), model.line_count(buffer_id))
            };
            let Some((_, oldest)) = oldest else { break };
            if !more || oldest <= newest || have >= CATCH_UP_LINES {
                break;
            }
            let Ok(conn) = self.connection().await else { return };
            let want = have + self.next_page(buffer_id);
            let Ok(lines) = conn.lines(buffer_id, -(want as i32), Colors::Weechat).await else { return };
            self.store_lines(buffer_id, &lines);
            let delta = self.state().model.prepend_lines(buffer_id, &lines, want);
            self.emit_deltas(delta.into_iter().collect());
            fetched_more = true;
        }
        let oldest = self.state().model.oldest(buffer_id);
        if fetched_more && let Some((_, oldest)) = oldest {
            let away = Away { after: newest, complete: oldest <= newest };
            let delta = self.state().model.set_away(buffer_id, away);
            self.emit_deltas(delta.into_iter().collect());
        }
        // Older lines than WeeChat's are in the history: there is more to scroll to.
        let stored_oldest = self.state().stored.get(&name).map(|(o, _)| *o);
        let older = match (oldest, stored_oldest) {
            (Some((_, loaded)), Some(stored)) => stored < loaded,
            (None, Some(_)) => true,
            _ => false,
        };
        if older && !self.state().model.has_more(buffer_id) {
            let delta = self.state().model.set_has_more(buffer_id, true);
            self.state().from_store.entry(buffer_id).or_insert(None);
            self.emit_deltas(delta.into_iter().collect());
        }
    }

    /// Where the history's next page of older lines for a buffer ends: below the last page
    /// read from it, or below the oldest line shown (WeeChat's), or anywhere if none is.
    pub(super) fn history_cursor(&self, buffer_id: BufferId) -> Before {
        let state = self.state();
        if let Some(Some((date, id))) = state.from_store.get(&buffer_id) {
            return Before::Line(*date, *id);
        }
        match state.model.oldest(buffer_id) {
            Some((id, ms)) => Before::Shown { ms, id },
            None => Before::End,
        }
    }

    /// Older lines from the local history (G19): the page before the oldest loaded line.
    pub(super) async fn load_from_history(&self, buffer_id: BufferId) -> Result<bool, String> {
        let (store, profile) = self.history().ok_or("not connected")?;
        let name = self.buffer_name(buffer_id).ok_or("unknown buffer")?;
        let oldest_id = self.state().model.oldest(buffer_id).map_or(0, |(id, _)| id);
        let before = self.history_cursor(buffer_id);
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
        let delta = self.state().model.prepend_views(buffer_id, views, more);
        // The next page goes on below the oldest line read, by its exact date and id (the
        // page knows it to the millisecond, under an id of its own).
        let cursor = lines.first().map(|l| (l.date, l.id)).or_else(|| self.state().from_store.get(&buffer_id).copied().flatten());
        self.state().from_store.insert(buffer_id, cursor);
        self.emit_deltas(delta.into_iter().collect());
        Ok(more)
    }

    /// Buffers (full names) to fetch with the sync besides the first ones: pinned buffers
    /// and the one to reopen. Read at the next connection.
    pub fn set_eager_names(&self, names: Vec<String>) {
        self.mirrors().eager_names = names;
    }

    /// Fetch the lines and nicklist of a buffer synced without them (G24); nothing if they
    /// are loaded.
    pub async fn ensure_loaded(&self, buffer_id: BufferId) -> Result<(), String> {
        if self.state().model.is_loaded(buffer_id) {
            return Ok(());
        }
        let conn = self.connection().await?;
        let full = conn.buffer(buffer_id, INITIAL_LINES, true, Colors::Weechat).await.map_err(|e| e.to_string())?;
        let delta = self.state().model.load_buffer(&full, INITIAL_LINES);
        let Some(Delta::BufferLoaded { buffer }) = &delta else { return Ok(()) };
        self.record_mentions(buffer_id, &buffer.lines);
        self.store_lines(buffer_id, full.lines.as_deref().unwrap_or_default());
        self.emit_deltas(delta.into_iter().collect());
        self.fill_from_history(buffer_id).await;
        Ok(())
    }

    /// Fetch older lines; returns whether even older lines may exist.
    pub async fn load_more(&self, buffer_id: BufferId) -> Result<bool, String> {
        if !self.state().model.is_loaded(buffer_id) {
            self.ensure_loaded(buffer_id).await?;
            return Ok(self.state().model.has_more(buffer_id));
        }
        let conn = self.connection().await;
        let from_store = self.state().from_store.contains_key(&buffer_id);
        if from_store || (conn.is_err() && self.history().is_some()) {
            return self.load_from_history(buffer_id).await;
        }
        let conn = conn?;
        let have = self.state().model.line_count(buffer_id);
        let want = have + self.next_page(buffer_id);
        let lines = conn.lines(buffer_id, -(want as i32), Colors::Weechat).await.map_err(|e| e.to_string())?;
        self.store_lines(buffer_id, &lines);
        let mut delta = self.state().model.prepend_lines(buffer_id, &lines, want);
        let mut has_more = matches!(delta, Some(Delta::LinesPrepended { has_more: true, .. }));
        // WeeChat has nothing older: the local history may.
        if !has_more
            && let Some((store, profile)) = self.history()
            && let Some(name) = self.buffer_name(buffer_id)
        {
            // Nothing loaded (a cleared buffer): everything stored is older.
            let before = self.history_cursor(buffer_id);
            let older = tokio::task::spawn_blocking(move || store.before(&profile, &name, before, 0))
                .await
                .is_ok_and(|r| r.is_ok_and(|(_, more)| more));
            if older {
                has_more = true;
                self.state().model.set_has_more(buffer_id, true);
                self.state().from_store.entry(buffer_id).or_insert(None);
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
    /// The size of the next page of older lines for a buffer ([`next_page`]).
    fn next_page(&self, buffer_id: BufferId) -> usize {
        let pages = &mut self.state().pages;
        let page = next_page(pages.get(&buffer_id).copied());
        pages.insert(buffer_id, page);
        page
    }

    pub(super) fn fresh_model(&self) -> Model {
        let mut model = Model::new();
        model.set_local_read(!self.sync_read_state());
        model.set_focused(&self.state().view.read());
        model
    }
}

/// The lines the local history keeps: not those WeeChat's logger skips (`no_log`). Free
/// buffers (fset, /list, /script, and the /secure buffer, whose values are decrypted secrets)
/// keep none at all: their callers skip them.
fn kept(lines: &[weechat_api::Line]) -> std::borrow::Cow<'_, [weechat_api::Line]> {
    let no_log = |l: &weechat_api::Line| l.tags.iter().any(|t| t == "no_log");
    if lines.iter().any(no_log) {
        lines.iter().filter(|l| !no_log(l)).cloned().collect::<Vec<_>>().into()
    } else {
        lines.into()
    }
}
