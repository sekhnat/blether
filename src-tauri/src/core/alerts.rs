//! Alerts: notifications and sounds for new lines, mentions, and the watch list.

use super::*;

impl Core {
    /// Replace the per-buffer notification overrides (all profiles, as in the settings).
    pub fn set_notify_overrides(&self, overrides: HashMap<String, HashMap<String, NotifyOverride>>) {
        *self.notify_overrides.lock().unwrap() = overrides;
    }

    /// The override of a buffer (by full name) in the connected profile.
    pub(super) fn notify_override(&self, buffer: &str) -> Option<NotifyOverride> {
        let profile = self.status.lock().unwrap().profile_id.clone()?;
        self.notify_overrides.lock().unwrap().get(&profile)?.get(buffer).copied()
    }

    /// Replace the watch lists (all profiles, as in the settings).
    pub fn set_watch(&self, watch: HashMap<String, Vec<String>>) {
        *self.watch.lock().unwrap() = watch;
    }

    /// A line by a watched nick: a join, a message or a quit to tell about (G17). Muted
    /// buffers stay silent; a message that alerts by itself (a highlight), or one in the buffer
    /// being read, is not told twice. Joins and quits are gathered across buffers.
    pub(super) fn watch_line(self: &Arc<Self>, buffer_id: BufferId, line: &LineView) {
        let Some(nick) = line.nick.as_deref() else { return };
        let watched = {
            let profile = self.status.lock().unwrap().profile_id.clone();
            let lists = self.watch.lock().unwrap();
            profile.and_then(|p| lists.get(&p)).is_some_and(|l| crate::watch::is_watched(l, nick))
        };
        if !watched {
            return;
        }
        let prefs = {
            let p = self.prefs.lock().unwrap();
            WatchPrefs { join: p.watch_join, message: p.watch_message, quit: p.watch_quit }
        };
        let Some(kind) = watch_kind(line, prefs) else { return };
        let Some((label, buffer_kind, name)) = self.model.lock().unwrap().meta(buffer_id).map(|m| (m.label.clone(), m.kind.clone(), m.name.clone()))
        else {
            return;
        };
        let over = self.notify_override(&name);
        if over == Some(NotifyOverride::Mute) {
            return;
        }
        if kind == WatchKind::Message {
            let view = *self.view.lock().unwrap();
            if alerts(line, &buffer_kind, over) || (view.focused && view.buffer == Some(buffer_id)) {
                return;
            }
        }
        let body = line.plain_text();
        let step = self.watch_state.lock().unwrap().on_event(nick, kind, buffer_id, &label, Instant::now());
        match step {
            WatchStep::Send => self.watch_alert(nick, kind, &[(buffer_id, label)], body),
            WatchStep::Gather => {
                let core = Arc::downgrade(self);
                let nick = nick.to_owned();
                tokio::spawn(async move {
                    tokio::time::sleep(crate::watch::GATHER).await;
                    let Some(core) = core.upgrade() else { return };
                    let buffers = core.watch_state.lock().unwrap().flush(&nick, kind);
                    if !buffers.is_empty() {
                        core.watch_alert(&nick, kind, &buffers, body);
                    }
                });
            }
            WatchStep::Nothing => {}
        }
    }

    pub(super) fn watch_alert(&self, nick: &str, kind: WatchKind, buffers: &[(BufferId, String)], text: String) {
        let notify = self.prefs.lock().unwrap().notifications;
        let focused = self.view.lock().unwrap().focused;
        let sound = self.sound_for(focused);
        if !notify && sound.is_none() {
            return;
        }
        let labels: Vec<String> = buffers.iter().map(|(_, l)| l.clone()).collect();
        let mut body = if kind == WatchKind::Join { String::new() } else { text };
        if body.chars().count() > 300 {
            body = body.chars().take(300).collect::<String>() + "…";
        }
        self.shell.alert(Alert {
            title: crate::watch::title(nick, kind, &labels),
            body,
            buffer_id: buffers[0].0,
            nick: Some(nick.to_owned()),
            notify,
            sound,
            kind: AlertKind::Watch(kind),
        });
    }

    /// Report the lines that mention the user, whatever the view or a buffer's notification
    /// setting: they mentioned the user either way.
    pub(super) fn record_mentions<'a>(&self, buffer_id: BufferId, lines: impl IntoIterator<Item = &'a LineView>) {
        let mut lines = lines.into_iter().filter(|l| l.highlight && l.displayed && !l.self_msg).peekable();
        if lines.peek().is_none() {
            return;
        }
        let Some(profile) = self.status.lock().unwrap().profile_id.clone() else { return };
        let Some((buffer, label)) = self.model.lock().unwrap().meta(buffer_id).map(|m| (m.name.clone(), m.label.clone())) else {
            return;
        };
        for l in lines {
            self.shell.mention(Mention {
                profile: profile.clone(),
                date: l.date,
                buffer: buffer.clone(),
                label: label.clone(),
                line_id: l.id,
                nick: l.nick.clone(),
                text: l.plain_text(),
            });
        }
    }

    pub(super) fn handle_line(&self, buffer_id: BufferId, line: &LineView) -> bool {
        let view = *self.view.lock().unwrap();
        let viewing = view.focused && view.buffer == Some(buffer_id);
        if viewing || !line.displayed || line.self_msg {
            return viewing;
        }
        let meta = self.model.lock().unwrap().meta(buffer_id).map(|m| (m.label.clone(), m.kind.clone(), m.name.clone()));
        let (label, kind, name) = meta.unwrap_or_default();
        // Before the sound: `sound_for` counts the sounds it hands out.
        if !alerts(line, &kind, self.notify_override(&name)) {
            return viewing;
        }
        let private = line.notify_level == 2 || kind == "private";
        let notify = self.prefs.lock().unwrap().notifications;
        let sound = self.sound_for(view.focused);
        if !notify && sound.is_none() {
            return viewing;
        }
        let nick = line.nick.clone().unwrap_or_else(|| line.prefix.iter().map(|s| s.text.as_str()).collect());
        let title = if private && !line.highlight { nick.clone() } else { format!("{nick} in {label}") };
        let mut body = line.plain_text();
        if body.chars().count() > 300 {
            body = body.chars().take(300).collect::<String>() + "…";
        }
        self.shell.alert(Alert { title, body, buffer_id, nick: Some(nick), notify, sound, kind: AlertKind::Line });
        viewing
    }

    /// The sound for an alert now, if the preferences ask for one and the last sound was
    /// long enough ago ([`SOUND_INTERVAL`]).
    pub(super) fn sound_for(&self, focused: bool) -> Option<Sound> {
        let sound = {
            let p = self.prefs.lock().unwrap();
            if focused && !p.sound_when_focused {
                return None;
            }
            match p.sound {
                SoundMode::Off => return None,
                SoundMode::Theme => Sound::Theme,
                SoundMode::File => Sound::File(p.sound_file.clone().filter(|f| !f.is_empty())?),
            }
        };
        let mut last = self.last_sound.lock().unwrap();
        let now = Instant::now();
        if last.is_some_and(|t| now.duration_since(t) < SOUND_INTERVAL) {
            return None;
        }
        *last = Some(now);
        Some(sound)
    }
}

/// A notification sound.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Sound {
    /// The desktop sound theme's `message-new-instant`.
    Theme,
    /// A sound file.
    File(String),
}

/// A highlight or private message in a buffer that is not being looked at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Alert {
    pub title: String,
    pub body: String,
    pub buffer_id: BufferId,
    /// Who wrote it (Android lists the buffer's last lines with their nicks).
    pub nick: Option<String>,
    /// Show a desktop notification (preference `notifications`).
    pub notify: bool,
    /// Play a sound (preference `sound`), at most one every [`SOUND_INTERVAL`].
    pub sound: Option<Sound>,
    pub kind: AlertKind,
}

/// Why an alert is raised.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlertKind {
    /// A highlight, a private message, or a message in a buffer set to "every message".
    Line,
    /// A watched nick joined, spoke or left (G17).
    Watch(WatchKind),
}

/// Shortest time between two notification sounds.
pub const SOUND_INTERVAL: Duration = Duration::from_secs(2);

/// Whether a new line (not one's own, not in the buffer being read) alerts: highlights and
/// private messages do, unless the buffer is muted; in an "always" buffer, ordinary messages
/// (notify level *message*) do too. Lines WeeChat tags `notify_none` never do: the backlog
/// the logger replays into a query it opens is tagged so.
pub fn alerts(line: &LineView, kind: &str, over: Option<NotifyOverride>) -> bool {
    if line.notify_level < 0 {
        return false;
    }
    let private = line.notify_level == 2 || kind == "private";
    match over {
        Some(NotifyOverride::Mute) => false,
        Some(NotifyOverride::Always) => line.highlight || private || line.notify_level >= 1,
        None => line.highlight || private,
    }
}
