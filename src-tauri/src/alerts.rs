//! Desktop alerts for highlights and private messages: freedesktop notifications (D-Bus)
//! and the notification sound.
//!
//! With a notification shown, the sound goes into it as a hint (`sound-name`/`sound-file`),
//! so the desktop's do-not-disturb mode applies, but only if the notification server
//! announces the `sound` capability. Otherwise it is played here with `canberra-gtk-play`
//! or `pw-play`, after checking that notifications are not inhibited (do not disturb).
//!
//! On Android the notifications are Android's (see `mobile.rs`); only the decisions below
//! are shared.

#[cfg(desktop)]
use std::io;
#[cfg(desktop)]
use std::process::{Command, Stdio};
#[cfg(desktop)]
use parking_lot::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
#[cfg(desktop)]
use std::sync::Arc;

#[cfg(desktop)]
use notify_rust::{Hint, Notification};

#[cfg(desktop)]
use crate::core::{Alert, Sound};

/// The freedesktop sound theme's name for an incoming instant message.
#[cfg(desktop)]
pub const THEME_SOUND: &str = "message-new-instant";
/// The same sound as a file, for players that do not know sound themes (`pw-play`).
#[cfg(desktop)]
const THEME_SOUND_FILE: &str = "/usr/share/sounds/freedesktop/stereo/message-new-instant.oga";

/// How the sound of an alert is delivered.
#[cfg_attr(mobile, allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SoundPath {
    /// No sound.
    None,
    /// As a hint in the notification (the notification server plays it).
    Hint,
    /// Played here.
    Local,
}

/// Decide how to deliver the sound. `inhibited` (do not disturb) is only asked for when the
/// sound would be played locally.
#[cfg_attr(mobile, allow(dead_code))]
pub fn plan_sound(sound: bool, notify: bool, server_plays_sound: bool, inhibited: impl FnOnce() -> bool) -> SoundPath {
    if !sound {
        SoundPath::None
    } else if notify && server_plays_sound {
        SoundPath::Hint
    } else if inhibited() {
        SoundPath::None
    } else {
        SoundPath::Local
    }
}

/// What the user chose in a notification.
#[cfg_attr(mobile, allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// "Open" (also a click on the notification): show the buffer.
    Open,
    /// "Mark read".
    MarkRead,
}

/// The action for an `ActionInvoked` key; `None` when the notification was closed.
#[cfg_attr(mobile, allow(dead_code))]
pub fn action_of(key: &str) -> Option<Action> {
    match key {
        "default" => Some(Action::Open),
        "mark-read" => Some(Action::MarkRead),
        _ => None,
    }
}

/// At most `max` at once: a slot is taken before the work starts and given back when its
/// [`Slot`] is dropped, whatever happened meanwhile.
#[cfg_attr(mobile, allow(dead_code))]
pub struct Slots {
    taken: AtomicUsize,
    max: usize,
}

#[cfg_attr(mobile, allow(dead_code))]
impl Slots {
    pub const fn new(max: usize) -> Slots {
        Slots { taken: AtomicUsize::new(0), max }
    }

    /// A slot, if one is free.
    pub fn take(&self) -> Option<Slot<'_>> {
        let mut n = self.taken.load(Ordering::Acquire);
        loop {
            if n >= self.max {
                return None;
            }
            match self.taken.compare_exchange_weak(n, n + 1, Ordering::AcqRel, Ordering::Acquire) {
                Ok(_) => return Some(Slot(self)),
                Err(now) => n = now,
            }
        }
    }
}

/// A slot taken; given back when dropped.
#[cfg_attr(mobile, allow(dead_code))]
pub struct Slot<'a>(&'a Slots);

impl Drop for Slot<'_> {
    fn drop(&mut self) {
        self.0.taken.fetch_sub(1, Ordering::AcqRel);
    }
}

/// Notifications waiting for an action at most (each waits on a thread of its own until the
/// notification is closed, which some servers never report): further ones have no buttons.
#[cfg(desktop)]
const MAX_WAITING: usize = 32;
/// Alert threads at most: those waiting for an action, and a few showing one. Past that (the
/// notification server not answering), alerts are dropped instead of piling up threads.
#[cfg(desktop)]
const MAX_THREADS: usize = MAX_WAITING + 8;
/// Sound players running at most: past that, an alert makes no sound.
#[cfg(desktop)]
static PLAYERS: Slots = Slots::new(4);

/// Shows alerts.
#[cfg(desktop)]
pub struct Alerter {
    /// The notification server's capabilities, asked once and forgotten when a call fails
    /// (the server may have been replaced).
    caps: Mutex<Option<Vec<String>>>,
    /// The session bus, for do-not-disturb (forgotten when a call fails).
    bus: Mutex<Option<zbus::Connection>>,
    /// Notifications waiting for an action.
    waiting: Slots,
    threads: Slots,
}

#[cfg(desktop)]
impl Default for Alerter {
    fn default() -> Self {
        Alerter { caps: Mutex::default(), bus: Mutex::default(), waiting: Slots::new(MAX_WAITING), threads: Slots::new(MAX_THREADS) }
    }
}

#[cfg(desktop)]
impl Alerter {
    fn server_plays_sound(&self) -> bool {
        // Asked without the lock held: D-Bus may take its time.
        let known = self.caps.lock().clone();
        let caps = match known {
            Some(c) => Some(c),
            None => {
                let asked = notify_rust::get_capabilities().ok();
                self.caps.lock().clone_from(&asked);
                asked
            }
        };
        caps.is_some_and(|c| c.iter().any(|c| c == "sound"))
    }

    /// Show the alert on a thread of its own (D-Bus calls and players block), unless too many
    /// are under way. `on_action` is called on it when the user clicks the notification or one
    /// of its buttons.
    pub fn spawn(self: &Arc<Self>, alert: Alert, on_action: impl FnOnce(Action) + Send + 'static) {
        if self.threads.take().map(std::mem::forget).is_none() {
            tracing::warn!("too many alerts under way (the notification server is not answering?): one dropped");
            return;
        }
        let me = self.clone();
        std::thread::spawn(move || {
            let _slot = Slot(&me.threads);
            me.alert(&alert, on_action);
        });
    }

    /// Show the alert; `on_action` is called (on this thread, which waits for it) when the user
    /// clicks the notification or one of its buttons. Blocking: off the async runtime.
    pub fn alert(&self, alert: &Alert, on_action: impl FnOnce(Action)) {
        let server_sound = alert.notify && alert.sound.is_some() && self.server_plays_sound();
        let path = plan_sound(alert.sound.is_some(), alert.notify, server_sound, || self.inhibited());
        let mut shown = None;
        if alert.notify {
            let mut n = Notification::new();
            n.summary(&alert.title).body(&alert.body).auto_icon();
            // Taken before it is shown, so that alerts at once cannot all have buttons.
            let waiting = self.waiting.take();
            let actions = waiting.is_some();
            if actions {
                // Desktops without actions (GNOME Shell) ignore them.
                n.action("default", "Open").action("mark-read", "Mark read");
            }
            if path == SoundPath::Hint {
                match &alert.sound {
                    Some(Sound::Theme) => {
                        n.sound_name(THEME_SOUND);
                    }
                    Some(Sound::File(path)) => {
                        n.hint(Hint::SoundFile(path.clone()));
                    }
                    None => {}
                }
            }
            match n.show() {
                Ok(handle) if actions => shown = Some((handle, waiting)),
                Ok(_) => {}
                Err(e) => {
                    tracing::warn!("notification failed: {e}");
                    *self.caps.lock() = None;
                }
            }
        }
        if path == SoundPath::Local
            && let Some(sound) = &alert.sound
            && let Err(e) = play_local(sound)
        {
            tracing::warn!("could not play the notification sound: {e}");
        }
        if let Some((handle, _waiting)) = shown {
            handle.wait_for_action(|key| {
                if let Some(action) = action_of(key) {
                    on_action(action);
                }
            });
        }
    }

    /// Whether the notification server is in do-not-disturb mode (its `Inhibited` property,
    /// Desktop Notifications 1.3). Servers without the property count as not inhibited. The
    /// session bus is connected to once, and again after a failure.
    fn inhibited(&self) -> bool {
        let cached = self.bus.lock().clone();
        let check = async {
            let conn = match cached {
                Some(c) => c,
                None => zbus::Connection::session().await?,
            };
            let proxy = zbus::Proxy::new(
                &conn,
                "org.freedesktop.Notifications",
                "/org/freedesktop/Notifications",
                "org.freedesktop.Notifications",
            )
            .await?;
            let inhibited = proxy.get_property::<bool>("Inhibited").await;
            Ok::<_, zbus::Error>((conn, inhibited))
        };
        match zbus::block_on(check) {
            Ok((conn, inhibited)) => {
                *self.bus.lock() = Some(conn);
                inhibited.unwrap_or(false)
            }
            Err(_) => {
                *self.bus.lock() = None;
                false
            }
        }
    }
}

/// Play a sound with libcanberra's `canberra-gtk-play`, or PipeWire's `pw-play` if that is
/// missing or fails. Returns once a player started; it is reaped on a thread of its own. A few
/// at most play at once.
#[cfg(desktop)]
pub fn play_local(sound: &Sound) -> io::Result<()> {
    let Some(slot) = PLAYERS.take() else {
        return Err(io::Error::other("other sounds are still playing"));
    };
    let (canberra, file): (Vec<&str>, &str) = match sound {
        Sound::Theme => (vec!["-i", THEME_SOUND], THEME_SOUND_FILE),
        Sound::File(path) => (vec!["-f", path.as_str()], path.as_str()),
    };
    let quiet = |c: &mut Command| {
        c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    };
    let mut cmd = Command::new("canberra-gtk-play");
    cmd.args(&canberra);
    quiet(&mut cmd);
    let mut pw = Command::new("pw-play");
    pw.arg(file);
    quiet(&mut pw);
    // Given back by the reaping thread once the player ends.
    match cmd.spawn() {
        Ok(mut child) => {
            std::thread::spawn(move || {
                let _slot = slot;
                // canberra-gtk-play fails without a display or without the sound: fall back.
                if !child.wait().is_ok_and(|s| s.success())
                    && let Ok(mut c) = pw.spawn()
                {
                    let _ = c.wait();
                }
            });
            Ok(())
        }
        Err(_) => {
            let mut child = pw.spawn()?;
            std::thread::spawn(move || {
                let _slot = slot;
                child.wait()
            });
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// No more than the slots at once; each given back when its holder ends, however it ends.
    #[test]
    fn slots_bound_what_runs_at_once() {
        let slots = Slots::new(2);
        let a = slots.take().unwrap();
        let b = slots.take().unwrap();
        assert!(slots.take().is_none());
        drop(a);
        let c = slots.take().unwrap();
        assert!(slots.take().is_none());
        drop((b, c));
        let held: Vec<_> = std::thread::scope(|s| (0..8).map(|_| s.spawn(|| slots.take().map(std::mem::forget).is_some())).map(|h| h.join().unwrap()).collect());
        assert_eq!(held.iter().filter(|h| **h).count(), 2, "two at most, taken from several threads");
    }

    #[test]
    fn notification_actions() {
        assert_eq!(action_of("default"), Some(Action::Open));
        assert_eq!(action_of("mark-read"), Some(Action::MarkRead));
        assert_eq!(action_of("__closed"), None);
    }

    #[test]
    fn sound_goes_into_the_notification_only_when_the_server_plays_it() {
        let never = || -> bool { panic!("do-not-disturb is only checked for local playback") };
        assert_eq!(plan_sound(false, true, true, never), SoundPath::None);
        assert_eq!(plan_sound(true, true, true, never), SoundPath::Hint);
        // Server without the `sound` capability, or no notification: play here, unless
        // the desktop is in do-not-disturb mode.
        assert_eq!(plan_sound(true, true, false, || false), SoundPath::Local);
        assert_eq!(plan_sound(true, false, false, || false), SoundPath::Local);
        assert_eq!(plan_sound(true, false, true, || false), SoundPath::Local);
        assert_eq!(plan_sound(true, false, false, || true), SoundPath::None);
        assert_eq!(plan_sound(true, true, false, || true), SoundPath::None);
    }
}
