//! Several connections at once: one [`Core`] per open profile, and the ids the page knows
//! their buffers by.
//!
//! Each core reports through a [`ConnShell`], which tags what it sends with its profile and
//! gives its buffers app-wide ids ([`Ids`]): two WeeChats can use the same buffer id. The
//! window layer is the [`Hub`] they all report to.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;
use parking_lot::Mutex;

use futures_util::future::join_all;
use weechat_api::BufferId;
use weechat_model::{Delta, Hotlist};

use crate::core::{Alert, Core, Mention, SearchQuery, SearchResults, Shell, UiEvent};
use crate::settings::{NotifyOverride, Prefs};

/// What the cores report to: the window layer.
pub trait Hub: Send + Sync + 'static {
    /// An event for the page, about a connection (`profile_id`) or about the app (`None`).
    fn send(&self, profile_id: Option<&str>, event: UiEvent);
    /// A highlight or private message to tell about (its `buffer_id` is app-wide).
    fn alert(&self, alert: Alert);
    /// The unread total of every connection, added up.
    fn unread_changed(&self, total: Hotlist);
    fn mention(&self, _mention: Mention) {}
    fn alerted_until(&self, _profile_id: &str) -> Option<i64> {
        None
    }
    fn set_alerted_until(&self, _profile_id: &str, _date: i64) {}
    fn ssh_secret_saved(&self, _profile_id: &str, _saved: bool) {}
    fn secure_passphrase_saved(&self, _profile_id: &str, _saved: bool) {}
    fn keep_password(&self, _profile_id: &str, _password: String, _remember: bool) {}
}

/// The app-wide ids of the connections' buffers.
///
/// A buffer keeps WeeChat's id unless another connection's buffer has it already; then it gets
/// a small one of Blether's own. With one connection, the page sees WeeChat's ids, as before
/// (Android's notifications keep them across a restart of the process).
///
/// An id is never given to another buffer while Blether runs, closed or not: a notification of
/// a closed connection's buffer must not reach (or Reply to) the buffer of another that took
/// its id. A buffer that comes back (a reconnect) gets the id it had.
#[derive(Default)]
pub struct Ids {
    to_local: HashMap<BufferId, (String, BufferId)>,
    to_global: HashMap<(String, BufferId), BufferId>,
    /// Every id given out in this run, and to which buffer; never forgotten.
    issued: HashMap<BufferId, (String, BufferId)>,
    /// The same, by buffer.
    issued_to: HashMap<(String, BufferId), BufferId>,
    spare: BufferId,
}

impl Ids {
    /// The app-wide id of a connection's buffer, given one if it has none yet.
    pub fn global(&mut self, profile: &str, local: BufferId) -> BufferId {
        let key = (profile.to_owned(), local);
        if let Some(g) = self.to_global.get(&key) {
            return *g;
        }
        let g = if let Some(g) = self.issued_to.get(&key) {
            *g
        } else if local > 0 && !self.issued.contains_key(&local) {
            local
        } else {
            loop {
                self.spare += 1;
                if !self.issued.contains_key(&self.spare) {
                    break self.spare;
                }
            }
        };
        self.to_local.insert(g, key.clone());
        self.to_global.insert(key.clone(), g);
        self.issued.insert(g, key.clone());
        self.issued_to.insert(key, g);
        g
    }

    #[cfg(any(mobile, test))]
    /// The app-wide id of a connection's buffer known now; none is given out.
    pub fn find(&self, profile: &str, local: BufferId) -> Option<BufferId> {
        self.to_global.get(&(profile.to_owned(), local)).copied()
    }

    /// The connection and WeeChat id of an app-wide id.
    pub fn local(&self, global: BufferId) -> Option<(&str, BufferId)> {
        self.to_local.get(&global).map(|(p, l)| (p.as_str(), *l))
    }

    /// Forget a connection's buffers but `keep` (WeeChat ids).
    pub fn retain(&mut self, profile: &str, keep: &HashSet<BufferId>) {
        self.to_local.retain(|_, (p, l)| p != profile || keep.contains(l));
        self.to_global.retain(|(p, l), _| p != profile || keep.contains(l));
    }

    /// Give a connection's deltas app-wide ids. A reset forgets the buffers it does not list
    /// (WeeChat restarted: their ids are gone).
    pub fn map_deltas(&mut self, profile: &str, deltas: &mut [Delta]) {
        for d in deltas {
            if let Delta::Reset { buffers, .. } = d {
                let keep: HashSet<BufferId> = buffers.iter().map(|b| b.meta.id).collect();
                self.retain(profile, &keep);
            }
            d.map_buffer_ids(|id| self.global(profile, id));
        }
    }
}

/// What the connections share: the ids, and each one's unread total.
#[derive(Default)]
struct Shared {
    ids: Mutex<Ids>,
    totals: Mutex<BTreeMap<String, Hotlist>>,
}

impl Shared {
    fn total(&self) -> Hotlist {
        let mut sum = Hotlist::default();
        for t in self.totals.lock().values() {
            for i in 0..4 {
                sum.counts[i] += t.counts[i];
            }
        }
        sum
    }
}

/// The [`Shell`] of one connection's core.
struct ConnShell {
    profile: String,
    hub: Arc<dyn Hub>,
    shared: Arc<Shared>,
}

impl ConnShell {
    fn global(&self, local: BufferId) -> BufferId {
        self.shared.ids.lock().global(&self.profile, local)
    }
}

impl Shell for ConnShell {
    fn emit(&self, mut event: UiEvent) {
        match &mut event {
            UiEvent::Deltas { deltas } => self.shared.ids.lock().map_deltas(&self.profile, deltas),
            UiEvent::OpenBuffer { buffer_id, .. } | UiEvent::MarkRead { buffer_id } => *buffer_id = self.global(*buffer_id),
            _ => {}
        }
        self.hub.send(Some(&self.profile), event);
    }

    fn alert(&self, mut alert: Alert) {
        alert.buffer_id = self.global(alert.buffer_id);
        self.hub.alert(alert);
    }

    fn unread_changed(&self, total: Hotlist) {
        self.shared.totals.lock().insert(self.profile.clone(), total);
        self.hub.unread_changed(self.shared.total());
    }

    fn mention(&self, mention: Mention) {
        self.hub.mention(mention);
    }

    fn alerted_until(&self, profile_id: &str) -> Option<i64> {
        self.hub.alerted_until(profile_id)
    }

    fn set_alerted_until(&self, profile_id: &str, date: i64) {
        self.hub.set_alerted_until(profile_id, date);
    }

    fn ssh_secret_saved(&self, profile_id: &str, saved: bool) {
        self.hub.ssh_secret_saved(profile_id, saved);
    }

    fn secure_passphrase_saved(&self, profile_id: &str, saved: bool) {
        self.hub.secure_passphrase_saved(profile_id, saved);
    }

    fn keep_password(&self, profile_id: &str, password: String, remember: bool) {
        self.hub.keep_password(profile_id, password, remember);
    }
}

/// The settings every core reads, kept for the cores made later.
struct Config {
    prefs: Prefs,
    watch: HashMap<String, Vec<String>>,
    notify_overrides: HashMap<String, HashMap<String, NotifyOverride>>,
    off_screen: bool,
}

/// The open connections, by profile, in the order they were opened.
pub struct Connections {
    hub: Arc<dyn Hub>,
    shared: Arc<Shared>,
    cores: Mutex<Vec<(String, Arc<Core>)>>,
    /// Profiles being closed: each until its sender is dropped, when the close is over.
    closing: Mutex<HashMap<String, tokio::sync::watch::Receiver<()>>>,
    config: Mutex<Config>,
}

/// A profile being closed, while it lives ([`Connections::close`]).
#[doc(hidden)]
pub struct Closing<'a> {
    conns: &'a Connections,
    profile_id: String,
    _done: tokio::sync::watch::Sender<()>,
}

impl Drop for Closing<'_> {
    fn drop(&mut self) {
        // Only its own: a second close of the profile, begun meanwhile, keeps its mark.
        let mut closing = self.conns.closing.lock();
        if closing.get(&self.profile_id).is_some_and(|r| r.same_channel(&self._done.subscribe())) {
            closing.remove(&self.profile_id);
        }
    }
}

impl Connections {
    pub fn new(hub: Arc<dyn Hub>, prefs: Prefs) -> Arc<Connections> {
        Arc::new(Connections {
            hub,
            shared: Arc::default(),
            cores: Mutex::new(Vec::new()),
            closing: Mutex::default(),
            config: Mutex::new(Config { prefs, watch: HashMap::new(), notify_overrides: HashMap::new(), off_screen: false }),
        })
    }

    /// The core of an open profile.
    pub fn get(&self, profile_id: &str) -> Option<Arc<Core>> {
        self.cores.lock().iter().find(|(p, _)| p == profile_id).map(|(_, c)| c.clone())
    }

    /// The core of a profile, made (with the current settings) if it is not open yet.
    pub fn open(&self, profile_id: &str) -> Arc<Core> {
        let mut cores = self.cores.lock();
        if let Some((_, c)) = cores.iter().find(|(p, _)| p == profile_id) {
            return c.clone();
        }
        let shell = ConnShell { profile: profile_id.to_owned(), hub: self.hub.clone(), shared: self.shared.clone() };
        let config = self.config.lock();
        let core = Core::new(Arc::new(shell), config.prefs.clone());
        core.set_watch(config.watch.clone());
        core.set_notify_overrides(config.notify_overrides.clone());
        core.mark_off_screen(config.off_screen);
        cores.push((profile_id.to_owned(), core.clone()));
        core
    }

    /// The core of a profile to connect, as [`open`](Self::open), once a close of it under way
    /// is over: a connect asked for then (a disconnect, and Save and connect at once) would get
    /// the core being closed, which never connects.
    pub async fn open_when_closed(&self, profile_id: &str) -> Arc<Core> {
        loop {
            let Some(mut done) = self.closing.lock().get(profile_id).cloned() else {
                return self.open(profile_id);
            };
            // Over when its sender is dropped (at once, if it already was).
            while done.changed().await.is_ok() {}
        }
    }

    /// Mark a profile as being closed until the guard is dropped (public for tests).
    #[doc(hidden)]
    pub fn closing(&self, profile_id: &str) -> Closing<'_> {
        let (done, waiting) = tokio::sync::watch::channel(());
        self.closing.lock().insert(profile_id.to_owned(), waiting);
        Closing { conns: self, profile_id: profile_id.to_owned(), _done: done }
    }

    /// Disconnect a profile and close its connection: the page drops its buffers.
    pub async fn close(&self, profile_id: &str) {
        let Some(core) = self.get(profile_id) else { return };
        let _closing = self.closing(profile_id);
        // For good: a connect of it still on its way (reading a password) never connects.
        core.close().await;
        self.cores.lock().retain(|(p, _)| p != profile_id);
        self.shared.ids.lock().retain(profile_id, &HashSet::new());
        let had = self.shared.totals.lock().remove(profile_id).is_some();
        if had {
            self.hub.unread_changed(self.shared.total());
        }
        // Idle, with no profile: the connection is gone (a disconnect that had nothing to
        // drop says nothing itself).
        self.hub.send(Some(profile_id), UiEvent::Status { status: crate::core::Status::default() });
    }

    /// Every open connection: (profile id, core), in the order they were opened.
    pub fn all(&self) -> Vec<(String, Arc<Core>)> {
        self.cores.lock().clone()
    }

    /// Every open connection's core.
    pub fn cores(&self) -> Vec<Arc<Core>> {
        self.cores.lock().iter().map(|(_, c)| c.clone()).collect()
    }

    /// Profiles open.
    pub fn ids(&self) -> Vec<String> {
        self.cores.lock().iter().map(|(p, _)| p.clone()).collect()
    }

    /// The core and WeeChat id of a buffer, by the id the page knows it by.
    pub fn resolve(&self, buffer_id: BufferId) -> Result<(Arc<Core>, BufferId), String> {
        let (profile, local) = {
            let ids = self.shared.ids.lock();
            let (p, l) = ids.local(buffer_id).ok_or("unknown buffer")?;
            (p.to_owned(), l)
        };
        let core = self.get(&profile).ok_or("not connected")?;
        Ok((core, local))
    }

    #[cfg(mobile)]
    /// The key a buffer's notification is known by ([`crate::read_notices::notice_key`]).
    pub fn notice_key(&self, buffer_id: BufferId) -> Option<String> {
        self.shared.ids.lock().local(buffer_id).map(|(p, l)| crate::read_notices::notice_key(p, l))
    }

    #[cfg(mobile)]
    /// The buffer (app-wide id) of a notification's key, if its connection knows it now.
    pub fn notice_buffer(&self, key: &str) -> Option<BufferId> {
        let (profile, local) = crate::read_notices::parse_notice_key(key)?;
        self.shared.ids.lock().find(profile, local)
    }

    #[cfg(mobile)]
    /// The buffer of a notification tapped: its id, given now if its connection is not up
    /// yet, so that it opens once it is.
    pub fn notice_buffer_to_open(&self, key: &str) -> Option<BufferId> {
        let (profile, local) = crate::read_notices::parse_notice_key(key)?;
        Some(self.global(profile, local))
    }

    #[cfg(mobile)]
    /// The connection and WeeChat id of a buffer (app-wide id).
    pub fn local(&self, buffer_id: BufferId) -> Option<(String, BufferId)> {
        self.shared.ids.lock().local(buffer_id).map(|(p, l)| (p.to_owned(), l))
    }

    /// The profile a buffer (app-wide id) belongs to.
    pub fn profile_of(&self, buffer_id: BufferId) -> Option<String> {
        self.shared.ids.lock().local(buffer_id).map(|(p, _)| p.to_owned())
    }

    /// The app-wide id of a connection's buffer.
    pub fn global(&self, profile_id: &str, local: BufferId) -> BufferId {
        self.shared.ids.lock().global(profile_id, local)
    }

    /// A connection's buffers as the page shows them (for a page that attaches).
    pub fn snapshot(&self, profile_id: &str, core: &Core) -> Delta {
        let mut d = core.snapshot();
        self.shared.ids.lock().map_deltas(profile_id, std::slice::from_mut(&mut d));
        d
    }

    pub fn set_prefs(&self, prefs: Prefs) {
        self.config.lock().prefs = prefs.clone();
        for core in self.cores() {
            core.set_prefs(prefs.clone());
        }
    }

    pub fn set_watch(&self, watch: HashMap<String, Vec<String>>) {
        self.config.lock().watch = watch.clone();
        for core in self.cores() {
            core.set_watch(watch.clone());
        }
    }

    pub fn set_notify_overrides(&self, overrides: HashMap<String, HashMap<String, NotifyOverride>>) {
        self.config.lock().notify_overrides = overrides.clone();
        for core in self.cores() {
            core.set_notify_overrides(overrides.clone());
        }
    }

    /// Re-send the unread total (after the indicators' settings changed).
    pub fn refresh_unread(&self) {
        self.hub.unread_changed(self.shared.total());
    }

    /// Off screen or back (Android): every connection, and those opened later.
    pub async fn set_off_screen(&self, off: bool) {
        self.config.lock().off_screen = off;
        join_all(self.cores().iter().map(|c| c.set_off_screen(off))).await;
    }

    /// Only the flag, for connections not made yet ([`Core::mark_off_screen`]).
    pub fn mark_off_screen(&self, off: bool) {
        self.config.lock().off_screen = off;
        for core in self.cores() {
            core.mark_off_screen(off);
        }
    }

    /// What the page shows (app-wide ids): each connection is told of the panes showing its
    /// buffers, and that nothing of it is shown otherwise.
    pub async fn set_view(&self, buffer: Option<BufferId>, beside: Option<BufferId>, focused: bool) {
        let (buffer, beside) = {
            let ids = self.shared.ids.lock();
            let at = |g: Option<BufferId>| g.and_then(|g| ids.local(g)).map(|(p, l)| (p.to_owned(), l));
            (at(buffer), at(beside))
        };
        let mine = |x: &Option<(String, BufferId)>, profile: &str| x.as_ref().filter(|(p, _)| p == profile).map(|(_, l)| *l);
        let views = self.all().into_iter().map(|(p, core)| {
            let (buffer, beside) = (mine(&buffer, &p), mine(&beside, &p));
            async move { core.set_view(buffer, beside, focused).await }
        });
        join_all(views).await;
    }

    /// Message search (G15) in buffers of any connections; hits newest first.
    pub async fn search(&self, buffer_ids: Vec<BufferId>, query: SearchQuery) -> Result<SearchResults, String> {
        let several = buffer_ids.len() > 1;
        let mut by_profile: BTreeMap<String, Vec<BufferId>> = BTreeMap::new();
        {
            let ids = self.shared.ids.lock();
            for g in buffer_ids {
                if let Some((p, l)) = ids.local(g) {
                    by_profile.entry(p.to_owned()).or_default().push(l);
                }
            }
        }
        let searches = by_profile.into_iter().filter_map(|(p, locals)| {
            let core = self.get(&p)?;
            let query = query.clone();
            let count = locals.len();
            Some(async move { (p, count, core.search(locals, query).await) })
        });
        let mut all = SearchResults { hits: Vec::new(), truncated: false, skipped: 0 };
        let (mut searched, mut failure) = (0, None);
        for (profile, count, result) in join_all(searches).await {
            // A connection that cannot be searched (offline, no history): the others are.
            let mut r = match result {
                Ok(r) => r,
                Err(e) => {
                    all.skipped += count;
                    failure.get_or_insert(e);
                    continue;
                }
            };
            searched += 1;
            all.skipped += r.skipped;
            for h in &mut r.hits {
                h.buffer_id = self.global(&profile, h.buffer_id);
            }
            all.truncated |= r.truncated;
            all.hits.append(&mut r.hits);
        }
        all.hits.sort_by_key(|h| std::cmp::Reverse(h.hit.date));
        let limit = if several { crate::core::SEARCH_LIMIT_ALL } else { crate::core::SEARCH_LIMIT_ONE };
        all.truncated |= all.hits.len() > limit;
        all.hits.truncate(limit);
        match failure {
            Some(e) if searched == 0 => Err(e),
            _ => Ok(all),
        }
    }

    /// Mark every buffer of every connection read.
    pub async fn mark_all_read(&self) -> Result<(), String> {
        let results = join_all(self.cores().into_iter().map(|c| async move { c.mark_all_read().await })).await;
        results.into_iter().collect()
    }

    /// A notification's Mark read (app-wide id).
    pub async fn mark_read_from_notification(&self, buffer_id: BufferId) {
        if let Ok((core, local)) = self.resolve(buffer_id) {
            core.mark_read_from_notification(local).await;
        }
    }

    /// Send text or a command to a buffer (app-wide id).
    pub async fn send_input(&self, buffer_id: BufferId, text: &str) -> Result<(), String> {
        let (core, local) = self.resolve(buffer_id)?;
        core.send_input(local, text).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_keep_weechats_unless_taken() {
        let mut ids = Ids::default();
        assert_eq!(ids.global("a", 1_700_000_000_000_001), 1_700_000_000_000_001);
        assert_eq!(ids.global("a", 1_700_000_000_000_001), 1_700_000_000_000_001, "the same buffer, the same id");
        // Another WeeChat with a buffer of the same id: one of Blether's own.
        let other = ids.global("b", 1_700_000_000_000_001);
        assert_ne!(other, 1_700_000_000_000_001);
        assert_eq!(ids.local(other), Some(("b", 1_700_000_000_000_001)));
        assert_eq!(ids.local(1_700_000_000_000_001), Some(("a", 1_700_000_000_000_001)));
        // Blether's own ids skip those a WeeChat uses.
        ids.global("c", other + 1);
        let next = ids.global("c", 1_700_000_000_000_001);
        assert!(next != other + 1 && next != other && next > 0, "{next}");
    }

    /// A notification of a closed connection's buffer must not reach the buffer of another that
    /// took its id: ids are never given to another buffer while Blether runs.
    #[test]
    fn a_closed_connections_ids_are_not_given_to_another() {
        let mut ids = Ids::default();
        assert_eq!(ids.global("b", 10), 10);
        ids.retain("b", &HashSet::new());
        assert_eq!(ids.local(10), None, "b's buffer is gone");
        let a = ids.global("a", 10);
        assert_ne!(a, 10, "a's buffer gets an id of its own");
        assert_eq!(ids.local(10), None, "b's old notification reaches nothing");
        assert_eq!(ids.local(a), Some(("a", 10)));
        // Its own id again when the same buffer comes back (a reconnect).
        ids.retain("a", &HashSet::new());
        assert_eq!(ids.global("a", 10), a);
        ids.retain("a", &HashSet::new());
        let mut fresh = Ids::default();
        fresh.global("b", 10);
        fresh.retain("b", &HashSet::new());
        assert_eq!(fresh.global("b", 10), 10, "b reconnected keeps WeeChat's id");
    }

    /// A notification names its buffer by connection and WeeChat's id, which outlast Blether's
    /// process; its app-wide id does not: two connections to one WeeChat get each other's ids
    /// when they connect in the other order.
    #[test]
    fn a_notification_reaches_its_buffer_after_a_restart() {
        let mut before = Ids::default();
        before.global("a", 5);
        let b_then = before.global("b", 5);
        let mut after = Ids::default();
        let b_now = after.global("b", 5);
        let a_now = after.global("a", 5);
        assert_eq!(a_now, b_then, "the app-wide id names another buffer now");
        assert_eq!(after.find("b", 5), Some(b_now));
        assert_eq!(after.find("c", 5), None, "an unknown buffer is not given an id");
        assert!(!after.issued_to.contains_key(&("c".to_owned(), 5)));
    }

    #[test]
    fn a_reset_forgets_the_buffers_it_does_not_list() {
        let mut ids = Ids::default();
        ids.global("a", 10);
        ids.global("a", 11);
        ids.global("b", 10);
        let buffer = weechat_api::Buffer { id: 11, name: "core.weechat".into(), lines: Some(vec![]), ..Default::default() };
        let reset = weechat_model::Model::default().reset(None, &[buffer], &[], 0);
        let mut deltas = vec![reset, Delta::BufferClosed { buffer_id: 11 }];
        ids.map_deltas("a", &mut deltas);
        let Delta::BufferClosed { buffer_id } = deltas[1] else { unreachable!() };
        assert_eq!(ids.local(buffer_id), Some(("a", 11)));
        assert!(!ids.to_global.contains_key(&("a".to_owned(), 10)), "a's buffer 10 is gone");
        let b = ids.to_global[&("b".to_owned(), 10)];
        assert_eq!(ids.local(b), Some(("b", 10)), "b's stays");
    }

    #[test]
    fn every_buffer_id_of_a_delta_is_mapped() {
        let buffer = weechat_api::Buffer { id: 5, name: "core.weechat".into(), lines: Some(vec![]), ..Default::default() };
        let mut d = weechat_model::Model::default().reset(None, &[buffer], &[], 0);
        d.map_buffer_ids(|id| id + 100);
        let Delta::Reset { buffers, .. } = d else { unreachable!() };
        assert_eq!(buffers[0].meta.id, 105);
        let mut d = Delta::BufferOrder { ids: vec![1, 2] };
        d.map_buffer_ids(|id| id * 10);
        assert_eq!(d, Delta::BufferOrder { ids: vec![10, 20] });
    }
}
