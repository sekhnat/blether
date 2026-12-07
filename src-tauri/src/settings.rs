//! Connection profiles and preferences, stored as JSON in `$XDG_CONFIG_HOME/blether/`.
//! Secrets (passwords, TOTP secrets) are never stored here; see [`crate::secrets`].

use std::collections::HashMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Target {
    /// `https://host:port` or `http://host:port`.
    Remote {
        url: String,
        /// Pinned certificate fingerprint (hex SHA-256) for self-signed relays.
        #[serde(default)]
        pinned_cert: Option<String>,
    },
    /// A local UNIX socket (`/relay add unix.api <path>`).
    Unix { path: String },
    /// Through `ssh -L` to a remote UNIX socket or TCP port.
    Ssh {
        destination: String,
        #[serde(default)]
        port: Option<u16>,
        /// Remote socket path; if empty, `remote_port` on the SSH host's localhost is used.
        #[serde(default)]
        remote_socket: Option<String>,
        #[serde(default)]
        remote_port: Option<u16>,
        /// Extra `ssh -o` options, e.g. `IdentityFile=~/.ssh/irc` or `ProxyJump=bastion`.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        options: Vec<String>,
    },
    /// The app-managed `weechat-headless` (systemd user service).
    Managed {
        #[serde(default)]
        dir: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub target: Target,
    /// Whether a TOTP secret is stored (codes are generated automatically).
    #[serde(default)]
    pub has_totp_secret: bool,
    /// Keep the relay password in the keyring. When off it is asked for on connect and held
    /// in memory only until disconnect or quit.
    #[serde(default = "yes")]
    pub remember_password: bool,
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    /// `system`, `light` or `dark`.
    pub theme: String,
    /// `cozy` or `compact`.
    pub layout: String,
    pub notifications: bool,
    pub show_join_part: bool,
    pub show_nicklist: bool,
    pub close_to_tray: bool,
    pub font_scale: f32,
    pub monospace: bool,
    pub time_format_24h: bool,
    /// Viewing a buffer also clears WeeChat's hotlist and moves its read marker.
    pub sync_read_state: bool,
    /// Connect to the last profile when Blether starts.
    pub connect_on_launch: bool,
    /// Select the buffer viewed last time after connecting.
    pub restore_last_buffer: bool,
    pub mark_all_read_menu: bool,
    pub mark_all_read_confirm: bool,
    /// Unread badge on the tray icon.
    pub tray_badge: bool,
    /// Unread count in the window title.
    pub title_unread_count: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            theme: "system".into(),
            layout: "cozy".into(),
            notifications: true,
            show_join_part: true,
            show_nicklist: true,
            close_to_tray: false,
            font_scale: 1.0,
            monospace: false,
            time_format_24h: true,
            sync_read_state: true,
            connect_on_launch: true,
            restore_last_buffer: true,
            mark_all_read_menu: true,
            mark_all_read_confirm: true,
            tray_badge: true,
            title_unread_count: true,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Format version, for one-time migrations ([`Settings::migrate`]).
    pub version: u32,
    pub profiles: Vec<Profile>,
    pub last_profile: Option<String>,
    pub prefs: Prefs,
    /// Full name of the buffer last viewed, per profile id.
    pub last_buffer: HashMap<String, String>,
}

/// Current [`Settings::version`].
pub const VERSION: u32 = 1;

pub fn dir() -> PathBuf {
    weechat_local::config_home().join("blether")
}

fn path() -> PathBuf {
    dir().join("settings.json")
}

impl Settings {
    pub fn load() -> Settings {
        let Some(mut s) = std::fs::read(path()).ok().and_then(|b| serde_json::from_slice::<Settings>(&b).ok()) else {
            return Settings { version: VERSION, ..Settings::default() };
        };
        if s.migrate() {
            let _ = s.save();
        }
        s
    }

    /// Upgrade settings written by older versions; returns whether anything changed.
    pub fn migrate(&mut self) -> bool {
        if self.version >= VERSION {
            return false;
        }
        // v1: a URL without a port used to mean port 9000; it now means the scheme's
        // standard port (443/80), so reverse proxies work. Keep saved profiles as they were.
        for p in &mut self.profiles {
            if let Target::Remote { url, .. } = &mut p.target {
                *url = with_explicit_port(url, 9000);
            }
        }
        self.version = VERSION;
        true
    }

    pub fn save(&self) -> std::io::Result<()> {
        std::fs::create_dir_all(dir())?;
        let tmp = path().with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
        std::fs::rename(tmp, path())
    }

    pub fn profile(&self, id: &str) -> Option<&Profile> {
        self.profiles.iter().find(|p| p.id == id)
    }

    pub fn upsert(&mut self, profile: Profile) {
        match self.profiles.iter_mut().find(|p| p.id == profile.id) {
            Some(slot) => *slot = profile,
            None => self.profiles.push(profile),
        }
    }
}

/// `https://host/path` → `https://host:<port>/path`; URLs that have a port, or that do not
/// parse, are returned unchanged.
fn with_explicit_port(url: &str, port: u16) -> String {
    let Some((scheme, rest)) = url.split_once("://") else { return url.to_owned() };
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, tail) = rest.split_at(end);
    let has_port = match authority.rsplit_once(']') {
        Some((_, after)) => after.starts_with(':'),
        None => authority.contains(':'),
    };
    if has_port || authority.is_empty() {
        return url.to_owned();
    }
    format!("{scheme}://{authority}:{port}{tail}")
}

/// Random URL-safe token (for profile ids and generated passwords).
pub fn random_token(bytes: usize) -> String {
    use base64::Engine;
    use std::io::Read;
    let mut buf = vec![0u8; bytes];
    std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut buf)).expect("/dev/urandom");
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_defaults() {
        let s: Settings = serde_json::from_str(r#"{"profiles":[{"id":"a","name":"A","target":{"type":"remote","url":"https://x:9000"}}]}"#).unwrap();
        assert_eq!(s.profiles[0].target, Target::Remote { url: "https://x:9000".into(), pinned_cert: None });
        assert!(s.prefs.notifications);
        let json = serde_json::to_string(&s).unwrap();
        assert_eq!(serde_json::from_str::<Settings>(&json).unwrap(), s);
        assert_eq!(random_token(18).len(), 24);
    }

    /// A settings file as written by Blether e421803 (before version, last_buffer and the
    /// Phase 1 preferences existed).
    const E421803: &str = r#"{
      "profiles": [
        {"id": "r", "name": "R", "target": {"type": "remote", "url": "https://chat.example.org", "pinned_cert": "ab"}, "has_totp_secret": true},
        {"id": "p", "name": "P", "target": {"type": "remote", "url": "http://[::1]/irc"}},
        {"id": "k", "name": "K", "target": {"type": "remote", "url": "https://k.example.org:9001"}},
        {"id": "u", "name": "U", "target": {"type": "unix", "path": "/run/x.sock"}}
      ],
      "last_profile": "r",
      "prefs": {"theme": "dark", "layout": "compact", "notifications": false, "show_join_part": true,
                "show_nicklist": true, "close_to_tray": true, "font_scale": 1.1, "monospace": false, "time_format_24h": true}
    }"#;

    #[test]
    fn old_settings_load_with_new_defaults_and_migrate_once() {
        let mut s: Settings = serde_json::from_str(E421803).unwrap();
        assert_eq!(s.version, 0);
        assert!(s.profiles.iter().all(|p| p.remember_password));
        assert_eq!(s.prefs.theme, "dark");
        assert!(!s.prefs.notifications);
        assert!(s.prefs.sync_read_state && s.prefs.connect_on_launch && s.prefs.restore_last_buffer);
        assert!(s.prefs.mark_all_read_menu && s.prefs.mark_all_read_confirm && s.prefs.tray_badge && s.prefs.title_unread_count);
        assert!(s.last_buffer.is_empty());

        assert!(s.migrate());
        fn url(s: &Settings, id: &str) -> String {
            match &s.profile(id).unwrap().target {
                Target::Remote { url, .. } => url.clone(),
                _ => unreachable!(),
            }
        }
        assert_eq!(url(&s, "r"), "https://chat.example.org:9000");
        assert_eq!(url(&s, "p"), "http://[::1]:9000/irc");
        assert_eq!(url(&s, "k"), "https://k.example.org:9001");
        assert_eq!(s.version, VERSION);
        // Only once: a port-less URL saved after migrating keeps its standard-port meaning.
        s.upsert(Profile {
            id: "n".into(),
            name: "N".into(),
            target: Target::Remote { url: "https://example.org/weechat".into(), pinned_cert: None },
            has_totp_secret: false,
            remember_password: false,
        });
        assert!(!s.migrate());
        assert_eq!(url(&s, "n"), "https://example.org/weechat");

        let json = serde_json::to_string(&s).unwrap();
        assert_eq!(serde_json::from_str::<Settings>(&json).unwrap(), s);
    }
}
