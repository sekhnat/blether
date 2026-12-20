//! Canonical client-side state for one WeeChat connection.
//!
//! [`Model::apply`] consumes [`weechat_api::Event`]s and returns [`Delta`]s: small,
//! serializable updates for the UI. Colors are parsed once here into [`color::Span`]s.

pub mod color;
pub mod search;

use std::collections::{HashMap, VecDeque};

use serde::Serialize;
use weechat_api::event::BufferChange;
use weechat_api::{Buffer, BufferId, BufferKey, BufferType, Event, HotlistEntry, Line, LineId, Nick, NickGroup, NickId, Version};

pub use color::Span;

/// Lines kept in memory per buffer (older lines can be fetched again).
pub const MAX_LINES: usize = 4000;

/// Buffer metadata for the UI (no lines, no nicks).
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
pub struct BufferMeta {
    pub id: BufferId,
    pub name: String,
    pub short_name: String,
    /// Name to show: short name, or the last component of the full name.
    pub label: String,
    pub number: i32,
    pub free: bool,
    pub hidden: bool,
    pub title: Vec<Span>,
    pub modes: String,
    pub plugin: String,
    /// `type` local variable: server, channel, private, user, …
    pub kind: String,
    /// Server name for IRC buffers (`server` local variable).
    pub server: Option<String>,
    /// Own nick on this buffer (`nick` local variable).
    pub nick: Option<String>,
    pub has_nicklist: bool,
    pub nicklist_case_sensitive: bool,
    pub input_multiline: bool,
    pub last_read_line_id: LineId,
    pub local_variables: std::collections::BTreeMap<String, String>,
    /// Keys of the buffer (free-content buffers such as `fset`): what each key runs there.
    pub keys: Vec<BufferKey>,
    /// WeeChat's own input line on this buffer (its terminal interface), and the cursor in it.
    pub input: String,
    pub input_position: i32,
}

impl BufferMeta {
    pub fn from_buffer(b: &Buffer) -> Self {
        let label = if b.short_name.is_empty() {
            b.name.rsplit('.').next().unwrap_or(&b.name).to_owned()
        } else {
            b.short_name.clone()
        };
        BufferMeta {
            id: b.id,
            name: b.name.clone(),
            short_name: b.short_name.clone(),
            label,
            number: b.number,
            free: b.kind == BufferType::Free,
            hidden: b.hidden,
            title: color::parse(&b.title),
            modes: b.modes.clone(),
            plugin: b.plugin().unwrap_or_default().to_owned(),
            kind: b.buffer_type().unwrap_or_default().to_owned(),
            server: b.server().map(str::to_owned),
            nick: b.local_var("nick").map(str::to_owned),
            has_nicklist: b.nicklist,
            nicklist_case_sensitive: b.nicklist_case_sensitive,
            input_multiline: b.input_multiline,
            last_read_line_id: b.last_read_line_id,
            local_variables: b.local_variables.clone(),
            keys: b.keys.clone(),
            input: b.input.clone(),
            input_position: b.input_position,
        }
    }
}

/// A line ready for display.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
pub struct LineView {
    pub id: LineId,
    /// For free-content buffers: line number (-1 otherwise).
    pub y: i32,
    /// Milliseconds since the Unix epoch.
    pub date: i64,
    pub displayed: bool,
    pub highlight: bool,
    pub notify_level: i8,
    pub prefix: Vec<Span>,
    pub message: Vec<Span>,
    pub tags: Vec<String>,
    pub nick: Option<String>,
    pub self_msg: bool,
    /// Join/part/quit/nick-change and similar: may be collapsed by the UI.
    pub event: bool,
}

const EVENT_TAGS: [&str; 9] = [
    "irc_join",
    "irc_part",
    "irc_quit",
    "irc_nick",
    "irc_nick_back",
    "irc_chghost",
    "irc_account",
    "irc_setname",
    "irc_smart_filter",
];

impl LineView {
    pub fn from_line(l: &Line) -> Self {
        LineView {
            id: l.id,
            y: l.y,
            date: l.date.timestamp_millis(),
            displayed: l.displayed,
            highlight: l.highlight,
            notify_level: l.notify_level,
            prefix: color::parse(&l.prefix),
            message: color::parse(&l.message),
            nick: l.nick().map(str::to_owned),
            self_msg: l.is_self(),
            event: l.tags.iter().any(|t| EVENT_TAGS.contains(&t.as_str())),
            tags: l.tags.clone(),
        }
    }

    pub fn plain_text(&self) -> String {
        self.message.iter().map(|s| s.text.as_str()).collect()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
pub struct NickGroupView {
    pub id: NickId,
    pub parent_id: NickId,
    /// Name including sort prefix (`000|o`), used for ordering.
    pub sort_key: String,
    pub name: String,
    pub color: Option<String>,
    pub visible: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
pub struct NickView {
    pub id: NickId,
    pub group_id: NickId,
    pub name: String,
    pub prefix: String,
    pub prefix_color: Option<String>,
    pub color: Option<String>,
    pub visible: bool,
}

fn first_color(code: &str) -> Option<String> {
    color::parse(&format!("{code}x")).into_iter().next().and_then(|s| s.fg)
}

impl NickGroupView {
    fn from_group(g: &NickGroup) -> Self {
        NickGroupView {
            id: g.id,
            parent_id: g.parent_group_id,
            sort_key: g.name.clone(),
            name: g.display_name().to_owned(),
            color: first_color(&g.color),
            visible: g.visible,
        }
    }
}

impl NickView {
    fn from_nick(n: &Nick) -> Self {
        NickView {
            id: n.id,
            group_id: n.parent_group_id,
            name: n.name.clone(),
            prefix: n.prefix.trim().to_owned(),
            prefix_color: first_color(&n.prefix_color),
            color: first_color(&n.color),
            visible: n.visible,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, schemars::JsonSchema)]
pub struct Nicklist {
    pub groups: Vec<NickGroupView>,
    pub nicks: Vec<NickView>,
}

impl Nicklist {
    fn from_root(root: &NickGroup) -> Self {
        let mut nl = Nicklist::default();
        fn walk(g: &NickGroup, nl: &mut Nicklist, is_root: bool) {
            if !is_root {
                nl.groups.push(NickGroupView::from_group(g));
            }
            nl.nicks.extend(g.nicks.iter().map(NickView::from_nick));
            for sub in &g.groups {
                walk(sub, nl, false);
            }
        }
        walk(root, &mut nl, true);
        nl
    }
}

/// Unread state of a buffer: counts per notify level `[low, message, private, highlight]`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct Hotlist {
    pub counts: [u32; 4],
}

impl Hotlist {
    /// Highest level with a non-zero count (-1 if none).
    pub fn priority(&self) -> i8 {
        (0..4).rev().find(|&i| self.counts[i] > 0).map_or(-1, |i| i as i8)
    }
    pub fn is_empty(&self) -> bool {
        self.counts.iter().all(|c| *c == 0)
    }
}

/// Full state of one buffer, as sent to the UI on reset.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
pub struct BufferSnapshot {
    pub meta: BufferMeta,
    pub lines: Vec<LineView>,
    pub nicklist: Nicklist,
    pub hotlist: Hotlist,
    /// Whether older lines may exist on the server.
    pub has_more: bool,
    /// Whether the lines and nicklist were fetched. A buffer synced without them (see
    /// `weechat_api::Eager`) has only the lines added since, until [`Model::load_buffer`].
    pub loaded: bool,
    /// Lines from while Blether was away were fetched to fill a gap (G19).
    pub away: Option<Away>,
}

/// The gap left while Blether was not connected, filled from WeeChat on reconnect (G19).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct Away {
    /// Date (ms) of the newest line seen before: the lines after it are from while away.
    pub after: i64,
    /// Whether WeeChat still held every line since; if not, the oldest are missing.
    pub complete: bool,
}

/// Incremental update for the UI.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Delta {
    /// Replace everything (after (re)connection).
    Reset { buffers: Vec<BufferSnapshot>, version: Option<Version> },
    BufferOpened { buffer: Box<BufferSnapshot> },
    BufferUpdated { meta: Box<BufferMeta> },
    BufferClosed { buffer_id: BufferId },
    /// Buffer numbers/order changed; ids in display order.
    BufferOrder { ids: Vec<BufferId> },
    LineAdded { buffer_id: BufferId, line: Box<LineView> },
    LineUpdated { buffer_id: BufferId, line: Box<LineView> },
    /// Older lines loaded from the server, oldest first.
    LinesPrepended { buffer_id: BufferId, lines: Vec<LineView>, has_more: bool },
    /// The lines and nicklist of a buffer synced without them, fetched on first need.
    BufferLoaded { buffer: Box<BufferSnapshot> },
    /// A gap since the last visit was filled (G19).
    BufferAway { buffer_id: BufferId, away: Away },
    /// Lines dropped from memory at the top (oldest) end.
    LinesTrimmed { buffer_id: BufferId, before_id: LineId },
    LinesCleared { buffer_id: BufferId },
    NickGroupUpsert { buffer_id: BufferId, group: NickGroupView },
    NickGroupRemoved { buffer_id: BufferId, group_id: NickId },
    NickUpsert { buffer_id: BufferId, nick: NickView },
    NickRemoved { buffer_id: BufferId, nick_id: NickId },
    Hotlist { buffer_id: BufferId, hotlist: Hotlist },
}

impl Delta {
    /// Replace every buffer id the delta carries by `f`'s (an app showing several WeeChats
    /// gives their buffers ids of its own).
    pub fn map_buffer_ids(&mut self, mut f: impl FnMut(BufferId) -> BufferId) {
        match self {
            Delta::Reset { buffers, .. } => {
                for b in buffers {
                    b.meta.id = f(b.meta.id);
                }
            }
            Delta::BufferOpened { buffer } | Delta::BufferLoaded { buffer } => buffer.meta.id = f(buffer.meta.id),
            Delta::BufferUpdated { meta } => meta.id = f(meta.id),
            Delta::BufferOrder { ids } => {
                for id in ids {
                    *id = f(*id);
                }
            }
            Delta::BufferClosed { buffer_id }
            | Delta::LineAdded { buffer_id, .. }
            | Delta::LineUpdated { buffer_id, .. }
            | Delta::LinesPrepended { buffer_id, .. }
            | Delta::BufferAway { buffer_id, .. }
            | Delta::LinesTrimmed { buffer_id, .. }
            | Delta::LinesCleared { buffer_id }
            | Delta::NickGroupUpsert { buffer_id, .. }
            | Delta::NickGroupRemoved { buffer_id, .. }
            | Delta::NickUpsert { buffer_id, .. }
            | Delta::NickRemoved { buffer_id, .. }
            | Delta::Hotlist { buffer_id, .. } => *buffer_id = f(*buffer_id),
        }
    }
}

/// A buffer's nicklist, and where each nick is in it: a nick joining, changing or leaving
/// costs the same in a channel of thousands (a netsplit is thousands at once). The order is
/// not kept: the page sorts the nicks.
#[derive(Debug, Clone, Default)]
struct Nicks {
    list: Nicklist,
    at: HashMap<NickId, usize>,
}

impl Nicks {
    fn new(list: Nicklist) -> Nicks {
        let at = list.nicks.iter().enumerate().map(|(i, n)| (n.id, i)).collect();
        Nicks { list, at }
    }

    fn upsert(&mut self, nick: NickView) {
        match self.at.get(&nick.id) {
            Some(&i) => self.list.nicks[i] = nick,
            None => {
                self.at.insert(nick.id, self.list.nicks.len());
                self.list.nicks.push(nick);
            }
        }
    }

    fn remove(&mut self, id: NickId) {
        if let Some(i) = self.at.remove(&id) {
            self.list.nicks.swap_remove(i);
            if let Some(moved) = self.list.nicks.get(i) {
                self.at.insert(moved.id, i);
            }
        }
    }

    fn upsert_group(&mut self, group: NickGroupView) {
        upsert(&mut self.list.groups, group, |g| g.id);
    }

    fn remove_group(&mut self, id: NickId) {
        self.list.groups.retain(|g| g.id != id);
        if self.list.nicks.iter().any(|n| n.group_id == id) {
            let mut list = std::mem::take(&mut self.list);
            list.nicks.retain(|n| n.group_id != id);
            *self = Nicks::new(list);
        }
    }
}

#[derive(Debug, Clone)]
struct BufferState {
    meta: BufferMeta,
    lines: VecDeque<LineView>,
    nicklist: Nicks,
    hotlist: Hotlist,
    has_more: bool,
    /// Lines and nicklist fetched (see [`BufferSnapshot::loaded`]).
    loaded: bool,
    away: Option<Away>,
    /// Position in WeeChat's buffer list (for buffers sharing a number).
    seq: usize,
    /// WeeChat's read marker, kept while `meta.last_read_line_id` shows a local one.
    weechat_last_read: LineId,
}

impl BufferState {
    /// `loaded`: whether `b` comes with its lines and nicklist; a buffer listed without
    /// lines (`b.lines == None`) during a sync is not. At most `max_lines` lines are kept, the
    /// newest (a free buffer opened with all its lines can hold tens of thousands).
    fn from_buffer(b: &Buffer, seq: usize, requested_lines: i32, loaded: bool, max_lines: usize) -> Self {
        let all = b.lines.as_deref().unwrap_or_default();
        let lines: VecDeque<LineView> = all[all.len().saturating_sub(max_lines)..].iter().map(LineView::from_line).collect();
        let has_more =
            loaded && (all.len() > lines.len() || requested_lines != 0 && lines.len() >= requested_lines.unsigned_abs() as usize);
        BufferState {
            meta: BufferMeta::from_buffer(b),
            lines,
            nicklist: Nicks::new(b.nicklist_root.as_ref().map(Nicklist::from_root).unwrap_or_default()),
            hotlist: Hotlist::default(),
            has_more,
            loaded,
            away: None,
            seq,
            weechat_last_read: b.last_read_line_id,
        }
    }

    /// A free buffer's line printed again at its `y` (its id): it replaces the line held with
    /// that id, or, if none is held (trimmed, or loaded only in part), takes its place among
    /// them, so that ids stay unique and in order. Not counted as unread: a redraw.
    fn redraw(&mut self, buffer_id: BufferId, view: LineView) -> Option<Delta> {
        match self.lines.binary_search_by_key(&view.id, |l| l.id) {
            Ok(i) if self.lines[i] == view => None,
            Ok(i) => {
                self.lines[i] = view.clone();
                Some(Delta::LineUpdated { buffer_id, line: Box::new(view) })
            }
            // Older than every line held: what was trimmed stays out.
            Err(0) => None,
            Err(i) => {
                self.lines.insert(i, view);
                Some(Delta::BufferLoaded { buffer: Box::new(self.snapshot()) })
            }
        }
    }

    /// Counts of lines after `line_id`, by the same rule as the optimistic update in
    /// [`Model::apply`]: displayed lines from others, by notify level.
    fn counts_after(&self, line_id: LineId) -> Hotlist {
        let mut h = Hotlist::default();
        for l in self.lines.iter().filter(|l| l.id > line_id) {
            if l.displayed && !l.self_msg && (0..4).contains(&l.notify_level) {
                h.counts[l.notify_level as usize] += 1;
            }
        }
        h
    }

    fn snapshot(&self) -> BufferSnapshot {
        BufferSnapshot {
            meta: self.meta.clone(),
            lines: self.lines.iter().cloned().collect(),
            nicklist: self.nicklist.list.clone(),
            hotlist: self.hotlist,
            has_more: self.has_more,
            loaded: self.loaded,
            away: self.away,
        }
    }
}

/// State of one WeeChat instance.
#[derive(Debug, Default)]
pub struct Model {
    pub version: Option<Version>,
    buffers: HashMap<BufferId, BufferState>,
    next_seq: usize,
    requested_lines: i32,
    /// Read state kept in Blether only (read-state sync with WeeChat off): the last line
    /// read per buffer. `None` while sync is on.
    local_read: Option<HashMap<BufferId, LineId>>,
    /// The buffers being read (shown in a focused window; two in a split view): their new
    /// lines are read as they arrive, so they do not count in their hotlists.
    focused: Vec<BufferId>,
    /// Lines kept per buffer, if not [`MAX_LINES`] (the UI fixture's recording, to trim).
    max_lines: Option<usize>,
}

impl Model {
    pub fn new() -> Self {
        Self::default()
    }

    /// A model keeping at most `max` lines per buffer instead of [`MAX_LINES`].
    pub fn with_max_lines(max: usize) -> Self {
        Model { max_lines: Some(max), ..Self::default() }
    }

    fn max_lines(&self) -> usize {
        self.max_lines.unwrap_or(MAX_LINES)
    }

    /// Whether Blether leaves a buffer out: the relay plugin's own buffers (relay.list, the raw
    /// buffer, `/remote` buffers) are listed by WeeChat, but no event about them is ever sent
    /// to a relay client, so they could only be shown frozen, and stay once closed.
    pub fn left_out(b: &Buffer) -> bool {
        b.local_variables.get("plugin").is_some_and(|p| p == "relay")
    }

    /// Replace all state with a fresh sync result.
    pub fn reset(&mut self, version: Option<Version>, buffers: &[Buffer], hotlist: &[HotlistEntry], requested_lines: i32) -> Delta {
        self.version = version.clone();
        self.requested_lines = requested_lines;
        self.buffers.clear();
        for (seq, b) in buffers.iter().enumerate().filter(|(_, b)| !Self::left_out(b)) {
            let state = BufferState::from_buffer(b, seq, requested_lines, b.lines.is_some(), self.max_lines());
            self.buffers.insert(b.id, state);
        }
        self.next_seq = buffers.len();
        for h in hotlist {
            if let Some(b) = self.buffers.get_mut(&h.buffer_id) {
                b.hotlist = Hotlist { counts: h.count };
            }
        }
        if let Some(local) = &mut self.local_read {
            local.retain(|id, _| self.buffers.contains_key(id));
            for (id, line) in local.iter() {
                let b = self.buffers.get_mut(id).expect("retained");
                b.meta.last_read_line_id = *line;
                // Without its lines a buffer keeps WeeChat's counts until it is loaded.
                if b.loaded {
                    b.hotlist = b.counts_after(*line);
                }
            }
        }
        Delta::Reset { buffers: self.ordered().map(BufferState::snapshot).collect(), version }
    }

    fn ordered(&self) -> impl Iterator<Item = &BufferState> {
        let mut v: Vec<&BufferState> = self.buffers.values().collect();
        v.sort_by_key(|b| (b.meta.number, b.seq));
        v.into_iter()
    }

    pub fn buffer_ids(&self) -> Vec<BufferId> {
        self.ordered().map(|b| b.meta.id).collect()
    }

    pub fn meta(&self, id: BufferId) -> Option<&BufferMeta> {
        self.buffers.get(&id).map(|b| &b.meta)
    }

    pub fn snapshot(&self, id: BufferId) -> Option<BufferSnapshot> {
        self.buffers.get(&id).map(BufferState::snapshot)
    }

    pub fn snapshots(&self) -> Vec<BufferSnapshot> {
        self.ordered().map(BufferState::snapshot).collect()
    }

    pub fn hotlist(&self, id: BufferId) -> Hotlist {
        self.buffers.get(&id).map(|b| b.hotlist).unwrap_or_default()
    }

    /// The lines loaded for a buffer, oldest first.
    pub fn lines(&self, id: BufferId) -> Vec<LineView> {
        self.buffers.get(&id).map(|b| b.lines.iter().cloned().collect()).unwrap_or_default()
    }

    /// A buffer's lines matching `q`, newest first, among those newer than `after` (all of
    /// them with `None`): searched where they are, without a copy (G15).
    pub fn search(&self, id: BufferId, q: &search::SearchQuery, after: Option<LineId>) -> Vec<search::Hit> {
        let Some(b) = self.buffers.get(&id) else { return Vec::new() };
        search::search(b.lines.iter().filter(|l| after.is_none_or(|a| l.id > a)), q)
    }

    pub fn line_count(&self, id: BufferId) -> usize {
        self.buffers.get(&id).map_or(0, |b| b.lines.len())
    }

    /// How many of a buffer's lines came from WeeChat (not from the local history), to fetch
    /// them again with [`Model::refresh_displayed`].
    pub fn weechat_line_count(&self, id: BufferId) -> usize {
        self.buffers.get(&id).map_or(0, |b| b.lines.iter().filter(|l| l.id >= 0).count())
    }

    /// Lines fetched again after WeeChat's filters changed (WeeChat sends no event for that):
    /// the lines held with the same id take their new `displayed`. No line is added or
    /// removed, so lines loaded further back stay. A delta for each line that changed.
    pub fn refresh_displayed(&mut self, id: BufferId, fetched: &[Line]) -> Vec<Delta> {
        let Some(state) = self.buffers.get_mut(&id) else { return Vec::new() };
        let shown: HashMap<LineId, bool> = fetched.iter().map(|l| (l.id, l.displayed)).collect();
        let mut out = Vec::new();
        for line in state.lines.iter_mut().filter(|l| l.id >= 0) {
            if let Some(&displayed) = shown.get(&line.id)
                && line.displayed != displayed
            {
                line.displayed = displayed;
                out.push(Delta::LineUpdated { buffer_id: id, line: Box::new(line.clone()) });
            }
        }
        out
    }

    pub fn find_by_name(&self, name: &str) -> Option<BufferId> {
        self.buffers.values().find(|b| b.meta.name == name).map(|b| b.meta.id)
    }

    /// Total unread counts across buffers (for tray badges).
    pub fn total_unread(&self) -> Hotlist {
        let mut total = Hotlist::default();
        for b in self.buffers.values() {
            for i in 0..4 {
                total.counts[i] += b.hotlist.counts[i];
            }
        }
        total
    }

    /// Apply one relay event.
    pub fn apply(&mut self, event: &Event) -> Vec<Delta> {
        let mut out = Vec::new();
        match event {
            Event::BufferOpened(b) if Self::left_out(b) => {}
            Event::BufferOpened(b) => {
                let seq = self.next_seq;
                self.next_seq += 1;
                // A new buffer has nothing older to fetch.
                let state = BufferState::from_buffer(b, seq, 0, true, self.max_lines());
                out.push(Delta::BufferOpened { buffer: Box::new(state.snapshot()) });
                self.buffers.insert(b.id, state);
                out.push(Delta::BufferOrder { ids: self.buffer_ids() });
            }
            // WeeChat's own input line changed (one event per key typed in its terminal
            // interface): only those two fields change, so the title is not parsed again.
            Event::BufferChanged { change: BufferChange::InputTextChanged | BufferChange::InputCursorMoved, buffer } => {
                let Some(state) = self.buffers.get_mut(&buffer.id) else { return out };
                if state.meta.input == buffer.input && state.meta.input_position == buffer.input_position {
                    return out;
                }
                state.meta.input.clone_from(&buffer.input);
                state.meta.input_position = buffer.input_position;
                out.push(Delta::BufferUpdated { meta: Box::new(state.meta.clone()) });
            }
            Event::BufferChanged { change, buffer } => {
                let Some(state) = self.buffers.get_mut(&buffer.id) else { return out };
                let old_number = state.meta.number;
                state.meta = BufferMeta::from_buffer(buffer);
                state.weechat_last_read = buffer.last_read_line_id;
                if let Some(line) = self.local_read.as_ref().and_then(|l| l.get(&buffer.id)) {
                    state.meta.last_read_line_id = *line;
                }
                let renumbered = state.meta.number != old_number;
                out.push(Delta::BufferUpdated { meta: Box::new(state.meta.clone()) });
                // A change of type (formatted ↔ free) frees every line in WeeChat, with no
                // `buffer_cleared`; the new lines' ids start again below the old ones.
                if matches!(change, BufferChange::Cleared | BufferChange::TypeChanged) {
                    state.lines.clear();
                    state.has_more = false;
                    out.push(Delta::LinesCleared { buffer_id: buffer.id });
                }
                if renumbered || matches!(change, BufferChange::Moved | BufferChange::Merged | BufferChange::Unmerged) {
                    out.push(Delta::BufferOrder { ids: self.buffer_ids() });
                }
            }
            Event::BufferClosing(_) => {}
            Event::BufferClosed { buffer_id } => {
                if self.buffers.remove(buffer_id).is_some() {
                    out.push(Delta::BufferClosed { buffer_id: *buffer_id });
                }
            }
            Event::LineAdded { buffer_id, line } => {
                let max_lines = self.max_lines();
                let Some(state) = self.buffers.get_mut(buffer_id) else { return out };
                // Line ids increase within a formatted buffer: one not above the newest held
                // was handled already (lines fetched after subscribing, at the initial sync, can
                // include lines whose events are still queued) or trimmed since.
                if state.lines.back().is_some_and(|l| l.id >= line.id) {
                    // In a free buffer the id is the line's `y`: a line printed again at a `y`
                    // replaces it (as /list, fset and /script redraw a row), and WeeChat sends it
                    // again with the same id.
                    if state.meta.free {
                        out.extend(state.redraw(*buffer_id, LineView::from_line(line)));
                    }
                    return out;
                }
                let view = LineView::from_line(line);
                // Optimistic hotlist update; reconciled with GET /api/hotlist by the app. Not for
                // the buffer being read: its lines are read as they arrive.
                if view.displayed && !view.self_msg && (0..4).contains(&view.notify_level) && !self.focused.contains(buffer_id) {
                    state.hotlist.counts[view.notify_level as usize] += 1;
                    out.push(Delta::Hotlist { buffer_id: *buffer_id, hotlist: state.hotlist });
                }
                state.lines.push_back(view.clone());
                out.push(Delta::LineAdded { buffer_id: *buffer_id, line: Box::new(view) });
                if state.lines.len() > max_lines {
                    let excess = state.lines.len() - max_lines;
                    state.lines.drain(..excess);
                    state.has_more = true;
                    let before_id = state.lines.front().map_or(0, |l| l.id);
                    out.push(Delta::LinesTrimmed { buffer_id: *buffer_id, before_id });
                }
            }
            Event::LineDataChanged { buffer_id, line } => {
                let Some(state) = self.buffers.get_mut(buffer_id) else { return out };
                let view = LineView::from_line(line);
                if let Some(slot) = state.lines.iter_mut().find(|l| l.id == view.id) {
                    *slot = view.clone();
                    out.push(Delta::LineUpdated { buffer_id: *buffer_id, line: Box::new(view) });
                }
            }
            Event::NickGroupAdded { buffer_id, group } | Event::NickGroupChanged { buffer_id, group } => {
                // A buffer not loaded gets its whole nicklist with its lines.
                let Some(state) = self.buffers.get_mut(buffer_id).filter(|s| s.loaded) else { return out };
                let view = NickGroupView::from_group(group);
                state.nicklist.upsert_group(view.clone());
                out.push(Delta::NickGroupUpsert { buffer_id: *buffer_id, group: view });
            }
            Event::NickGroupRemoving { buffer_id, group } => {
                let Some(state) = self.buffers.get_mut(buffer_id).filter(|s| s.loaded) else { return out };
                state.nicklist.remove_group(group.id);
                out.push(Delta::NickGroupRemoved { buffer_id: *buffer_id, group_id: group.id });
            }
            Event::NickAdded { buffer_id, nick } | Event::NickChanged { buffer_id, nick } => {
                let Some(state) = self.buffers.get_mut(buffer_id).filter(|s| s.loaded) else { return out };
                let view = NickView::from_nick(nick);
                state.nicklist.upsert(view.clone());
                out.push(Delta::NickUpsert { buffer_id: *buffer_id, nick: view });
            }
            Event::NickRemoving { buffer_id, nick } => {
                let Some(state) = self.buffers.get_mut(buffer_id).filter(|s| s.loaded) else { return out };
                state.nicklist.remove(nick.id);
                out.push(Delta::NickRemoved { buffer_id: *buffer_id, nick_id: nick.id });
            }
            Event::Upgrade | Event::UpgradeEnded | Event::Quit | Event::Unknown { .. } => {}
        }
        out
    }

    /// Replace hotlist counts with the server's view. Returns deltas for changed buffers.
    /// Buffers read locally (sync off) count only the lines after the local read instead,
    /// so WeeChat's unchanged hotlist does not bring back what was read in Blether.
    pub fn set_hotlist(&mut self, entries: &[HotlistEntry]) -> Vec<Delta> {
        let mut new: HashMap<BufferId, Hotlist> = HashMap::new();
        for e in entries {
            new.insert(e.buffer_id, Hotlist { counts: e.count });
        }
        let local = self.local_read.as_ref();
        let mut out = Vec::new();
        for (id, state) in &mut self.buffers {
            let h = match local.and_then(|l| l.get(id)) {
                Some(line) if state.loaded => state.counts_after(*line),
                // Not loaded yet: WeeChat's counts until its lines are known.
                _ => new.get(id).copied().unwrap_or_default(),
            };
            if h != state.hotlist {
                state.hotlist = h;
                out.push(Delta::Hotlist { buffer_id: *id, hotlist: h });
            }
        }
        out
    }

    /// Keep read state in Blether only (`true`, read-state sync off) or follow WeeChat's
    /// (`false`). Turning local mode off restores WeeChat's read markers.
    pub fn set_local_read(&mut self, local: bool) -> Vec<Delta> {
        if local == self.local_read.is_some() {
            return vec![];
        }
        let mut out = vec![];
        if local {
            self.local_read = Some(HashMap::new());
        } else if let Some(old) = self.local_read.take() {
            for id in old.keys() {
                if let Some(b) = self.buffers.get_mut(id)
                    && b.meta.last_read_line_id != b.weechat_last_read
                {
                    b.meta.last_read_line_id = b.weechat_last_read;
                    out.push(Delta::BufferUpdated { meta: Box::new(b.meta.clone()) });
                }
            }
        }
        out
    }

    /// The buffers being read, if any (see [`Model::apply`]'s `LineAdded`).
    pub fn set_focused(&mut self, ids: &[BufferId]) {
        self.focused = ids.to_vec();
    }

    pub fn local_read_mode(&self) -> bool {
        self.local_read.is_some()
    }

    /// Mark a buffer read in Blether only (local mode): clears its counts and moves its read
    /// marker to the last line. Does nothing unless local mode is on.
    pub fn mark_read_local(&mut self, id: BufferId) -> Vec<Delta> {
        let (Some(local), Some(b)) = (self.local_read.as_mut(), self.buffers.get_mut(&id)) else { return vec![] };
        let last = b.lines.back().map_or(b.meta.last_read_line_id, |l| l.id);
        local.insert(id, last);
        let mut out = vec![];
        if !b.hotlist.is_empty() {
            b.hotlist = Hotlist::default();
            out.push(Delta::Hotlist { buffer_id: id, hotlist: b.hotlist });
        }
        if b.meta.last_read_line_id != last {
            b.meta.last_read_line_id = last;
            out.push(Delta::BufferUpdated { meta: Box::new(b.meta.clone()) });
        }
        out
    }

    /// Clear every buffer's counts (mark all as read); in local mode also record the reads.
    pub fn clear_all_hotlists(&mut self) -> Vec<Delta> {
        let ids = self.buffer_ids();
        if self.local_read.is_some() {
            return ids.into_iter().flat_map(|id| self.mark_read_local(id)).collect();
        }
        ids.into_iter().filter_map(|id| self.clear_hotlist(id)).collect()
    }

    /// Clear a buffer's hotlist locally (the app also tells WeeChat).
    pub fn clear_hotlist(&mut self, id: BufferId) -> Option<Delta> {
        let state = self.buffers.get_mut(&id)?;
        if state.hotlist.is_empty() {
            return None;
        }
        state.hotlist = Hotlist::default();
        Some(Delta::Hotlist { buffer_id: id, hotlist: state.hotlist })
    }

    /// A free buffer's lines fetched again (`requested`: the count asked for). WeeChat sends no
    /// event when a row is cleared or the last one freed: these replace the lines held.
    /// `BufferLoaded` if anything changed; `None` for a buffer not loaded, or not free.
    pub fn replace_lines(&mut self, id: BufferId, fetched: &[Line], requested: i32) -> Option<Delta> {
        let max_lines = self.max_lines();
        let state = self.buffers.get_mut(&id).filter(|s| s.loaded && s.meta.free)?;
        let lines: VecDeque<LineView> = fetched[fetched.len().saturating_sub(max_lines)..].iter().map(LineView::from_line).collect();
        if lines == state.lines {
            return None;
        }
        state.lines = lines;
        state.has_more = fetched.len() > max_lines || requested != 0 && fetched.len() >= requested.unsigned_abs() as usize;
        Some(Delta::BufferLoaded { buffer: Box::new(state.snapshot()) })
    }

    /// The numbers WeeChat gives the buffers now, from a fresh list: closing a buffer lowers
    /// the numbers of those after it with no event. A `BufferUpdated` for each that changed,
    /// then the new order.
    pub fn set_numbers(&mut self, listed: &[Buffer]) -> Vec<Delta> {
        let mut out = Vec::new();
        for b in listed {
            if let Some(state) = self.buffers.get_mut(&b.id)
                && state.meta.number != b.number
            {
                state.meta.number = b.number;
                out.push(Delta::BufferUpdated { meta: Box::new(state.meta.clone()) });
            }
        }
        if !out.is_empty() {
            out.push(Delta::BufferOrder { ids: self.buffer_ids() });
        }
        out
    }

    /// Whether a buffer's lines and nicklist were fetched (unknown buffers count as loaded:
    /// there is nothing to fetch).
    pub fn is_loaded(&self, id: BufferId) -> bool {
        self.buffers.get(&id).is_none_or(|b| b.loaded)
    }

    /// Fill a buffer synced without lines with `full` (`GET /api/buffers/{id}?lines=N` with
    /// nicks; `requested` = N): its lines, followed by the lines added since that the fetch
    /// did not include, and its nicklist. `None` if the buffer is unknown or already loaded.
    pub fn load_buffer(&mut self, full: &Buffer, requested: i32) -> Option<Delta> {
        let max_lines = self.max_lines();
        let state = self.buffers.get_mut(&full.id).filter(|s| !s.loaded)?;
        let mut lines: VecDeque<LineView> = full.lines.iter().flatten().map(LineView::from_line).collect();
        state.has_more = requested != 0 && lines.len() >= requested.unsigned_abs() as usize;
        let newest = lines.back().map(|l| l.id);
        lines.extend(state.lines.drain(..).filter(|l| newest.is_none_or(|n| l.id > n)));
        if lines.len() > max_lines {
            lines.drain(..lines.len() - max_lines);
            state.has_more = true;
        }
        state.lines = lines;
        state.nicklist = Nicks::new(full.nicklist_root.as_ref().map(Nicklist::from_root).unwrap_or_default());
        state.loaded = true;
        if let Some(line) = self.local_read.as_ref().and_then(|l| l.get(&full.id)) {
            state.hotlist = state.counts_after(*line);
        }
        Some(Delta::BufferLoaded { buffer: Box::new(state.snapshot()) })
    }

    /// Id and date (ms) of the oldest line loaded.
    pub fn oldest(&self, id: BufferId) -> Option<(LineId, i64)> {
        self.buffers.get(&id)?.lines.front().map(|l| (l.id, l.date))
    }

    /// Whether older lines may exist (WeeChat's or another source's).
    pub fn has_more(&self, id: BufferId) -> bool {
        self.buffers.get(&id).is_some_and(|b| b.has_more)
    }

    /// Say whether older lines may exist, as a `LinesPrepended` without lines.
    pub fn set_has_more(&mut self, id: BufferId, has_more: bool) -> Option<Delta> {
        let state = self.buffers.get_mut(&id)?;
        state.has_more = has_more;
        Some(Delta::LinesPrepended { buffer_id: id, lines: vec![], has_more })
    }

    /// Put lines from elsewhere (the local history), all older than those loaded, oldest
    /// first, before the loaded ones.
    pub fn prepend_views(&mut self, id: BufferId, lines: Vec<LineView>, has_more: bool) -> Option<Delta> {
        let state = self.buffers.get_mut(&id)?;
        state.has_more = has_more;
        for l in lines.iter().rev() {
            state.lines.push_front(l.clone());
        }
        Some(Delta::LinesPrepended { buffer_id: id, lines, has_more })
    }

    /// Mark the gap filled since the last visit.
    pub fn set_away(&mut self, id: BufferId, away: Away) -> Option<Delta> {
        let state = self.buffers.get_mut(&id)?;
        state.away = Some(away);
        Some(Delta::BufferAway { buffer_id: id, away })
    }

    /// Merge older lines fetched with `GET /lines?lines=-N` (`requested` = N).
    pub fn prepend_lines(&mut self, id: BufferId, fetched: &[Line], requested: usize) -> Option<Delta> {
        let state = self.buffers.get_mut(&id)?;
        let oldest = state.lines.front().map(|l| l.id);
        let older: Vec<LineView> = fetched
            .iter()
            .filter(|l| oldest.is_none_or(|o| l.id < o))
            .map(LineView::from_line)
            .collect();
        state.has_more = fetched.len() >= requested;
        for l in older.iter().rev() {
            state.lines.push_front(l.clone());
        }
        Some(Delta::LinesPrepended { buffer_id: id, lines: older, has_more: state.has_more })
    }
}

fn upsert<T, K: PartialEq>(v: &mut Vec<T>, item: T, key: impl Fn(&T) -> K) {
    let k = key(&item);
    match v.iter_mut().find(|x| key(x) == k) {
        Some(slot) => *slot = item,
        None => v.push(item),
    }
}

#[cfg(test)]
mod tests {
    use super::*;


    #[test]
    fn nicks_join_change_and_leave_by_id() {
        let nick = |id: NickId, group_id: NickId, name: &str| NickView { id, group_id, name: name.into(), prefix: String::new(), prefix_color: None, color: None, visible: true };
        let mut n = Nicks::new(Nicklist { groups: vec![], nicks: vec![nick(1, 10, "a"), nick(2, 10, "b"), nick(3, 20, "c")] });
        n.upsert(nick(4, 20, "d"));
        n.upsert(nick(2, 10, "b2"));
        n.remove(1);
        n.remove(1);
        fn names(n: &Nicks) -> Vec<&str> {
            let mut v: Vec<&str> = n.list.nicks.iter().map(|x| x.name.as_str()).collect();
            v.sort_unstable();
            v
        }
        assert_eq!(names(&n), ["b2", "c", "d"]);
        // Every position still right after a removal moved the last one.
        assert!(n.list.nicks.iter().enumerate().all(|(i, x)| n.at[&x.id] == i));
        assert_eq!(n.at.len(), 3);
        n.remove_group(20);
        assert_eq!(names(&n), ["b2"]);
        n.upsert(nick(3, 10, "c"));
        n.remove(2);
        assert_eq!(names(&n), ["c"]);
        assert_eq!(n.at[&3], 0);
    }

    fn buffer(id: BufferId, name: &str) -> Buffer {
        Buffer { id, name: name.into(), lines: Some(vec![]), ..Buffer::default() }
    }

    /// A message from someone else (notify level 1: counts in the hotlist).
    fn message(buffer_id: BufferId, id: LineId) -> Event {
        let line = Line { id, notify_level: 1, tags: vec!["irc_privmsg".into(), "notify_message".into(), "nick_x".into()], message: format!("line {id}"), ..Line::default() };
        Event::LineAdded { buffer_id, line: Box::new(line) }
    }

    fn hotlist_deltas(deltas: &[Delta], id: BufferId) -> usize {
        deltas.iter().filter(|d| matches!(d, Delta::Hotlist { buffer_id, .. } if *buffer_id == id)).count()
    }

    /// A buffer that comes with more lines than the model keeps (a free buffer opened with
    /// all of them) keeps the newest, with more to load.
    #[test]
    fn buffers_arriving_with_too_many_lines_keep_the_newest() {
        let mut big = buffer(1, "core.big");
        big.kind = BufferType::Free;
        big.lines = Some((0..10).map(|id| Line { id, y: id as i32, ..Line::default() }).collect());
        let mut model = Model::with_max_lines(4);
        model.reset(None, &[big.clone()], &[], -300);
        assert_eq!(model.lines(1).iter().map(|l| l.id).collect::<Vec<_>>(), [6, 7, 8, 9]);
        assert!(model.has_more(1));
        big.id = 2;
        model.apply(&Event::BufferOpened(Box::new(big)));
        assert_eq!(model.line_count(2), 4);
        assert!(model.has_more(2));
    }

    /// The relay plugin's buffers are left out, at a sync and when opened.
    #[test]
    fn relay_plugin_buffers_are_left_out() {
        let mut list = buffer(1, "relay.relay.list");
        list.local_variables.insert("plugin".into(), "relay".into());
        let mut model = Model::new();
        model.reset(None, &[list.clone(), buffer(2, "core.weechat")], &[HotlistEntry { buffer_id: 1, count: [0, 0, 1, 0], ..HotlistEntry::default() }], 0);
        assert_eq!(model.buffer_ids(), [2]);
        assert!(model.total_unread().is_empty());
        list.id = 3;
        assert!(model.apply(&Event::BufferOpened(Box::new(list))).is_empty());
        assert!(model.apply(&message(3, 1)).is_empty());
        assert_eq!(model.buffer_ids(), [2]);
    }

    /// In a free buffer a line printed at a `y` that is held replaces it (once), one between
    /// held lines takes its place, and one older than all of them stays out.
    #[test]
    fn free_buffer_lines_printed_again_replace_the_line_at_their_y() {
        let row = |id: LineId, text: &str| Event::LineAdded { buffer_id: 1, line: Box::new(Line { id, y: id as i32, message: text.into(), ..Line::default() }) };
        let mut fb = buffer(1, "core.fb");
        fb.kind = BufferType::Free;
        let mut model = Model::new();
        model.reset(None, &[fb], &[], 0);
        for (id, text) in [(2, "two"), (4, "four"), (6, "six")] {
            model.apply(&row(id, text));
        }
        let texts = |m: &Model| m.lines(1).iter().map(|l| l.plain_text()).collect::<Vec<_>>();
        let deltas = model.apply(&row(4, "FOUR"));
        assert!(matches!(&deltas[..], [Delta::LineUpdated { line, .. }] if line.plain_text() == "FOUR"), "{deltas:?}");
        assert!(model.apply(&row(4, "FOUR")).is_empty(), "the same line again changes nothing");
        assert!(matches!(&model.apply(&row(5, "five"))[..], [Delta::BufferLoaded { .. }]));
        assert!(model.apply(&row(1, "one")).is_empty());
        assert_eq!(texts(&model), ["two", "FOUR", "five", "six"]);
        assert_eq!(model.hotlist(1).counts, [3, 0, 0, 0], "the three new lines; a redraw is not unread");
    }

    /// A buffer turned free (or back) loses its lines, as in WeeChat; the new ones are kept.
    #[test]
    fn a_change_of_type_clears_the_lines() {
        let mut model = Model::new();
        model.reset(None, &[buffer(1, "core.tb")], &[], 0);
        model.apply(&message(1, 10));
        let mut free = buffer(1, "core.tb");
        free.kind = BufferType::Free;
        free.lines = None;
        let deltas = model.apply(&Event::BufferChanged { change: BufferChange::TypeChanged, buffer: Box::new(free) });
        assert!(deltas.iter().any(|d| matches!(d, Delta::LinesCleared { buffer_id: 1 })), "{deltas:?}");
        model.apply(&message(1, 0));
        assert_eq!(model.lines(1).iter().map(|l| l.id).collect::<Vec<_>>(), [0]);
    }

    /// A free buffer fetched again takes the lines WeeChat holds now; a formatted one is left
    /// alone. Numbers follow a fresh list.
    #[test]
    fn free_buffers_refetched_and_numbers_relisted() {
        let row = |id: LineId, text: &str| Line { id, y: id as i32, message: text.into(), ..Line::default() };
        let mut fb = buffer(1, "core.fb");
        fb.kind = BufferType::Free;
        fb.number = 2;
        fb.lines = Some(vec![row(0, "zero"), row(1, "one"), row(2, "two")]);
        let mut model = Model::new();
        model.reset(None, &[fb.clone(), Buffer { number: 3, ..buffer(2, "core.b") }], &[], -300);
        let now = [row(0, ""), row(1, "one")];
        assert!(matches!(model.replace_lines(1, &now, -300), Some(Delta::BufferLoaded { .. })));
        assert_eq!(model.lines(1).iter().map(|l| l.plain_text()).collect::<Vec<_>>(), ["", "one"]);
        assert!(model.replace_lines(1, &now, -300).is_none(), "unchanged");
        assert!(model.replace_lines(2, &now, -300).is_none(), "not free");

        let relisted = [Buffer { number: 1, ..buffer(1, "core.fb") }, Buffer { number: 3, ..buffer(2, "core.b") }];
        let deltas = model.set_numbers(&relisted);
        assert!(matches!(&deltas[..], [Delta::BufferUpdated { meta }, Delta::BufferOrder { .. }] if meta.id == 1 && meta.number == 1), "{deltas:?}");
        assert!(model.set_numbers(&relisted).is_empty());
    }

    #[test]
    fn lines_in_the_focused_buffer_do_not_count() {
        let mut model = Model::new();
        model.reset(None, &[buffer(1, "core.a"), buffer(2, "core.b")], &[], 0);
        model.set_focused(&[1]);

        let deltas = model.apply(&message(1, 10));
        assert_eq!(hotlist_deltas(&deltas, 1), 0, "{deltas:?}");
        assert!(deltas.iter().any(|d| matches!(d, Delta::LineAdded { buffer_id: 1, .. })));
        assert!(model.hotlist(1).is_empty());

        // Another buffer counts as before.
        let deltas = model.apply(&message(2, 11));
        assert_eq!(hotlist_deltas(&deltas, 2), 1);
        assert_eq!(model.hotlist(2).counts, [0, 1, 0, 0]);
    }

    #[test]
    fn lines_count_again_once_the_buffer_is_not_focused() {
        let mut model = Model::new();
        model.reset(None, &[buffer(1, "core.a")], &[], 0);
        model.set_focused(&[1]);
        model.apply(&message(1, 10));
        model.set_focused(&[]);
        let deltas = model.apply(&message(1, 11));
        assert_eq!(hotlist_deltas(&deltas, 1), 1);
        assert_eq!(model.hotlist(1).counts, [0, 1, 0, 0]);
    }

    #[test]
    fn input_events_change_only_the_input() {
        let mut model = Model::new();
        let mut b = buffer(1, "irc.libera.#rust");
        b.title = "\u{19}F05old title".into();
        model.reset(None, &[b.clone()], &[], 0);
        let title = model.buffers[&1].meta.title.clone();
        // The event's buffer has another title: an input event does not apply it.
        let changed = Buffer { title: "new title".into(), input: "hel".into(), input_position: 3, ..b.clone() };
        let deltas = model.apply(&Event::BufferChanged { change: BufferChange::InputTextChanged, buffer: Box::new(changed.clone()) });
        let [Delta::BufferUpdated { meta }] = deltas.as_slice() else { panic!("{deltas:?}") };
        assert_eq!((meta.input.as_str(), meta.input_position), ("hel", 3));
        assert_eq!(meta.title, title);
        // The same input again: nothing to tell.
        let again = model.apply(&Event::BufferChanged { change: BufferChange::InputCursorMoved, buffer: Box::new(changed) });
        assert!(again.is_empty(), "{again:?}");
    }

    #[test]
    fn lines_in_both_panes_of_a_split_view_do_not_count() {
        let mut model = Model::new();
        model.reset(None, &[buffer(1, "core.a"), buffer(2, "core.b"), buffer(3, "core.c")], &[], 0);
        model.set_focused(&[1, 2]);
        assert_eq!(hotlist_deltas(&model.apply(&message(1, 10)), 1), 0);
        assert_eq!(hotlist_deltas(&model.apply(&message(2, 11)), 2), 0);
        assert_eq!(hotlist_deltas(&model.apply(&message(3, 12)), 3), 1);
    }
}
