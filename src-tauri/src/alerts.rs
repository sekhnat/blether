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
use std::sync::Mutex;
#[cfg(desktop)]
use std::sync::atomic::{AtomicUsize, Ordering};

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

/// Notifications waiting for an action at most (each waits on a thread of its own until the
/// notification is closed, which some servers never report): further ones have no buttons.
#[cfg(desktop)]
const MAX_WAITING: usize = 32;

/// Shows alerts. Blocking (D-Bus calls): call it off the async runtime.
#[cfg(desktop)]
#[derive(Default)]
pub struct Alerter {
    /// The notification server's capabilities, asked once and forgotten when a call fails
    /// (the server may have been replaced).
    caps: Mutex<Option<Vec<String>>>,
    /// Notifications waiting for an action.
    waiting: AtomicUsize,
}

#[cfg(desktop)]
impl Alerter {
    fn server_plays_sound(&self) -> bool {
        let mut caps = self.caps.lock().unwrap();
        if caps.is_none() {
            *caps = notify_rust::get_capabilities().ok();
        }
        caps.as_ref().is_some_and(|c| c.iter().any(|c| c == "sound"))
    }

    /// Show the alert; `on_action` is called (on this thread, which waits for it) when the user
    /// clicks the notification or one of its buttons.
    pub fn alert(&self, alert: &Alert, on_action: impl FnOnce(Action)) {
        let server_sound = alert.notify && alert.sound.is_some() && self.server_plays_sound();
        let path = plan_sound(alert.sound.is_some(), alert.notify, server_sound, inhibited);
        let mut shown = None;
        if alert.notify {
            let mut n = Notification::new();
            n.summary(&alert.title).body(&alert.body).auto_icon();
            let actions = self.waiting.load(Ordering::Relaxed) < MAX_WAITING;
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
                Ok(handle) if actions => shown = Some(handle),
                Ok(_) => {}
                Err(e) => {
                    tracing::warn!("notification failed: {e}");
                    *self.caps.lock().unwrap() = None;
                }
            }
        }
        if path == SoundPath::Local
            && let Some(sound) = &alert.sound
            && let Err(e) = play_local(sound)
        {
            tracing::warn!("could not play the notification sound: {e}");
        }
        if let Some(handle) = shown {
            self.waiting.fetch_add(1, Ordering::Relaxed);
            handle.wait_for_action(|key| {
                if let Some(action) = action_of(key) {
                    on_action(action);
                }
            });
            self.waiting.fetch_sub(1, Ordering::Relaxed);
        }
    }
}

/// Whether the notification server is in do-not-disturb mode (its `Inhibited` property,
/// Desktop Notifications 1.3). Servers without the property count as not inhibited.
#[cfg(desktop)]
pub fn inhibited() -> bool {
    let check = async {
        let conn = zbus::Connection::session().await?;
        let proxy = zbus::Proxy::new(
            &conn,
            "org.freedesktop.Notifications",
            "/org/freedesktop/Notifications",
            "org.freedesktop.Notifications",
        )
        .await?;
        proxy.get_property::<bool>("Inhibited").await
    };
    zbus::block_on(check).unwrap_or(false)
}

/// Play a sound with libcanberra's `canberra-gtk-play`, or PipeWire's `pw-play` if that is
/// missing or fails. Returns once a player started; it is reaped on a thread of its own.
#[cfg(desktop)]
pub fn play_local(sound: &Sound) -> io::Result<()> {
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
    match cmd.spawn() {
        Ok(mut child) => {
            std::thread::spawn(move || {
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
            std::thread::spawn(move || child.wait());
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
