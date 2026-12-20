//! Connection profiles and preferences, stored as JSON in `$XDG_CONFIG_HOME/blether/`.
//! Secrets (passwords, TOTP secrets) are never stored here; see [`crate::secrets`].

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Target {
    /// `https://host:port` or `http://host:port`.
    Remote {
        url: String,
        /// Pinned certificate fingerprint (hex SHA-256) for self-signed relays.
        #[serde(default)]
        pinned_cert: Option<String>,
        /// Reach the relay (and fetch previews, upload) through this proxy: `socks5://`,
        /// `socks5h://` or `http://` with host and port (G23).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        proxy: Option<String>,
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
        /// Android, whose tunnel is Blether's own (blether-ssh): the server's host key
        /// (`SHA256:…`) as the user confirmed it. On the desktop ssh's known_hosts decides.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        host_key: Option<String>,
        /// Android: the public line of the key Blether keeps for this connection, to copy into
        /// the server's authorized_keys; its private half is in the secret store.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        public_key: Option<String>,
    },
    /// The app-managed `weechat-headless` (systemd user service).
    Managed {
        #[serde(default)]
        dir: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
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
    /// Whether WeeChat's `/secure` passphrase is saved, to decrypt its secured data when
    /// WeeChat started without it.
    #[serde(default)]
    pub has_secure_passphrase: bool,
    /// The built-in WeeChat: an IRC network was set up from Blether, or the offer was skipped (G18).
    #[serde(default)]
    pub onboarded: bool,
    /// Keep every line seen in `history.db` (data directory) for offline reading, older
    /// lines and search beyond WeeChat (G19).
    #[serde(default)]
    pub history: bool,
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct Prefs {
    /// `system`, `light`, `dark`, `cyber`, `river`, `constellation`, `console`, `threads`, `riso`,
    /// `abyss`, `concrete` or `ember` (ui/src/lib/looks.ts).
    pub theme: String,
    /// Each look's chosen accent, by theme (absent = the look's first accent).
    pub theme_accents: BTreeMap<String, String>,
    /// Cyber theme accent: `acid`, `ice` or `blood`.
    pub cyber_accent: String,
    /// Each theme's sizes, layout, bar, frame and texture, by theme (absent = the theme's
    /// defaults, ui/src/lib/looks.ts).
    pub theme_tuning: BTreeMap<String, Tuning>,
    /// Before 0.4 Cyber's tuning lived in these; read once into `theme_tuning["cyber"]`
    /// ([`Prefs::fold_legacy_cyber`]) and never written again.
    #[serde(skip_serializing)]
    pub cyber_scanlines: Option<bool>,
    #[serde(skip_serializing)]
    pub cyber_text: Option<BTreeMap<String, f32>>,
    #[serde(skip_serializing)]
    pub cyber_sidebar_w: Option<u16>,
    #[serde(skip_serializing)]
    pub cyber_nicklist_w: Option<u16>,
    #[serde(skip_serializing)]
    pub cyber_nick_col: Option<u16>,
    #[serde(skip_serializing)]
    pub cyber_row_pad: Option<u8>,
    #[serde(skip_serializing)]
    pub cyber_frameless: Option<bool>,
    /// `cozy` or `compact`.
    pub layout: String,
    /// Animations: `system` (as the desktop or phone says), `reduce` (none) or `full`.
    pub motion: String,
    /// Android: lock Blether (fingerprint or the phone's PIN) when it comes back on screen:
    /// `off`, `now`, `1m` or `5m` (after that long off screen).
    pub app_lock: String,
    pub notifications: bool,
    pub show_join_part: bool,
    /// Lines WeeChat's filters (`/filter`) hide are hidden here too; off, they show dimmed.
    pub hide_filtered_lines: bool,
    /// Clicking a member opens a private chat with them (off: mentions them).
    pub nick_click_query: bool,
    /// Android: a swipe right across the chat opens the buffer list (left closes it).
    pub swipe_drawer: bool,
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
    /// Android: keep the connection open in the background (a foreground service with a
    /// persistent notification); off, Blether disconnects five minutes after leaving the screen.
    pub background_connection: bool,
    /// Android: connect to the last connection when the phone starts, in the background
    /// (only with `background_connection`, whose service keeps Blether running).
    pub connect_on_boot: bool,
    /// Android: the background connection's notification also lists the latest highlights
    /// and private messages (only with `background_connection`, whose notification it is).
    pub highlights_in_service: bool,
    /// AppImage and install-script installs: download and install updates (see updates.rs).
    pub update_automatically: bool,
    /// What to update to: `releases` or `main`; unset: the channel chosen at install, else
    /// releases. A string, so a value from a newer Blether does not make settings unreadable.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub update_channel: Option<String>,
    /// Android: look for a newer APK on the channel, once a day when Blether comes on screen,
    /// and offer it (Settings → About; off by default).
    pub check_updates: bool,
    /// Android: act on pushes from a UnifiedPush distributor (A1, Settings → Notifications;
    /// off by default). Off, the setup is hidden and a push is ignored.
    pub push_notifications: bool,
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
    /// Buffers with a highlight or private message are listed in a Highlights section under
    /// Mentions until read and left; then they go back under their server.
    pub sidebar_highlights_on_top: bool,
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
    /// List buffers hidden in WeeChat in a "Hidden" sidebar section.
    pub show_hidden_buffers: bool,
    /// Buttons for the keys of free-content buffers (`fset`, `script`…).
    pub show_buffer_keys: bool,
    /// A note under the composer with WeeChat's own input line on the buffer.
    pub show_weechat_input: bool,
    /// Keep unsent text and sent lines per buffer in `drafts.json` (data directory).
    pub keep_drafts: bool,
    /// Ask before sending text that becomes more than this many messages (0 = never).
    pub paste_confirm_lines: u32,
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
    /// Offer to upload pasted text with more lines than this, or over 10 KB (0 = never).
    pub paste_upload_lines: u32,
    /// Keep highlighted lines in `mentions.jsonl` (data directory) for the Mentions view.
    pub mentions_history: bool,
    /// Days mentions are kept (0 = forever).
    pub mentions_history_days: u32,
    /// Days lines are kept in `history.db` (0 = forever).
    pub history_days: u32,
    /// Alerts for watched nicks: joining a channel, a message anywhere, leaving IRC.
    pub watch_join: bool,
    pub watch_message: bool,
    pub watch_quit: bool,
    /// Media previews: off, click to show, or automatic.
    pub media_previews: MediaMode,
    /// Per-provider switches (absent = on).
    pub media_providers: BTreeMap<String, bool>,
    /// Never show automatically in messages mentioning NSFW.
    pub media_nsfw_guard: bool,
    /// Load third-party players (iframes) without a click in automatic mode.
    pub media_iframes_auto: bool,
    /// Largest media file downloaded for a preview, in MB (1 to [`MEDIA_MAX_MB`], as the
    /// page allows: a hand-edited or imported file cannot ask for more).
    #[serde(deserialize_with = "media_mb")]
    pub media_max_mb: u32,
}

/// The most [`Prefs::media_max_mb`] can be.
pub const MEDIA_MAX_MB: u32 = 200;

fn media_mb<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u32, D::Error> {
    Ok(u32::deserialize(d)?.clamp(1, MEDIA_MAX_MB))
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum UploadTarget {
    #[default]
    Off,
    /// An Up1 server (share.riseup.net by default).
    Up1,
}

/// One theme's fine-tuning (Settings → the theme's own section). `None` = the theme's default.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct Tuning {
    /// Size factors by `region` or `region.part` (ui/src/lib/sizes.ts; absent = 1).
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub text: BTreeMap<String, f32>,
    /// Buffer list and member list widths in px, at 100% of their region.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sidebar_w: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nicklist_w: Option<u16>,
    /// Nick column width in px at 100% nick text (IRC grid).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nick_col: Option<u16>,
    /// Message row padding in px (`None` = from `layout`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub row_pad: Option<u8>,
    /// Space in px between the time and the nick (IRC grid; `None` = the theme's).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub time_gap: Option<u8>,
    /// Space in px between the nick column and the message (IRC grid; `None` = the theme's).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nick_gap: Option<u8>,
    /// Nicks left-aligned, beside the time, rather than right-aligned in their column.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nick_left: Option<bool>,
    /// The theme's texture overlay (Cyber: scanlines).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub texture: Option<bool>,
    /// The bar above the window's content.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bar: Option<bool>,
    /// Window buttons in the bar instead of the system title bar.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub frameless: bool,
}

impl Prefs {
    /// Connect when the phone starts (Android): asked for, and possible.
    pub fn boots(&self) -> bool {
        self.connect_on_boot && self.background_connection
    }

    /// After how many seconds off screen Blether locks (Android), or None when it does not.
    pub fn lock_after(&self) -> Option<u32> {
        match self.app_lock.as_str() {
            "now" => Some(0),
            "1m" => Some(60),
            "5m" => Some(300),
            _ => None,
        }
    }

    /// Highlights in the background connection's notification (Android): asked for, and
    /// possible.
    pub fn service_highlights(&self) -> bool {
        self.highlights_in_service && self.background_connection
    }

    /// The current theme draws its own window buttons (no system title bar).
    pub fn frameless(&self) -> bool {
        self.theme_tuning.get(&self.theme).is_some_and(|t| t.frameless)
    }

    /// Moves the pre-0.4 `cyber_*` fields into `theme_tuning["cyber"]` (values equal to Cyber's
    /// defaults become `None`); returns whether there was anything to move.
    pub fn fold_legacy_cyber(&mut self) -> bool {
        let text = self.cyber_text.take();
        let (scan, side, nick_list, col, pad, frameless) = (
            self.cyber_scanlines.take(),
            self.cyber_sidebar_w.take(),
            self.cyber_nicklist_w.take(),
            self.cyber_nick_col.take(),
            self.cyber_row_pad.take(),
            self.cyber_frameless.take(),
        );
        let any = text.is_some() || scan.is_some() || side.is_some() || nick_list.is_some() || col.is_some() || pad.is_some() || frameless.is_some();
        if !any || self.theme_tuning.contains_key("cyber") {
            return any;
        }
        let t = Tuning {
            text: text.unwrap_or_default(),
            sidebar_w: side.filter(|&w| w != 264),
            nicklist_w: nick_list.filter(|&w| w != 232),
            nick_col: col.filter(|&w| w != 124),
            row_pad: pad,
            texture: scan.filter(|&on| !on),
            bar: None,
            frameless: frameless.unwrap_or(false),
            ..Tuning::default()
        };
        if t != Tuning::default() {
            self.theme_tuning.insert("cyber".into(), t);
        }
        true
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum MediaMode {
    Off,
    #[default]
    Click,
    Auto,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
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
            // Android starts in Cyber, whose look its notifications share.
            theme: if cfg!(target_os = "android") { "cyber" } else { "system" }.into(),
            theme_accents: BTreeMap::new(),
            cyber_accent: "acid".into(),
            theme_tuning: BTreeMap::new(),
            cyber_scanlines: None,
            cyber_text: None,
            cyber_sidebar_w: None,
            cyber_nicklist_w: None,
            cyber_nick_col: None,
            cyber_row_pad: None,
            cyber_frameless: None,
            layout: "cozy".into(),
            motion: "system".into(),
            app_lock: "off".into(),
            notifications: true,
            show_join_part: true,
            hide_filtered_lines: true,
            nick_click_query: true,
            swipe_drawer: true,
            show_nicklist: true,
            close_to_tray: false,
            close_to_tray_asked: false,
            font_scale: 1.0,
            monospace: false,
            time_format_24h: true,
            sync_read_state: true,
            connect_on_launch: true,
            background_connection: false,
            connect_on_boot: false,
            highlights_in_service: false,
            update_automatically: true,
            update_channel: None,
            check_updates: false,
            push_notifications: false,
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
            sidebar_highlights_on_top: false,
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
            show_hidden_buffers: false,
            show_buffer_keys: true,
            show_weechat_input: false,
            keep_drafts: true,
            paste_confirm_lines: 5,
            paste_upload_lines: 15,
            mentions_history: true,
            mentions_history_days: 30,
            history_days: 90,
            watch_join: true,
            watch_message: false,
            watch_quit: false,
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

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct Settings {
    /// Format version, for one-time migrations ([`Settings::migrate`]).
    pub version: u32,
    pub profiles: Vec<Profile>,
    /// The profiles connected (or connecting) when Blether last ran, in the order they were
    /// opened: connected again on launch.
    pub open_profiles: Vec<String>,
    /// Before several connections (version 2): the one profile connected on launch.
    #[serde(skip_serializing)]
    #[schemars(skip)]
    pub last_profile: Option<String>,
    pub prefs: Prefs,
    /// Full name of the buffer last viewed, per profile id.
    pub last_buffer: HashMap<String, String>,
    /// Pinned buffers (full names), per profile id.
    pub pins: HashMap<String, Vec<String>>,
    /// Media previews on (`true`) or off in particular buffers (full names), per profile id.
    pub media_overrides: HashMap<String, HashMap<String, bool>>,
    /// Notifications muted or always on in particular buffers (full names), per profile id.
    pub notify_overrides: HashMap<String, HashMap<String, NotifyOverride>>,
    /// When the Mentions view was last opened (ms since the epoch), per profile id.
    pub mentions_seen: HashMap<String, i64>,
    /// Watched nicks, per profile id (G17).
    pub watch: HashMap<String, Vec<String>>,
}

/// A buffer's notifications against the global settings: none at all, or for every message
/// (not only highlights and private messages).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum NotifyOverride {
    Mute,
    Always,
}

/// Current [`Settings::version`].
pub const VERSION: u32 = 2;

pub fn dir() -> PathBuf {
    weechat_local::config_home().join("blether")
}

fn path() -> PathBuf {
    dir().join("settings.json")
}

impl Settings {
    pub fn load() -> Settings {
        let fresh = || Settings { version: VERSION, ..Settings::default() };
        let Ok(bytes) = std::fs::read(path()) else { return fresh() };
        let mut s = match serde_json::from_slice::<Settings>(&bytes) {
            Ok(s) => s,
            Err(e) => {
                // Unreadable (damaged, or written by a newer version with a value this one does
                // not know): keep it aside, or the next save would replace every profile.
                let aside = path().with_extension(format!("json.unreadable-{}", std::process::id()));
                let kept = std::fs::rename(path(), &aside);
                tracing::warn!("cannot read {}: {e}; starting with default settings (kept as {}: {kept:?})", path().display(), aside.display());
                return fresh();
            }
        };
        let folded = s.prefs.fold_legacy_cyber();
        if (s.migrate() || folded)
            && let Err(e) = s.save()
        {
            // Migrated again at the next start.
            tracing::warn!("cannot save the migrated settings to {}: {e}", path().display());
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
        if self.version < 1 {
            for p in &mut self.profiles {
                if let Target::Remote { url, .. } = &mut p.target {
                    *url = with_explicit_port(url, 9000);
                }
            }
        }
        // v2: several connections at once; the last profile is the one open.
        if self.version < 2 && self.open_profiles.is_empty() {
            self.open_profiles = self.last_profile.take().filter(|id| self.profiles.iter().any(|p| &p.id == id)).into_iter().collect();
        }
        self.last_profile = None;
        self.version = VERSION;
        true
    }

    /// Write `settings.json`, readable only by the user (0600 in a 0700 directory): it names
    /// servers, SSH destinations and proxies, and holds the Up1 API key.
    pub fn save(&self) -> std::io::Result<()> {
        crate::drafts::private_dir(&dir())?;
        crate::drafts::write_private(&path(), &serde_json::to_vec_pretty(self)?)
    }

    pub fn profile(&self, id: &str) -> Option<&Profile> {
        self.profiles.iter().find(|p| p.id == id)
    }

    /// A profile is open now (connected on launch), after those opened before it.
    pub fn set_open(&mut self, profile_id: &str, open: bool) {
        self.open_profiles.retain(|p| p != profile_id);
        if open {
            self.open_profiles.push(profile_id.to_owned());
        }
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
    // `user:pass@host`: the colon of the credentials is not a port's.
    let host = authority.rsplit_once('@').map_or(authority, |(_, host)| host);
    let has_port = match host.rsplit_once(']') {
        Some((_, after)) => after.starts_with(':'),
        None => host.contains(':'),
    };
    if has_port || host.is_empty() {
        return url.to_owned();
    }
    format!("{scheme}://{authority}:{port}{tail}")
}

/// Random bytes from the system (an error, not a panic, when it has none to give).
pub fn random_bytes(n: usize) -> Result<Vec<u8>, String> {
    let mut buf = vec![0u8; n];
    getrandom::fill(&mut buf).map_err(|e| format!("no randomness: {e}"))?;
    Ok(buf)
}

/// Random URL-safe token (for profile ids and generated passwords).
pub fn random_token(bytes: usize) -> Result<String, String> {
    use base64::Engine;
    Ok(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(random_bytes(bytes)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn connect_on_boot_needs_the_background_connection() {
        let p = |connect_on_boot, background_connection| Prefs { connect_on_boot, background_connection, ..Prefs::default() };
        assert!(!Prefs::default().boots(), "off by default");
        assert!(p(true, true).boots());
        assert!(!p(true, false).boots() && !p(false, true).boots());
        let h = |highlights_in_service, background_connection| Prefs { highlights_in_service, background_connection, ..Prefs::default() };
        assert!(!Prefs::default().service_highlights(), "off by default");
        assert!(h(true, true).service_highlights());
        assert!(!h(true, false).service_highlights() && !h(false, true).service_highlights());
    }

    #[test]
    fn a_version_1_file_keeps_its_last_profile_open() {
        let mut s: Settings =
            serde_json::from_str(r#"{"version":1,"profiles":[{"id":"a","name":"A","target":{"type":"unix","path":"/x"}}],"last_profile":"a"}"#)
                .unwrap();
        assert!(s.migrate());
        assert_eq!(s.open_profiles, ["a"]);
        let mut gone: Settings = serde_json::from_str(r#"{"version":1,"profiles":[],"last_profile":"a"}"#).unwrap();
        assert!(gone.migrate());
        assert!(gone.open_profiles.is_empty(), "a profile deleted since is not opened");
        let mut s = Settings::default();
        s.set_open("a", true);
        s.set_open("b", true);
        s.set_open("a", true);
        assert_eq!(s.open_profiles, ["b", "a"]);
        s.set_open("b", false);
        assert_eq!(s.open_profiles, ["a"]);
    }

    #[test]
    fn roundtrip_and_defaults() {
        let s: Settings = serde_json::from_str(r#"{"profiles":[{"id":"a","name":"A","target":{"type":"remote","url":"https://x:9000"}}]}"#).unwrap();
        assert_eq!(s.profiles[0].target, Target::Remote { url: "https://x:9000".into(), pinned_cert: None, proxy: None });
        assert!(s.prefs.notifications);
        let json = serde_json::to_string(&s).unwrap();
        assert_eq!(serde_json::from_str::<Settings>(&json).unwrap(), s);
        assert_eq!(random_token(18).unwrap().len(), 24);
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
        assert!(!p.sidebar_highlights_on_top);
        assert_eq!((p.sound, p.sound_file.as_deref(), p.sound_when_focused), (SoundMode::Off, None, false));
        assert!(p.font_family.is_empty() && p.mono_font_family.is_empty() && !p.custom_css);
        assert!(p.link_channels && p.colour_swatches && !p.math);
        assert!(s.pins.is_empty());
        // Phase 3 preferences.
        assert_eq!((p.upload_target, p.media_previews, p.media_max_mb), (UploadTarget::Off, MediaMode::Click, 10));
        let big: Prefs = serde_json::from_value(serde_json::json!({ "media_max_mb": 100_000 })).unwrap();
        let none: Prefs = serde_json::from_value(serde_json::json!({ "media_max_mb": 0 })).unwrap();
        assert_eq!((big.media_max_mb, none.media_max_mb), (MEDIA_MAX_MB, 1), "within what the page allows");
        assert!(p.upload_confirm && p.upload_strip_metadata && p.upload_hide_name && !p.upload_auto_send && p.upload_history);
        assert_eq!((p.upload_up1_server.as_str(), p.upload_up1_api_key.as_str()), (up1::RISEUP, up1::RISEUP_API_KEY));
        assert!(p.media_providers.is_empty() && p.media_nsfw_guard && !p.media_iframes_auto);
        assert!(s.media_overrides.is_empty() && s.notify_overrides.is_empty());
        // Cyber theme preferences.
        assert_eq!(p.cyber_accent, "acid");
        assert!(p.theme_accents.is_empty());
        assert!(p.theme_tuning.is_empty());
        assert!(p.update_automatically);
        // Ergonomics, phase 1.
        assert!(!p.show_hidden_buffers && p.show_buffer_keys && !p.show_weechat_input && p.keep_drafts);
        // Ergonomics, phase 2.
        assert_eq!((p.paste_confirm_lines, p.paste_upload_lines), (5, 15));
        // Phase 3.
        assert_eq!((p.mentions_history, p.mentions_history_days), (true, 30));
        assert!(s.mentions_seen.is_empty() && s.watch.is_empty());
        assert!(p.watch_join && !p.watch_message && !p.watch_quit);
        // Phase 4.
        assert_eq!(p.history_days, 90);
        assert!(s.profiles.iter().all(|p| !p.history));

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
        // Credentials in the URL: their colon is not a port.
        assert_eq!(with_explicit_port("https://u:p@x.example", 9000), "https://u:p@x.example:9000");
        assert_eq!(with_explicit_port("https://u:p@x.example:8443/w", 9000), "https://u:p@x.example:8443/w");
        assert_eq!(with_explicit_port("http://u@[::1]/", 9000), "http://u@[::1]:9000/");
        assert_eq!(s.version, VERSION);
        // v2: the last profile is the one open, and the old key is not written again.
        assert_eq!((s.open_profiles.as_slice(), s.last_profile.as_deref()), (["r".to_owned()].as_slice(), None));
        assert!(!serde_json::to_string(&s).unwrap().contains("last_profile"));
        // Only once: a port-less URL saved after migrating keeps its standard-port meaning.
        s.upsert(Profile {
            id: "n".into(),
            name: "N".into(),
            target: Target::Remote { url: "https://example.org/weechat".into(), pinned_cert: None, proxy: None },
            has_totp_secret: false,
            remember_password: false,
            has_ssh_secret: false,
            has_secure_passphrase: false,
            onboarded: false,
            history: false,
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
        s.notify_overrides.entry("r".into()).or_default().insert("irc.libera.#busy".into(), NotifyOverride::Mute);
        s.notify_overrides.entry("r".into()).or_default().insert("irc.libera.#quiet".into(), NotifyOverride::Always);
        let v = serde_json::to_value(&s).unwrap();
        assert_eq!((v["prefs"]["media_previews"].as_str(), v["prefs"]["upload_target"].as_str()), (Some("auto"), Some("off")));
        assert_eq!(
            (v["notify_overrides"]["r"]["irc.libera.#busy"].as_str(), v["notify_overrides"]["r"]["irc.libera.#quiet"].as_str()),
            (Some("mute"), Some("always"))
        );

        let json = serde_json::to_string(&s).unwrap();
        assert_eq!(serde_json::from_str::<Settings>(&json).unwrap(), s);
    }

    #[test]
    fn update_channel_is_any_string() {
        // Not written until chosen, so older Blethers never see it.
        assert!(!serde_json::to_string(&Prefs::default()).unwrap().contains("update_channel"));
        // A value a newer Blether may write still loads (updates.rs treats it as releases).
        let p: Prefs = serde_json::from_str(r#"{"update_channel":"nightly"}"#).unwrap();
        assert_eq!(p.update_channel.as_deref(), Some("nightly"));
        let main = Prefs { update_channel: Some("main".into()), ..Prefs::default() };
        let back: Prefs = serde_json::from_str(&serde_json::to_string(&main).unwrap()).unwrap();
        assert_eq!(back.update_channel.as_deref(), Some("main"));
    }

    #[test]
    fn cyber_tuning_from_0_3() {
        // A 0.3 file: Cyber's tuning in the cyber_* fields, defaults written out too.
        let mut p: Prefs = serde_json::from_str(
            r#"{"theme":"cyber","cyber_accent":"ice","cyber_scanlines":false,"cyber_text":{"messages":1.5,"sidebar.names":0.75},
                "cyber_sidebar_w":300,"cyber_nicklist_w":232,"cyber_nick_col":124,"cyber_row_pad":4,"cyber_frameless":true}"#,
        )
        .unwrap();
        assert!(p.fold_legacy_cyber());
        let t = &p.theme_tuning["cyber"];
        assert_eq!(t.text, BTreeMap::from([("messages".into(), 1.5), ("sidebar.names".into(), 0.75)]));
        assert_eq!((t.sidebar_w, t.nicklist_w, t.nick_col, t.row_pad), (Some(300), None, None, Some(4)));
        assert_eq!((t.texture, t.bar, t.frameless), (Some(false), None, true));
        assert_eq!(p.cyber_accent, "ice");
        // Written back without the old fields, and read again unchanged.
        let v = serde_json::to_value(&p).unwrap();
        assert!(v.get("cyber_text").is_none() && v.get("cyber_frameless").is_none());
        // Only what differs from the theme's defaults is written.
        assert_eq!(
            v["theme_tuning"]["cyber"],
            serde_json::json!({"text":{"messages":1.5,"sidebar.names":0.75},"sidebar_w":300,"row_pad":4,"texture":false,"frameless":true})
        );
        let mut again: Prefs = serde_json::from_value(v).unwrap();
        assert!(!again.fold_legacy_cyber());
        assert_eq!(again, p);

        // Only Cyber's defaults: nothing to keep.
        let mut d: Prefs =
            serde_json::from_str(r#"{"cyber_scanlines":true,"cyber_text":{},"cyber_sidebar_w":264,"cyber_nicklist_w":232,"cyber_nick_col":124,"cyber_row_pad":null,"cyber_frameless":false}"#).unwrap();
        assert!(d.fold_legacy_cyber());
        assert!(d.theme_tuning.is_empty());
    }
}
