//! Connection profiles and preferences, stored as JSON in `$XDG_CONFIG_HOME/blether/`.
//! Secrets (passwords, TOTP secrets) are never stored here; see [`crate::secrets`].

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
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub profiles: Vec<Profile>,
    pub last_profile: Option<String>,
    pub prefs: Prefs,
}

pub fn dir() -> PathBuf {
    weechat_local::config_home().join("blether")
}

fn path() -> PathBuf {
    dir().join("settings.json")
}

impl Settings {
    pub fn load() -> Settings {
        std::fs::read(path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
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
}
