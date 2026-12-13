//! Watch list (spec ergonomics-and-history G17): alerts when a watched nick joins a channel,
//! says something, or leaves IRC.
//!
//! A nick joining several channels at once (autojoin) or quitting (printed in every channel
//! shared with it) makes one alert: such events are gathered for [`GATHER`] and told together.
//! After an alert, the same nick and kind stay quiet for [`QUIET`], so netsplits don't flood.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use weechat_api::BufferId;
use weechat_model::LineView;

/// How long joins and quits are gathered into one alert.
pub const GATHER: Duration = Duration::from_secs(2);
/// At most one alert per nick and kind in this time.
pub const QUIET: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WatchKind {
    Join,
    Message,
    Quit,
}

/// Which alerts are on (preferences `watch_join`, `watch_message`, `watch_quit`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WatchPrefs {
    pub join: bool,
    pub message: bool,
    pub quit: bool,
}

/// What a line by a watched nick is, if it is something to tell about. Joins and quits count
/// even when hidden by WeeChat's smart filter; messages only when shown.
pub fn watch_kind(line: &LineView, prefs: WatchPrefs) -> Option<WatchKind> {
    if line.self_msg || line.nick.is_none() {
        return None;
    }
    let tagged = |t: &str| line.tags.iter().any(|x| x == t);
    if tagged("irc_join") {
        return prefs.join.then_some(WatchKind::Join);
    }
    if tagged("irc_quit") {
        return prefs.quit.then_some(WatchKind::Quit);
    }
    (prefs.message && line.displayed && !line.event && line.notify_level >= 1).then_some(WatchKind::Message)
}

/// Whether `nick` is in the watch list (IRC nicks compare without case).
pub fn is_watched(list: &[String], nick: &str) -> bool {
    list.iter().any(|w| w.eq_ignore_ascii_case(nick))
}

/// What to do with a watch event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// Tell now (messages).
    Send,
    /// The first of a gathering: call [`WatchState::flush`] after [`GATHER`].
    Gather,
    /// Added to a gathering, or quiet: nothing to do.
    Nothing,
}

struct Window {
    /// No new alert before this.
    quiet_until: Instant,
    /// Buffers gathered for the pending alert (with their labels), in order.
    gathered: Option<Vec<(BufferId, String)>>,
}

#[derive(Default)]
pub struct WatchState {
    windows: HashMap<(String, WatchKind), Window>,
}

impl WatchState {
    /// No alert in progress.
    pub fn is_empty(&self) -> bool {
        self.windows.is_empty()
    }

    pub fn on_event(&mut self, nick: &str, kind: WatchKind, buffer: BufferId, label: &str, now: Instant) -> Step {
        let key = (nick.to_lowercase(), kind);
        if let Some(w) = self.windows.get_mut(&key)
            && now < w.quiet_until
        {
            if let Some(g) = &mut w.gathered
                && !g.iter().any(|(b, _)| *b == buffer)
            {
                g.push((buffer, label.to_owned()));
            }
            return Step::Nothing;
        }
        let gathering = kind != WatchKind::Message;
        self.windows.insert(key, Window { quiet_until: now + QUIET, gathered: gathering.then(|| vec![(buffer, label.to_owned())]) });
        if gathering { Step::Gather } else { Step::Send }
    }

    /// The buffers gathered for a nick's pending alert (once).
    pub fn flush(&mut self, nick: &str, kind: WatchKind) -> Vec<(BufferId, String)> {
        self.windows.get_mut(&(nick.to_lowercase(), kind)).and_then(|w| w.gathered.take()).unwrap_or_default()
    }
}

/// The title of a watch alert ("alice joined #a, #b", "alice in #a", "alice left IRC").
pub fn title(nick: &str, kind: WatchKind, labels: &[String]) -> String {
    match kind {
        WatchKind::Join => format!("{nick} joined {}", labels.join(", ")),
        WatchKind::Message => format!("{nick} in {}", labels.first().map_or("", String::as_str)),
        WatchKind::Quit => format!("{nick} left IRC"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(tags: &[&str], notify_level: i8, displayed: bool) -> LineView {
        LineView {
            id: 1,
            y: -1,
            date: 0,
            displayed,
            highlight: false,
            notify_level,
            prefix: vec![],
            message: vec![],
            tags: tags.iter().map(|t| (*t).to_owned()).collect(),
            nick: Some("alice".into()),
            self_msg: false,
            event: tags.iter().any(|t| matches!(*t, "irc_join" | "irc_quit" | "irc_part")),
        }
    }

    const ALL: WatchPrefs = WatchPrefs { join: true, message: true, quit: true };

    #[test]
    fn kinds_follow_tags_and_preferences() {
        assert_eq!(watch_kind(&line(&["irc_join", "nick_alice"], 0, true), ALL), Some(WatchKind::Join));
        assert_eq!(watch_kind(&line(&["irc_join", "irc_smart_filter"], 0, false), ALL), Some(WatchKind::Join), "smart-filtered");
        assert_eq!(watch_kind(&line(&["irc_quit"], 0, true), ALL), Some(WatchKind::Quit));
        assert_eq!(watch_kind(&line(&["irc_privmsg"], 1, true), ALL), Some(WatchKind::Message));
        assert_eq!(watch_kind(&line(&["irc_part"], 0, true), ALL), None, "a part is not leaving IRC");
        assert_eq!(watch_kind(&line(&["irc_privmsg"], 1, false), ALL), None, "hidden message");
        let off = WatchPrefs { join: false, message: false, quit: false };
        for tags in [&["irc_join"][..], &["irc_quit"], &["irc_privmsg"]] {
            assert_eq!(watch_kind(&line(tags, 1, true), off), None);
        }
        let own = LineView { self_msg: true, ..line(&["irc_privmsg"], 1, true) };
        assert_eq!(watch_kind(&own, ALL), None);
        assert!(is_watched(&["Alice".into()], "alice") && !is_watched(&["bob".into()], "alice"));
    }

    #[test]
    fn joins_gather_into_one_alert_a_minute() {
        let mut s = WatchState::default();
        let t0 = Instant::now();
        assert_eq!(s.on_event("alice", WatchKind::Join, 1, "#a", t0), Step::Gather);
        assert_eq!(s.on_event("Alice", WatchKind::Join, 2, "#b", t0 + Duration::from_millis(300)), Step::Nothing);
        assert_eq!(s.on_event("alice", WatchKind::Join, 2, "#b", t0 + Duration::from_millis(400)), Step::Nothing);
        assert_eq!(s.flush("alice", WatchKind::Join), [(1, "#a".to_owned()), (2, "#b".to_owned())]);
        assert!(s.flush("alice", WatchKind::Join).is_empty(), "flushed once");
        // Within the minute: quiet; after it, a new alert.
        assert_eq!(s.on_event("alice", WatchKind::Join, 3, "#c", t0 + Duration::from_secs(30)), Step::Nothing);
        assert!(s.flush("alice", WatchKind::Join).is_empty());
        assert_eq!(s.on_event("alice", WatchKind::Join, 3, "#c", t0 + QUIET), Step::Gather);
        // Other nicks and kinds are counted apart; messages go at once.
        assert_eq!(s.on_event("bob", WatchKind::Join, 1, "#a", t0), Step::Gather);
        assert_eq!(s.on_event("alice", WatchKind::Message, 1, "#a", t0), Step::Send);
        assert_eq!(s.on_event("alice", WatchKind::Message, 1, "#a", t0 + Duration::from_secs(5)), Step::Nothing);
        assert_eq!(title("alice", WatchKind::Join, &["#a".into(), "#b".into()]), "alice joined #a, #b");
        assert_eq!(title("alice", WatchKind::Quit, &["#a".into()]), "alice left IRC");
    }
}
