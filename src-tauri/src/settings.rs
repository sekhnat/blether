//! Connection profiles and preferences, stored as JSON in `$XDG_CONFIG_HOME/blether/`.
//! Secrets (passwords, TOTP secrets) are never stored here; see [`crate::secrets`].

use std::collections::{BTreeMap, HashMap};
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
    /// Whether an SSH password or key passphrase is saved in the keyring (SSH profiles).
    #[serde(default)]
    pub has_ssh_secret: bool,
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    /// `system`, `light`, `dark`, `cyber`, `river`, `constellation`, `console`, `threads`, `riso`,
    /// `abyss`, `concrete` or `ember` (ui/src/lib/looks.ts).
    pub theme: String,
    /// Each look's chosen accent, by theme (absent = the look's first accent).
    pub theme_accents: BTreeMap<String, String>,
    /// Cyber theme accent: `acid`, `ice` or `blood`.
    pub cyber_accent: String,
    /// Cyber theme: the scanline overlay.
    pub cyber_scanlines: bool,
    /// Cyber theme: size factors by `region` or `region.part` (absent = 1).
    pub cyber_text: BTreeMap<String, f32>,
    /// Cyber theme: buffer list and member list widths, in px.
    pub cyber_sidebar_w: u16,
    pub cyber_nicklist_w: u16,
    /// Cyber theme: nick column width in px, at 100% nick text.
    pub cyber_nick_col: u16,
    /// Cyber theme: message row padding in px (absent = from `layout`).
    pub cyber_row_pad: Option<u8>,
    /// Cyber theme: window buttons in the top bar instead of the system title bar.
    pub cyber_frameless: bool,
    /// `cozy` or `compact`.
    pub layout: String,
    pub notifications: bool,
    pub show_join_part: bool,
    pub show_nicklist: bool,
    /// Closing the window keeps Blether running in the tray.
    pub close_to_tray: bool,
    /// The user chose about `close_to_tray` (on first close, or in Settings): don't ask.
    pub close_to_tray_asked: bool,
    pub font_scale: f32,
    pub monospace: bool,
    pub time_format_24h: bool,
    /// Viewing a buffer also clears WeeChat's hotlist and moves its read marker.
    pub sync_read_state: bool,
    /// Connect to the last profile when Blether starts.
    pub connect_on_launch: bool,
    /// AppImage: download and install new releases (see updates.rs).
    pub update_automatically: bool,
    /// Select the buffer viewed last time after connecting.
    pub restore_last_buffer: bool,
    pub mark_all_read_menu: bool,
    pub mark_all_read_confirm: bool,
    /// Unread badge on the tray icon.
    pub tray_badge: bool,
    /// Unread count in the window title.
    pub title_unread_count: bool,
    /// Sidebar: only buffers with unread messages (plus the current and pinned ones).
    pub sidebar_unread_only: bool,
    /// Sidebar: the header button toggling `sidebar_unread_only`.
    pub sidebar_unread_button: bool,
    /// Sidebar: joins/parts (low-level activity) count as unread.
    pub sidebar_unread_includes_low: bool,
    /// A buffer with WeeChat's `pinned` local variable set counts as pinned.
    pub respect_weechat_pinned: bool,
    /// Pinned buffers get their own section at the top of the sidebar.
    pub pinned_section: bool,
    /// Group sidebar buffers by IRC server; otherwise a flat list in buffer-number order.
    pub sidebar_group_by_server: bool,
    /// A filter field in the sidebar instead of the "Jump to…" button.
    pub sidebar_filter_field: bool,
    /// Sound for highlights and private messages.
    pub sound: SoundMode,
    /// Sound file used when `sound` is `file`.
    pub sound_file: Option<String>,
    /// Play the sound even while the window has focus.
    pub sound_when_focused: bool,
    /// Interface font family ("" = theme default).
    pub font_family: String,
    /// Message font family when monospace messages are on ("" = theme default).
    pub mono_font_family: String,
    /// Load `custom.css` from the config directory.
    pub custom_css: bool,
    /// `#channel` names in IRC buffers are links.
    pub link_channels: bool,
    /// Colour swatches after `#rrggbb`, `rgb()` and `hsl()` values.
    pub colour_swatches: bool,
    /// Render `$$…$$` and `\(…\)` with KaTeX.
    pub math: bool,
    /// Where pasted or dropped files are uploaded.
    pub upload_target: UploadTarget,
    /// Show the confirmation sheet before uploading.
    pub upload_confirm: bool,
    /// Remove EXIF/XMP/IPTC (location, camera) from JPEG, PNG and WebP before uploading.
    pub upload_strip_metadata: bool,
    /// Store `upload.<ext>` instead of the real file name.
    pub upload_hide_name: bool,
    /// Send the link right away instead of inserting it in the composer.
    pub upload_auto_send: bool,
    /// Keep the delete keys of recent uploads (`uploads.json`) to allow deleting them early.
    pub upload_history: bool,
    /// Up1 server (base URL) and its upload API key.
    pub upload_up1_server: String,
    pub upload_up1_api_key: String,
    /// Media previews: off, click to show, or automatic.
    pub media_previews: MediaMode,
    /// Per-provider switches (absent = on).
    pub media_providers: BTreeMap<String, bool>,
    /// Never show automatically in messages mentioning NSFW.
    pub media_nsfw_guard: bool,
    /// Load third-party players (iframes) without a click in automatic mode.
    pub media_iframes_auto: bool,
    /// Largest media file downloaded for a preview, in MB.
    pub media_max_mb: u32,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UploadTarget {
    #[default]
    Off,
    /// An Up1 server (share.riseup.net by default).
    Up1,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MediaMode {
    Off,
    #[default]
    Click,
    Auto,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SoundMode {
    #[default]
    Off,
    /// The desktop sound theme's `message-new-instant`.
    Theme,
    /// [`Prefs::sound_file`].
    File,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            theme: "system".into(),
            theme_accents: BTreeMap::new(),
            cyber_accent: "acid".into(),
            cyber_scanlines: true,
            cyber_text: BTreeMap::new(),
            cyber_sidebar_w: 264,
            cyber_nicklist_w: 232,
            cyber_nick_col: 124,
            cyber_row_pad: None,
            cyber_frameless: false,
            layout: "cozy".into(),
            notifications: true,
            show_join_part: true,
            show_nicklist: true,
            close_to_tray: false,
            close_to_tray_asked: false,
            font_scale: 1.0,
            monospace: false,
            time_format_24h: true,
            sync_read_state: true,
            connect_on_launch: true,
            update_automatically: true,
            restore_last_buffer: true,
            mark_all_read_menu: true,
            mark_all_read_confirm: true,
            tray_badge: true,
            title_unread_count: true,
            sidebar_unread_only: false,
            sidebar_unread_button: true,
            sidebar_unread_includes_low: false,
            respect_weechat_pinned: true,
            pinned_section: true,
            sidebar_group_by_server: true,
            sidebar_filter_field: false,
            sound: SoundMode::Off,
            sound_file: None,
            sound_when_focused: false,
            font_family: String::new(),
            mono_font_family: String::new(),
            custom_css: false,
            link_channels: true,
            colour_swatches: true,
            math: false,
            upload_target: UploadTarget::Off,
            upload_confirm: true,
            upload_strip_metadata: true,
            upload_hide_name: true,
            upload_auto_send: false,
            upload_history: true,
            upload_up1_server: up1::RISEUP.into(),
            upload_up1_api_key: up1::RISEUP_API_KEY.into(),
            media_previews: MediaMode::Click,
            media_providers: BTreeMap::new(),
            media_nsfw_guard: true,
            media_iframes_auto: false,
            media_max_mb: 10,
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
    /// Pinned buffers (full names), per profile id.
    pub pins: HashMap<String, Vec<String>>,
    /// Media previews on (`true`) or off in particular buffers (full names), per profile id.
    pub media_overrides: HashMap<String, HashMap<String, bool>>,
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
        // Close to tray was on already: kept, and never asked about (that check comes first).
        assert!(s.prefs.close_to_tray && !s.prefs.close_to_tray_asked);
        assert!(!s.profiles[0].has_ssh_secret);
        assert!(s.last_buffer.is_empty());
        // Phase 2 preferences.
        let p = &s.prefs;
        assert!(!p.sidebar_unread_only && p.sidebar_unread_button && !p.sidebar_unread_includes_low);
        assert!(p.respect_weechat_pinned && p.pinned_section && p.sidebar_group_by_server && !p.sidebar_filter_field);
        assert_eq!((p.sound, p.sound_file.as_deref(), p.sound_when_focused), (SoundMode::Off, None, false));
        assert!(p.font_family.is_empty() && p.mono_font_family.is_empty() && !p.custom_css);
        assert!(p.link_channels && p.colour_swatches && !p.math);
        assert!(s.pins.is_empty());
        // Phase 3 preferences.
        assert_eq!((p.upload_target, p.media_previews, p.media_max_mb), (UploadTarget::Off, MediaMode::Click, 10));
        assert!(p.upload_confirm && p.upload_strip_metadata && p.upload_hide_name && !p.upload_auto_send && p.upload_history);
        assert_eq!((p.upload_up1_server.as_str(), p.upload_up1_api_key.as_str()), (up1::RISEUP, up1::RISEUP_API_KEY));
        assert!(p.media_providers.is_empty() && p.media_nsfw_guard && !p.media_iframes_auto);
        assert!(s.media_overrides.is_empty());
        // Cyber theme preferences.
        assert_eq!(p.cyber_accent, "acid");
        assert!(p.theme_accents.is_empty());
        assert!(p.cyber_scanlines);
        assert!(p.cyber_text.is_empty());
        assert_eq!((p.cyber_sidebar_w, p.cyber_nicklist_w, p.cyber_nick_col), (264, 232, 124));
        assert_eq!(p.cyber_row_pad, None);
        assert!(!p.cyber_frameless);
        assert!(p.update_automatically);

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
            has_ssh_secret: false,
        });
        assert!(!s.migrate());
        assert_eq!(url(&s, "n"), "https://example.org/weechat");

        s.pins.insert("r".into(), vec!["irc.libera.#weechat".into()]);
        s.prefs.sound = SoundMode::File;
        s.prefs.sound_file = Some("/tmp/x.oga".into());
        s.prefs.font_family = "DejaVu Sans".into();
        let v = serde_json::to_value(&s).unwrap();
        assert_eq!(v["prefs"]["sound"], "file");
        s.prefs.media_previews = MediaMode::Auto;
        s.prefs.media_providers.insert("youtube".into(), false);
        s.media_overrides.entry("r".into()).or_default().insert("irc.libera.#nsfw".into(), false);
        let v = serde_json::to_value(&s).unwrap();
        assert_eq!((v["prefs"]["media_previews"].as_str(), v["prefs"]["upload_target"].as_str()), (Some("auto"), Some("off")));

        let json = serde_json::to_string(&s).unwrap();
        assert_eq!(serde_json::from_str::<Settings>(&json).unwrap(), s);
    }
}
