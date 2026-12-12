// Types mirroring the serde output of weechat-model and the app core (src-tauri/src/core.rs).

import type { ThemeId } from './looks';

export interface Span {
  text: string;
  /** WeeChat color name ("lightgreen"), terminal color number ("214") or option role ("@chat_nick"). */
  fg?: string;
  bg?: string;
  /** Bit set of ATTR flags. */
  attrs?: number;
  href?: string;
  /** IRC channel name when this span is a `#channel` / `&channel` token. */
  channel?: string;
}

export const ATTR = {
  BOLD: 1,
  REVERSE: 2,
  ITALIC: 4,
  UNDERLINE: 8,
  BLINK: 16,
  DIM: 32,
  EMPHASIS: 64,
  STRIKE: 128,
} as const;

export interface BufferMeta {
  id: number;
  name: string;
  short_name: string;
  label: string;
  number: number;
  free: boolean;
  hidden: boolean;
  title: Span[];
  modes: string;
  plugin: string;
  kind: string;
  server: string | null;
  nick: string | null;
  has_nicklist: boolean;
  nicklist_case_sensitive: boolean;
  input_multiline: boolean;
  last_read_line_id: number;
  local_variables: Record<string, string>;
  /** Keys of the buffer (free-content buffers such as fset): WeeChat key name → command. */
  keys: { key: string; command: string }[];
  /** WeeChat's own input line on this buffer, and the cursor in it. */
  input: string;
  input_position: number;
}

export interface LineView {
  id: number;
  y: number;
  /** ms since epoch */
  date: number;
  displayed: boolean;
  highlight: boolean;
  notify_level: number;
  prefix: Span[];
  message: Span[];
  tags: string[];
  nick: string | null;
  self_msg: boolean;
  event: boolean;
}

export interface NickGroupView {
  id: number;
  parent_id: number;
  sort_key: string;
  name: string;
  color: string | null;
  visible: boolean;
}

export interface NickView {
  id: number;
  group_id: number;
  name: string;
  prefix: string;
  prefix_color: string | null;
  color: string | null;
  visible: boolean;
}

export interface Nicklist {
  groups: NickGroupView[];
  nicks: NickView[];
}

export interface Hotlist {
  /** [low, message, private, highlight] */
  counts: [number, number, number, number];
}

export interface BufferSnapshot {
  meta: BufferMeta;
  lines: LineView[];
  nicklist: Nicklist;
  hotlist: Hotlist;
  has_more: boolean;
  /** Lines and nicklist fetched (absent in older recordings: loaded). */
  loaded?: boolean;
  /** The gap filled since the last visit (G19). */
  away?: Away | null;
}

/** Start at login (G25), as the desktop's autostart entry says. `tray`: start hidden in the
 *  tray (without an entry: what turning it on chooses). */
export interface Autostart {
  enabled: boolean;
  tray: boolean;
}

/** A profile in a settings file to import (G22), and whether one with its id exists here. */
export interface ImportProfile {
  id: string;
  name: string;
  exists: boolean;
}

/** Lines from while Blether was away were fetched (G19). */
export interface Away {
  /** Date (ms) of the newest line seen before. */
  after: number;
  /** WeeChat still held every line since. */
  complete: boolean;
}

export interface Version {
  weechat_version: string;
  weechat_version_git: string;
  weechat_version_number: number;
  relay_api_version: string;
  relay_api_version_number: number;
}

export type Delta =
  | { type: 'reset'; buffers: BufferSnapshot[]; version: Version | null }
  | { type: 'buffer_opened'; buffer: BufferSnapshot }
  | { type: 'buffer_loaded'; buffer: BufferSnapshot }
  | { type: 'buffer_away'; buffer_id: number; away: Away }
  | { type: 'buffer_updated'; meta: BufferMeta }
  | { type: 'buffer_closed'; buffer_id: number }
  | { type: 'buffer_order'; ids: number[] }
  | { type: 'line_added'; buffer_id: number; line: LineView }
  | { type: 'line_updated'; buffer_id: number; line: LineView }
  | { type: 'lines_prepended'; buffer_id: number; lines: LineView[]; has_more: boolean }
  | { type: 'lines_trimmed'; buffer_id: number; before_id: number }
  | { type: 'lines_cleared'; buffer_id: number }
  | { type: 'nick_group_upsert'; buffer_id: number; group: NickGroupView }
  | { type: 'nick_group_removed'; buffer_id: number; group_id: number }
  | { type: 'nick_upsert'; buffer_id: number; nick: NickView }
  | { type: 'nick_removed'; buffer_id: number; nick_id: number }
  | { type: 'hotlist'; buffer_id: number; hotlist: Hotlist };

export type ConnState = 'idle' | 'connecting' | 'connected' | 'reconnecting' | 'failed';

export type Problem =
  | { type: 'auth'; message: string }
  | { type: 'password_required' }
  | { type: 'totp_required' }
  | { type: 'totp_invalid' }
  | { type: 'untrusted_certificate'; fingerprint: string }
  /** Android: the SSH server's host key is not confirmed yet. */
  | { type: 'unknown_host_key'; fingerprint: string }
  | { type: 'unsupported_version'; version: string }
  | { type: 'no_common_hash_algo' }
  | { type: 'setup'; message: string };

export interface Status {
  state: ConnState;
  profile_id: string | null;
  message: string | null;
  retry_in_ms: number | null;
  problem: Problem | null;
  weechat_version: string | null;
  /** WeeChat announced the end of the connection: `/upgrade` (restarting) or `/quit` (stopped). */
  reason?: 'restarting' | 'stopped' | null;
  /** Round trip of the last keepalive ping, while connected. */
  latency_ms?: number | null;
  /** The buffers shown come from the local history, until WeeChat is synced (G19). */
  offline_history?: boolean;
}

/** A script loaded in WeeChat. */
export interface Script {
  name: string;
  version: string;
  description: string;
  author: string;
  license: string;
}

/** Versions and scripts of the connected WeeChat (`connection_info`). */
export interface ConnectionInfo {
  weechat_version: string | null;
  relay_api_version: string | null;
  scripts: Script[];
}

/** ssh asks for a password or key passphrase (answered with `answer_ssh_prompt`). */
export interface SshPrompt {
  id: number;
  profile_id: string;
  profile_name: string;
  destination: string;
  kind: 'password' | 'passphrase' | 'other';
  /** The prompt as ssh wrote it. */
  text: string;
  /** The key file, for passphrases. */
  key: string | null;
  /** The previous (typed or saved) answer was not accepted. */
  retry: boolean;
  can_save: boolean;
  /** Where a saved answer goes: the desktop keyring, or a plain file when there is none. */
  storage: 'keyring' | 'file';
}

export type UiEvent =
  | { kind: 'status'; status: Status }
  /** Model changes, in order: applied together, shown once. */
  | { kind: 'deltas'; deltas: Delta[] }
  | { kind: 'ssh_prompt'; prompt: SshPrompt }
  | { kind: 'ssh_prompt_done'; id: number }
  | { kind: 'profile'; profile: Profile }
  | { kind: 'close_ask' }
  | { kind: 'open_buffer'; buffer_id: number; text?: string }
  | { kind: 'system_font_scale'; scale: number }
  | { kind: 'mark_read'; buffer_id: number }
  | { kind: 'irc_link'; link: IrcLink }
  | { kind: 'all_read' };

/** An `irc://` or `ircs://` link to open (src-tauri/src/irc_link.rs). */
export interface IrcLink {
  tls: boolean;
  host: string;
  port: number | null;
  channels: string[];
  nick: string | null;
}

export type Target =
  | { type: 'remote'; url: string; pinned_cert?: string | null; proxy?: string | null }
  | { type: 'unix'; path: string }
  | {
      type: 'ssh';
      destination: string;
      port?: number | null;
      remote_socket?: string | null;
      remote_port?: number | null;
      /** Extra `ssh -o` options, e.g. "IdentityFile=~/.ssh/irc". */
      options?: string[];
      /** Android: the server's host key (`SHA256:…`), as confirmed. */
      host_key?: string | null;
      /** Android: the public line of the key Blether keeps for this connection. */
      public_key?: string | null;
    }
  | { type: 'managed'; dir?: string | null };

export interface Profile {
  id: string;
  name: string;
  target: Target;
  has_totp_secret: boolean;
  /** Keep the password in the keyring; otherwise it is asked for on connect. */
  remember_password: boolean;
  /** An SSH password or key passphrase is saved in the keyring. */
  has_ssh_secret?: boolean;
  /** "This computer": an IRC network was set up from Blether, or the offer skipped (G18). */
  onboarded?: boolean;
  /** Keep every line seen in history.db (G19). */
  history?: boolean;
}

/** "Set up your IRC" (G18): the networks offered and the nick to suggest. */
export interface IrcSetupInfo {
  presets: { key: string; label: string; host: string; port: number }[];
  nick: string;
}

export type IrcSignIn = { kind: 'none' } | { kind: 'nick_serv'; password: string } | { kind: 'sasl'; username: string; password: string };

/** The form sent to `setup_irc` (src-tauri/src/irc_setup.rs). */
export interface IrcSetupForm {
  name: string;
  host: string;
  port: number;
  tls: boolean;
  nick: string;
  sign_in: IrcSignIn;
  channels: string[];
  autoconnect: boolean;
  logs: boolean;
}

/** One theme's fine-tuning (Settings → the theme's section); null or absent = the theme's default. */
export interface Tuning {
  /** Size factors by `region` or `region.part` (lib/sizes.ts); absent = 1. */
  text?: Record<string, number>;
  /** Buffer list and member list widths in px, at 100% of their region. */
  sidebar_w?: number | null;
  nicklist_w?: number | null;
  /** Nick column width in px at 100% nick text (IRC grid). */
  nick_col?: number | null;
  /** Message row padding in px; null follows the message layout (Cozy 6, Classic IRC 2). */
  row_pad?: number | null;
  /** Space in px between the time and the nick (IRC grid); null = the theme's. */
  time_gap?: number | null;
  /** Space in px between the nick column and the message (IRC grid); null = the theme's. */
  nick_gap?: number | null;
  /** Nicks left-aligned, beside the time, rather than right-aligned in their column. */
  nick_left?: boolean | null;
  /** The theme's texture overlay (Cyber: scanlines). */
  texture?: boolean | null;
  /** The bar above the window's content. */
  bar?: boolean | null;
  /** Window buttons in the bar instead of the system title bar. */
  frameless?: boolean;
}

export interface Prefs {
  /** The look (lib/looks.ts): system, light, dark, cyber, river, constellation, console, threads,
   *  riso, abyss, concrete or ember. */
  theme: ThemeId;
  /** Each look's chosen accent by theme (lib/looks.ts); absent = the look's first accent. */
  theme_accents: Record<string, string>;
  /** Cyber theme: accent pair (Acid yellow, Ice cyan, Blood red). */
  cyber_accent: 'acid' | 'ice' | 'blood';
  /** Each theme's sizes, layout, bar, frame and texture, by theme (lib/looks.ts `tuningOf`);
   *  absent = the theme's defaults. */
  theme_tuning: Record<string, Tuning>;
  layout: 'cozy' | 'compact';
  notifications: boolean;
  show_join_part: boolean;
  /** Lines WeeChat's filters (/filter) hide are hidden here too; off, they show dimmed. */
  hide_filtered_lines: boolean;
  /** Clicking a member opens a private chat with them (off: mentions them). */
  nick_click_query: boolean;
  /** Android: a swipe right across the chat opens the buffer list (left closes it). */
  swipe_drawer: boolean;
  show_nicklist: boolean;
  close_to_tray: boolean;
  /** The user chose about close_to_tray (asked on first close): don't ask again. */
  close_to_tray_asked: boolean;
  font_scale: number;
  monospace: boolean;
  time_format_24h: boolean;
  sync_read_state: boolean;
  connect_on_launch: boolean;
  /** Android: keep the connection in the background (foreground service). */
  background_connection: boolean;
  /** Android: connect to the last connection when the phone starts (needs background_connection). */
  connect_on_boot: boolean;
  /** Android: the background connection's notification also lists the latest highlights. */
  highlights_in_service: boolean;
  /** AppImage: download and install new releases; they take effect on restart. */
  update_automatically: boolean;
  /** `releases` or `main`; unset: the channel chosen at install, else releases. */
  update_channel?: string | null;
  restore_last_buffer: boolean;
  mark_all_read_menu: boolean;
  mark_all_read_confirm: boolean;
  tray_badge: boolean;
  title_unread_count: boolean;
  sidebar_unread_only: boolean;
  sidebar_unread_button: boolean;
  sidebar_unread_includes_low: boolean;
  respect_weechat_pinned: boolean;
  pinned_section: boolean;
  sidebar_group_by_server: boolean;
  sidebar_filter_field: boolean;
  sound: 'off' | 'theme' | 'file';
  sound_file: string | null;
  sound_when_focused: boolean;
  font_family: string;
  mono_font_family: string;
  custom_css: boolean;
  link_channels: boolean;
  colour_swatches: boolean;
  math: boolean;
  /** Buffers hidden in WeeChat are listed in a "Hidden" sidebar section. */
  show_hidden_buffers: boolean;
  /** Buttons for the keys of free-content buffers (fset, script…). */
  show_buffer_keys: boolean;
  /** A note under the composer with WeeChat's own input line. */
  show_weechat_input: boolean;
  /** Keep unsent text and sent lines per buffer across restarts (drafts.json). */
  keep_drafts: boolean;
  paste_confirm_lines: number;
  paste_upload_lines: number;
  mentions_history: boolean;
  mentions_history_days: number;
  history_days: number;
  watch_join: boolean;
  watch_message: boolean;
  watch_quit: boolean;
  upload_target: 'off' | 'up1';
  upload_confirm: boolean;
  upload_strip_metadata: boolean;
  upload_hide_name: boolean;
  upload_auto_send: boolean;
  upload_history: boolean;
  upload_up1_server: string;
  upload_up1_api_key: string;
  media_previews: 'off' | 'click' | 'auto';
  /** Provider id → on/off (absent = on). */
  media_providers: Record<string, boolean>;
  media_nsfw_guard: boolean;
  media_iframes_auto: boolean;
  media_max_mb: number;
}

/** A message search hit (src-tauri `BufferHit`). */
export interface SearchHit {
  buffer_id: number;
  line_id: number;
  date: number;
  nick: string | null;
  /** The text around the first match; `ranges` are the matches in it, in characters. */
  snippet: string;
  ranges: [number, number][];
  highlight: boolean;
}

export interface SearchResults {
  hits: SearchHit[];
  truncated: boolean;
}

/** A line that mentioned the user, from the mention history (mentions.jsonl). */
export interface Mention {
  profile: string;
  date: number;
  /** Buffer full name and short label. */
  buffer: string;
  label: string;
  line_id: number;
  nick: string | null;
  text: string;
}

/** Notifications in one buffer against the global settings (G12). */
export type NotifyOverride = 'mute' | 'always';

export interface Settings {
  version: number;
  profiles: Profile[];
  last_profile: string | null;
  prefs: Prefs;
  /** Full name of the buffer viewed last, per profile id. */
  last_buffer: Record<string, string>;
  /** Pinned buffers (full names), per profile id. */
  pins: Record<string, string[]>;
  /** Previews on/off in particular buffers (full names), per profile id. */
  media_overrides: Record<string, Record<string, boolean>>;
  notify_overrides: Record<string, Record<string, NotifyOverride>>;
  /** When the Mentions view was last opened (ms), per profile id. */
  mentions_seen: Record<string, number>;
  /** Watched nicks, per profile id (G17). */
  watch: Record<string, string[]>;
}

export interface Completion {
  context: string | null;
  base_word: string;
  position_replace: number;
  add_space: boolean;
  list: string[];
}

export interface ManagedStatus {
  weechat_version: string | null;
  provisioned: boolean;
  active: boolean;
  dir: string;
  socket: string;
  unit_installed: boolean;
}

/** A file held for the upload sheet. */
export interface Prepared {
  id: string;
  name: string;
  size: number;
  mime: string;
  /** `blether-media:` URL of an image, for the thumbnail. */
  preview: string | null;
}

export interface UploadRecord {
  ident: string;
  delkey: string;
  server: string;
  name: string;
  link: string;
  /** ms since epoch */
  time: number;
  /** The link that deletes it from the server (src/upload.rs `Share`). */
  delete_link: string | null;
  /** When the server deletes it by itself, ms since epoch. */
  expires: number;
}

/** A fetched media preview (src/media.rs `Preview`). */
export interface MediaPreview {
  kind: 'image' | 'audio' | 'video' | 'text';
  src: string | null;
  mime: string;
  bytes: number | null;
  width: number | null;
  height: number | null;
  name: string | null;
  files: { name: string; text: string; truncated: boolean }[];
}
