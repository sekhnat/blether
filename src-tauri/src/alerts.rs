//! Desktop alerts for highlights and private messages: freedesktop notifications (D-Bus)
//! and the notification sound.
//!
//! With a notification shown, the sound goes into it as a hint (`sound-name`/`sound-file`),
//! so the desktop's do-not-disturb mode applies, but only if the notification server
//! announces the `sound` capability. Otherwise it is played here with `canberra-gtk-play`
//! or `pw-play`, after checking that notifications are not inhibited (do not disturb).

use std::io;
use std::process::{Command, Stdio};
use std::sync::Mutex;

use notify_rust::{Hint, Notification};

use crate::core::{Alert, Sound};

/// The freedesktop sound theme's name for an incoming instant message.
pub const THEME_SOUND: &str = "message-new-instant";
/// The same sound as a file, for players that do not know sound themes (`pw-play`).
const THEME_SOUND_FILE: &str = "/usr/share/sounds/freedesktop/stereo/message-new-instant.oga";

/// How the sound of an alert is delivered.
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

/// Shows alerts. Blocking (D-Bus calls): call it off the async runtime.
#[derive(Default)]
pub struct Alerter {
    /// The notification server's capabilities, asked once and forgotten when a call fails
    /// (the server may have been replaced).
    caps: Mutex<Option<Vec<String>>>,
}

impl Alerter {
    fn server_plays_sound(&self) -> bool {
        let mut caps = self.caps.lock().unwrap();
        if caps.is_none() {
            *caps = notify_rust::get_capabilities().ok();
        }
        caps.as_ref().is_some_and(|c| c.iter().any(|c| c == "sound"))
    }

    pub fn alert(&self, alert: &Alert) {
        let server_sound = alert.notify && alert.sound.is_some() && self.server_plays_sound();
        let path = plan_sound(alert.sound.is_some(), alert.notify, server_sound, inhibited);
        if alert.notify {
            let mut n = Notification::new();
            n.summary(&alert.title).body(&alert.body).auto_icon();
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
            if let Err(e) = n.show() {
                tracing::warn!("notification failed: {e}");
                *self.caps.lock().unwrap() = None;
            }
        }
        if path == SoundPath::Local
            && let Some(sound) = &alert.sound
            && let Err(e) = play_local(sound)
        {
            tracing::warn!("could not play the notification sound: {e}");
        }
    }
}

/// Whether the notification server is in do-not-disturb mode (its `Inhibited` property,
/// Desktop Notifications 1.3). Servers without the property count as not inhibited.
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
/// missing or fails (the host's, also inside Flatpak). Returns once a player started; it is reaped on a thread of its own.
pub fn play_local(sound: &Sound) -> io::Result<()> {
    let (canberra, file): (Vec<&str>, &str) = match sound {
        Sound::Theme => (vec!["-i", THEME_SOUND], THEME_SOUND_FILE),
        Sound::File(path) => (vec!["-f", path.as_str()], path.as_str()),
    };
    let quiet = |c: &mut Command| {
        c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    };
    let mut cmd = weechat_local::host::std_command("canberra-gtk-play");
    cmd.args(&canberra);
    quiet(&mut cmd);
    let mut pw = weechat_local::host::std_command("pw-play");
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
