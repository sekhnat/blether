// Generated from the Rust types Blether sends to the page; do not edit. To regenerate:
//   cargo run -q -p blether --example ui_contract | node ui/scripts/gen-types.mjs

/**
 * Where secrets end up; shown in the UI.
 */
export type Backend = 'keyring' | 'file';
/**
 * Why a certificate that is not pinned was refused.
 */
export type CertProblem = 'untrusted' | 'expired' | 'name_mismatch';
export type ConnState = 'idle' | 'connecting' | 'connected' | 'reconnecting' | 'failed';
/**
 * Incremental update for the UI.
 */
export type Delta =
  | {
      buffers: BufferSnapshot[];
      type: 'reset';
      version: Version | null;
    }
  | {
      buffer: BufferSnapshot;
      type: 'buffer_opened';
    }
  | {
      meta: BufferMeta;
      type: 'buffer_updated';
    }
  | {
      buffer_id: number;
      type: 'buffer_closed';
    }
  | {
      ids: number[];
      type: 'buffer_order';
    }
  | {
      buffer_id: number;
      line: LineView;
      type: 'line_added';
    }
  | {
      buffer_id: number;
      line: LineView;
      type: 'line_updated';
    }
  | {
      buffer_id: number;
      has_more: boolean;
      lines: LineView[];
      type: 'lines_prepended';
    }
  | {
      buffer: BufferSnapshot;
      type: 'buffer_loaded';
    }
  | {
      away: Away;
      buffer_id: number;
      type: 'buffer_away';
    }
  | {
      before_id: number;
      buffer_id: number;
      type: 'lines_trimmed';
    }
  | {
      buffer_id: number;
      line: LineView;
      type: 'line_inserted';
    }
  | {
      buffer_id: number;
      type: 'lines_cleared';
    }
  | {
      buffer_id: number;
      group: NickGroupView;
      type: 'nick_group_upsert';
    }
  | {
      buffer_id: number;
      group_id: number;
      type: 'nick_group_removed';
    }
  | {
      buffer_id: number;
      nick: NickView;
      type: 'nick_upsert';
    }
  | {
      buffer_id: number;
      nick_id: number;
      type: 'nick_removed';
    }
  | {
      buffer_id: number;
      hotlist: Hotlist;
      type: 'hotlist';
    };
/**
 * WeeChat announced the end of the connection.
 */
export type DropReason = 'restarting' | 'stopped';
export type MediaMode = 'off' | 'click' | 'auto';
/**
 * A buffer's notifications against the global settings: none at all, or for every message
 * (not only highlights and private messages).
 */
export type NotifyOverride = 'mute' | 'always';
/**
 * The kind of an option, told from the values `/set <option> ` completes.
 */
export type OptionKind = ('boolean' | 'integer' | 'color' | 'string') | 'enum';
/**
 * What the page receives: an event, and the connection (profile id) it is about; none for the app's own events.
 */
export type PageEvent = {
  profile_id?: string;
} & UiEvent;
/**
 * Events pushed to the UI.
 */
export type UiEvent =
  | {
      kind: 'status';
      status: Status;
    }
  | {
      deltas: Delta[];
      kind: 'deltas';
    }
  | {
      kind: 'ssh_prompt';
      prompt: SshPrompt;
    }
  | {
      id: number;
      kind: 'ssh_prompt_done';
    }
  | {
      kind: 'secure_prompt';
      prompt: SecurePrompt;
    }
  | {
      id: number;
      kind: 'secure_prompt_done';
    }
  | {
      kind: 'profile';
      profile: Profile;
    }
  | {
      kind: 'close_ask';
    }
  | {
      buffer_id: number;
      kind: 'open_buffer';
      text?: string | null;
    }
  | {
      kind: 'share';
      path?: string | null;
      text?: string | null;
      /**
       * A file was shared but could not be read.
       */
      unreadable?: boolean;
    }
  | {
      buffer_id: number;
      kind: 'mark_read';
    }
  | {
      kind: 'irc_link';
      link: IrcLink;
    }
  | {
      kind: 'all_read';
    }
  | {
      kind: 'system_font_scale';
      scale: number;
    };
export type Problem =
  | {
      message: string;
      type: 'auth';
    }
  | {
      type: 'password_required';
    }
  | {
      type: 'totp_required';
    }
  | {
      type: 'totp_invalid';
    }
  | {
      fingerprint: string;
      pinned: string | null;
      reason: CertProblem;
      type: 'untrusted_certificate';
    }
  | {
      fingerprint: string;
      type: 'unknown_host_key';
    }
  | {
      type: 'unsupported_version';
      version: string;
    }
  | {
      type: 'no_common_hash_algo';
    }
  | {
      message: string;
      type: 'setup';
    };
export type SshPromptKind = ('password' | 'passphrase') | 'other';
export type Target =
  | {
      /**
       * Pinned certificate fingerprint (hex SHA-256) for self-signed relays.
       */
      pinned_cert: string | null;
      /**
       * Reach the relay (and fetch previews, upload) through this proxy: `socks5://`,
       * `socks5h://` or `http://` with host and port (G23).
       */
      proxy?: string | null;
      type: 'remote';
      url: string;
    }
  | {
      path: string;
      type: 'unix';
    }
  | {
      destination: string;
      /**
       * Android, whose tunnel is Blether's own (blether-ssh): the server's host key
       * (`SHA256:…`) as the user confirmed it. On the desktop ssh's known_hosts decides.
       */
      host_key?: string | null;
      /**
       * Extra `ssh -o` options, e.g. `IdentityFile=~/.ssh/irc` or `ProxyJump=bastion`.
       */
      options?: string[];
      port: number | null;
      /**
       * Android: the public line of the key Blether keeps for this connection, to copy into
       * the server's authorized_keys; its private half is in the secret store.
       */
      public_key?: string | null;
      remote_port: number | null;
      /**
       * Remote socket path; if empty, `remote_port` on the SSH host's localhost is used.
       */
      remote_socket: string | null;
      type: 'ssh';
    }
  | {
      dir: string | null;
      type: 'managed';
    };
export type SoundMode = 'off' | 'theme' | 'file';
export type UploadTarget = 'off' | 'up1';

export interface Alias {
  /**
   * What it runs (`/join`, or several separated by `;`; `$1`, `$*`… are its arguments).
   */
  command: string;
  /**
   * How its arguments are completed (`%(nicks)`), when not as the command's.
   */
  completion: string | null;
  /**
   * Without `/` (`j` runs as `/j`).
   */
  name: string;
}
/**
 * The gap left while Blether was not connected, filled from WeeChat on reconnect (G19).
 */
export interface Away {
  /**
   * Date (ms) of the newest line seen before: the lines after it are from while away.
   */
  after: number;
  /**
   * Whether WeeChat still held every line since; if not, the oldest are missing.
   */
  complete: boolean;
}
/**
 * A search hit and its buffer.
 */
export interface BufferHit {
  buffer_id: number;
  date: number;
  highlight: boolean;
  line_id: number;
  nick: string | null;
  /**
   * Matches in the snippet: start and end, in characters (Unicode scalar values, as
   * `Array.from` counts them in the page, not UTF-16 units).
   */
  ranges: [number, number][];
  /**
   * The message text, cut around the first match (at most [`SNIPPET_CHARS`] characters,
   * with `…` where cut).
   */
  snippet: string;
}
export interface BufferKey {
  command: string;
  key: string;
}
/**
 * Buffer metadata for the UI (no lines, no nicks).
 */
export interface BufferMeta {
  free: boolean;
  has_nicklist: boolean;
  hidden: boolean;
  id: number;
  /**
   * WeeChat's own input line on this buffer (its terminal interface), and the cursor in it.
   */
  input: string;
  input_multiline: boolean;
  input_position: number;
  /**
   * Keys of the buffer (free-content buffers such as `fset`): what each key runs there.
   */
  keys: BufferKey[];
  /**
   * `type` local variable: server, channel, private, user, …
   */
  kind: string;
  /**
   * Name to show: short name, or the last component of the full name.
   */
  label: string;
  last_read_line_id: number;
  local_variables: {
    [k: string]: string;
  };
  modes: string;
  name: string;
  /**
   * Own nick on this buffer (`nick` local variable).
   */
  nick: string | null;
  nicklist_case_sensitive: boolean;
  number: number;
  plugin: string;
  /**
   * Server name for IRC buffers (`server` local variable).
   */
  server: string | null;
  short_name: string;
  title: Span[];
}
/**
 * A run of text with one style. Serialized compactly for the UI.
 */
export interface Span {
  /**
   * Bit set of [`attr`] flags.
   */
  attrs?: number;
  bg?: string | null;
  /**
   * IRC channel name when this span is a `#channel` / `&channel` token (see
   * [`find_channels`]). Set in every buffer; the UI decides where it is a link.
   */
  channel?: string | null;
  fg?: string | null;
  /**
   * Target URL when this span is a link.
   */
  href?: string | null;
  text: string;
}
/**
 * Full state of one buffer, as sent to the UI on reset.
 */
export interface BufferSnapshot {
  /**
   * Lines from while Blether was away were fetched to fill a gap (G19).
   */
  away: Away | null;
  /**
   * Whether older lines may exist on the server.
   */
  has_more: boolean;
  hotlist: Hotlist;
  lines: LineView[];
  /**
   * Whether the lines and nicklist were fetched. A buffer synced without them (see
   * `weechat_api::Eager`) has only the lines added since, until [`Model::load_buffer`].
   */
  loaded: boolean;
  meta: BufferMeta;
  nicklist: Nicklist;
}
/**
 * Unread state of a buffer: counts per notify level `[low, message, private, highlight]`.
 */
export interface Hotlist {
  /**
   * @minItems 4
   * @maxItems 4
   */
  counts: [number, number, number, number];
}
/**
 * A line ready for display.
 */
export interface LineView {
  /**
   * Milliseconds since the Unix epoch.
   */
  date: number;
  displayed: boolean;
  /**
   * Join/part/quit/nick-change and similar: may be collapsed by the UI.
   */
  event: boolean;
  highlight: boolean;
  id: number;
  message: Span[];
  nick: string | null;
  notify_level: number;
  prefix: Span[];
  self_msg: boolean;
  tags: string[];
  /**
   * For free-content buffers: line number (-1 otherwise).
   */
  y: number;
}
export interface Nicklist {
  groups: NickGroupView[];
  nicks: NickView[];
}
export interface NickGroupView {
  color: string | null;
  id: number;
  name: string;
  parent_id: number;
  /**
   * Name including sort prefix (`000|o`), used for ordering.
   */
  sort_key: string;
  visible: boolean;
}
export interface NickView {
  color: string | null;
  group_id: number;
  id: number;
  name: string;
  prefix: string;
  prefix_color: string | null;
  visible: boolean;
}
export interface Channel {
  name: string;
  topic: string;
  users: number;
}
/**
 * A channel as Blether shows it in its settings.
 */
export interface ChannelInfo {
  /**
   * The network joins it when it connects (it is in `irc.server.<name>.autojoin`).
   */
  autojoin: boolean;
  channel: string;
  /**
   * The key (`+k`), when the server told it.
   */
  key: string | null;
  /**
   * The most people (`+l`).
   */
  limit: number | null;
  /**
   * The channel's mode letters (`ntk`), without `+`.
   */
  modes: string;
  server: string;
  topic: string;
}
/**
 * The channels of a network, from its `/list` buffer.
 */
export interface ChannelList {
  /**
   * The first of them, by users (at most [`CHANNELS_SHOWN`]).
   */
  channels: Channel[];
  /**
   * The server has not answered yet.
   */
  loading: boolean;
  /**
   * The channels the filter keeps (WeeChat's count).
   */
  shown: number;
  /**
   * Every channel the server listed.
   */
  total: number;
}
export interface Completion {
  add_space: boolean;
  base_word: string;
  /**
   * `null`, `command`, `command_arg` or `auto`.
   */
  context: string | null;
  list: string[];
  /**
   * Character position in the input where the completed word must be inserted.
   */
  position_replace: number;
}
/**
 * What Settings → Connection shows about the relay ([`Core::connection_info`]).
 */
export interface ConnectionInfo {
  relay_api_version: string | null;
  /**
   * Scripts loaded in WeeChat.
   */
  scripts: Script[];
  weechat_version: string | null;
}
export interface Script {
  author: string;
  description: string;
  license: string;
  name: string;
  version: string;
}
export interface Version {
  relay_api_version: string;
  relay_api_version_number: number;
  weechat_version: string;
  weechat_version_git: string;
  weechat_version_number: number;
}
/**
 * A filter of WeeChat.
 */
export interface Filter {
  /**
   * The buffers it applies to (`irc.libera.#rust`, `irc.*`, `*`; `!` excludes one).
   */
  buffers: string[];
  enabled: boolean;
  name: string;
  /**
   * The text of the lines it hides, a regular expression (`*`: any; `!` before it: lines
   * that do not match; `\t` separates the prefix from the message).
   */
  regex: string;
  /**
   * The tags of the lines it hides (`irc_join,irc_part`; `+` joins tags that must all be
   * there): `*` for any line.
   */
  tags: string;
}
/**
 * The filters of a WeeChat.
 */
export interface Filters {
  /**
   * Whether filtering is on (`/filter toggle`); `None` when WeeChat's words for it were not
   * understood (another language).
   */
  enabled: boolean | null;
  filters: Filter[];
}
/**
 * An ignore of WeeChat, as `/ignore list` shows it.
 */
export interface Ignore {
  /**
   * `*`: every channel.
   */
  channel: string;
  /**
   * The regular expression WeeChat matches nicks and hosts against (`^spam.*$` for `spam*`).
   */
  mask: string;
  /**
   * Its number in the list (`/ignore del <number>`), which changes when one before it goes.
   */
  number: number;
  /**
   * `*`: every network.
   */
  server: string;
}
export interface IrcLink {
  /**
   * Channels to open (with their `#`), in order.
   */
  channels: string[];
  /**
   * Lower-case host name, or an IPv6 address without brackets.
   */
  host: string;
  /**
   * `?nick=`.
   */
  nick: string | null;
  port: number | null;
  /**
   * `ircs://`.
   */
  tls: boolean;
}
/**
 * An entry of a channel's list.
 */
export interface ListEntry {
  /**
   * What WeeChat says of it: who set it and when (`banned by ada (…) on Tue, 15 Dec…`).
   */
  about: string;
  mask: string;
}
/**
 * One line that mentioned the user.
 */
export interface Mention {
  /**
   * Buffer full name (stable across WeeChat restarts) and its short label.
   */
  buffer: string;
  /**
   * Milliseconds since the Unix epoch.
   */
  date: number;
  label: string;
  /**
   * The line id in the WeeChat session that printed it (ids restart with WeeChat).
   */
  line_id: number;
  nick: string | null;
  profile: string;
  text: string;
}
/**
 * An IRC network of WeeChat (`irc.server.<name>`), as its options have it.
 */
export interface Network {
  /**
   * `host/port` entries, the first one tried first.
   */
  addresses: string[];
  autoconnect: boolean;
  channels: string[];
  /**
   * Channel logs kept by WeeChat (`logger.level.irc.<name>` not 0).
   */
  logs: boolean;
  name: string;
  nicks: string[];
  sasl_username: string;
  /**
   * How it signs in: `none`, `nick_serv` (a server password) or `sasl`.
   */
  sign_in: string;
  tls: boolean;
}
/**
 * What `/help <option>` says of an option.
 */
export interface OptionHelp {
  /**
   * `None`: undefined by default (follows another option).
   */
  default: string | null;
  description: string;
  /**
   * WeeChat's name of the type (`boolean`, `integer`, `string`, `color`, `enum`).
   */
  kind: string;
  /**
   * The values it takes, in WeeChat's words ("on, off", "0 .. 100", "any string").
   */
  values: string;
}
/**
 * An option as WeeChat has it now.
 */
export interface OptionValue {
  /**
   * The words an enum can be (empty for other kinds).
   */
  choices: string[];
  kind: OptionKind;
  name: string;
  /**
   * Can be undefined (null): reset makes it follow its default option again.
   */
  nullable: boolean;
  /**
   * `None`: undefined (null), the option follows another one (a server's options follow
   * `irc.server_default`).
   */
  value: string | null;
}
export interface Status {
  /**
   * Round trip of the last keepalive ping; `None` until the first answer and whenever
   * the state is not `connected`.
   */
  latency_ms: number | null;
  message: string | null;
  /**
   * The buffers shown come from the local history (G19), until WeeChat is synced.
   */
  offline_history: boolean;
  problem: Problem | null;
  profile_id: string | null;
  /**
   * Why the connection dropped, when WeeChat said so (`upgrade` / `quit` events).
   */
  reason: DropReason | null;
  retry_in_ms: number | null;
  state: ConnState;
  weechat_version: string | null;
}
/**
 * A question for the user, shown as a pop-up.
 */
export interface SshPrompt {
  /**
   * Whether "save" is offered (passwords and passphrases).
   */
  can_save: boolean;
  /**
   * The SSH destination (`me@server` or a `Host` alias).
   */
  destination: string;
  id: number;
  /**
   * The key file, for passphrases.
   */
  key: string | null;
  kind: SshPromptKind;
  profile_id: string;
  profile_name: string;
  /**
   * The previous answer (typed or saved) was not accepted.
   */
  retry: boolean;
  /**
   * Where a saved answer would go.
   */
  storage: Backend;
  /**
   * The prompt as ssh wrote it.
   */
  text: string;
}
/**
 * Asks for WeeChat's `/secure` passphrase: shown as a pop-up, answered with
 * [`Core::answer_secure_prompt`].
 */
export interface SecurePrompt {
  id: number;
  profile_id: string;
  profile_name: string;
  /**
   * The passphrase saved for the profile was tried, and WeeChat did not take it (it was
   * removed).
   */
  retry: boolean;
  /**
   * Where a passphrase to remember would be kept.
   */
  storage: Backend;
}
export interface Profile {
  /**
   * Whether WeeChat's `/secure` passphrase is saved, to decrypt its secured data when
   * WeeChat started without it.
   */
  has_secure_passphrase: boolean;
  /**
   * Whether an SSH password or key passphrase is saved in the keyring (SSH profiles).
   */
  has_ssh_secret: boolean;
  /**
   * Whether a TOTP secret is stored (codes are generated automatically).
   */
  has_totp_secret: boolean;
  /**
   * Keep every line seen in `history.db` (data directory) for offline reading, older
   * lines and search beyond WeeChat (G19).
   */
  history: boolean;
  id: string;
  name: string;
  /**
   * The built-in WeeChat: an IRC network was set up from Blether, or the offer was skipped (G18).
   */
  onboarded: boolean;
  /**
   * Keep the relay password in the keyring. When off it is asked for on connect and held
   * in memory only until disconnect or quit.
   */
  remember_password: boolean;
  target: Target;
}
export interface Plugin {
  /**
   * WeeChat loads it when it starts.
   */
  autoload: boolean;
  loaded: boolean;
  name: string;
}
export interface Plugins {
  /**
   * `weechat.plugin.autoload` as it is (`*,!tcl`).
   */
  autoload: string;
  plugins: Plugin[];
}
export interface Prefs {
  /**
   * Android: lock Blether (fingerprint or the phone's PIN) when it comes back on screen:
   * `off`, `now`, `1m` or `5m` (after that long off screen).
   */
  app_lock: string;
  /**
   * Android: keep the connection open in the background (a foreground service with a
   * persistent notification); off, Blether disconnects five minutes after leaving the screen.
   */
  background_connection: boolean;
  /**
   * Android: look for a newer APK on the channel, once a day when Blether comes on screen,
   * and offer it (Settings → About; off by default).
   */
  check_updates: boolean;
  /**
   * Closing the window keeps Blether running in the tray.
   */
  close_to_tray: boolean;
  /**
   * The user chose about `close_to_tray` (on first close, or in Settings): don't ask.
   */
  close_to_tray_asked: boolean;
  /**
   * Colour swatches after `#rrggbb`, `rgb()` and `hsl()` values.
   */
  colour_swatches: boolean;
  /**
   * Android: connect to the last connection when the phone starts, in the background
   * (only with `background_connection`, whose service keeps Blether running).
   */
  connect_on_boot: boolean;
  /**
   * Connect to the last profile when Blether starts.
   */
  connect_on_launch: boolean;
  /**
   * Load `custom.css` from the config directory.
   */
  custom_css: boolean;
  /**
   * Cyber theme accent: `acid`, `ice` or `blood`.
   */
  cyber_accent: string;
  /**
   * Interface font family ("" = theme default).
   */
  font_family: string;
  font_scale: number;
  /**
   * Lines WeeChat's filters (`/filter`) hide are hidden here too; off, they show dimmed.
   */
  hide_filtered_lines: boolean;
  /**
   * Android: the background connection's notification also lists the latest highlights
   * and private messages (only with `background_connection`, whose notification it is).
   */
  highlights_in_service: boolean;
  /**
   * Days lines are kept in `history.db` (0 = forever).
   */
  history_days: number;
  /**
   * Keep unsent text and sent lines per buffer in `drafts.json` (data directory).
   */
  keep_drafts: boolean;
  /**
   * `cozy` or `compact`.
   */
  layout: string;
  /**
   * `#channel` names in IRC buffers are links.
   */
  link_channels: boolean;
  mark_all_read_confirm: boolean;
  mark_all_read_menu: boolean;
  /**
   * Render `$$…$$` and `\(…\)` with KaTeX.
   */
  math: boolean;
  /**
   * Load third-party players (iframes) without a click in automatic mode.
   */
  media_iframes_auto: boolean;
  /**
   * Largest media file downloaded for a preview, in MB (1 to [`MEDIA_MAX_MB`], as the
   * page allows: a hand-edited or imported file cannot ask for more).
   */
  media_max_mb: number;
  /**
   * Never show automatically in messages mentioning NSFW.
   */
  media_nsfw_guard: boolean;
  /**
   * Media previews: off, click to show, or automatic.
   */
  media_previews: MediaMode & string;
  /**
   * Per-provider switches (absent = on).
   */
  media_providers: {
    [k: string]: boolean;
  };
  /**
   * Keep highlighted lines in `mentions.jsonl` (data directory) for the Mentions view.
   */
  mentions_history: boolean;
  /**
   * Days mentions are kept (0 = forever).
   */
  mentions_history_days: number;
  /**
   * Message font family when monospace messages are on ("" = theme default).
   */
  mono_font_family: string;
  monospace: boolean;
  /**
   * Animations: `system` (as the desktop or phone says), `reduce` (none) or `full`.
   */
  motion: string;
  /**
   * Clicking a member opens a private chat with them (off: mentions them).
   */
  nick_click_query: boolean;
  notifications: boolean;
  /**
   * Ask before sending text that becomes more than this many messages (0 = never).
   */
  paste_confirm_lines: number;
  /**
   * Offer to upload pasted text with more lines than this, or over 10 KB (0 = never).
   */
  paste_upload_lines: number;
  /**
   * Pinned buffers get their own section at the top of the sidebar.
   */
  pinned_section: boolean;
  /**
   * Android: act on pushes from a UnifiedPush distributor (A1, Settings → Notifications;
   * off by default). Off, the setup is hidden and a push is ignored.
   */
  push_notifications: boolean;
  /**
   * A buffer with WeeChat's `pinned` local variable set counts as pinned.
   */
  respect_weechat_pinned: boolean;
  /**
   * Select the buffer viewed last time after connecting.
   */
  restore_last_buffer: boolean;
  /**
   * Buttons for the keys of free-content buffers (`fset`, `script`…).
   */
  show_buffer_keys: boolean;
  /**
   * List buffers hidden in WeeChat in a "Hidden" sidebar section.
   */
  show_hidden_buffers: boolean;
  show_join_part: boolean;
  show_nicklist: boolean;
  /**
   * A note under the composer with WeeChat's own input line on the buffer.
   */
  show_weechat_input: boolean;
  /**
   * A filter field in the sidebar instead of the "Jump to…" button.
   */
  sidebar_filter_field: boolean;
  /**
   * Group sidebar buffers by IRC server; otherwise a flat list in buffer-number order.
   */
  sidebar_group_by_server: boolean;
  /**
   * Buffers with a highlight or private message are listed in a Highlights section under
   * Mentions until read and left; then they go back under their server.
   */
  sidebar_highlights_on_top: boolean;
  /**
   * Sidebar: the header button toggling `sidebar_unread_only`.
   */
  sidebar_unread_button: boolean;
  /**
   * Sidebar: joins/parts (low-level activity) count as unread.
   */
  sidebar_unread_includes_low: boolean;
  /**
   * Sidebar: only buffers with unread messages (plus the current and pinned ones).
   */
  sidebar_unread_only: boolean;
  /**
   * Sound for highlights and private messages.
   */
  sound: SoundMode & string;
  /**
   * Sound file used when `sound` is `file`.
   */
  sound_file: string | null;
  /**
   * Play the sound even while the window has focus.
   */
  sound_when_focused: boolean;
  /**
   * Android: a swipe right across the chat opens the buffer list (left closes it).
   */
  swipe_drawer: boolean;
  /**
   * Viewing a buffer also clears WeeChat's hotlist and moves its read marker.
   */
  sync_read_state: boolean;
  /**
   * `system`, `light`, `dark`, `cyber`, `river`, `constellation`, `console`, `threads`, `riso`,
   * `abyss`, `concrete` or `ember` (ui/src/lib/looks.ts).
   */
  theme: string;
  /**
   * Each look's chosen accent, by theme (absent = the look's first accent).
   */
  theme_accents: {
    [k: string]: string;
  };
  /**
   * Each theme's sizes, layout, bar, frame and texture, by theme (absent = the theme's
   * defaults, ui/src/lib/looks.ts).
   */
  theme_tuning: {
    [k: string]: Tuning;
  };
  time_format_24h: boolean;
  /**
   * Unread count in the window title.
   */
  title_unread_count: boolean;
  /**
   * Unread badge on the tray icon.
   */
  tray_badge: boolean;
  /**
   * AppImage and install-script installs: download and install updates (see updates.rs).
   */
  update_automatically: boolean;
  /**
   * What to update to: `releases` or `main`; unset: the channel chosen at install, else
   * releases. A string, so a value from a newer Blether does not make settings unreadable.
   */
  update_channel?: string | null;
  /**
   * Send the link right away instead of inserting it in the composer.
   */
  upload_auto_send: boolean;
  /**
   * Show the confirmation sheet before uploading.
   */
  upload_confirm: boolean;
  /**
   * Store `upload.<ext>` instead of the real file name.
   */
  upload_hide_name: boolean;
  /**
   * Keep the delete keys of recent uploads (`uploads.json`) to allow deleting them early.
   */
  upload_history: boolean;
  /**
   * Remove EXIF/XMP/IPTC (location, camera) from JPEG, PNG and WebP before uploading.
   */
  upload_strip_metadata: boolean;
  /**
   * Where pasted or dropped files are uploaded.
   */
  upload_target: UploadTarget & string;
  upload_up1_api_key: string;
  /**
   * Up1 server (base URL) and its upload API key.
   */
  upload_up1_server: string;
  /**
   * Alerts for watched nicks: joining a channel, a message anywhere, leaving IRC.
   */
  watch_join: boolean;
  watch_message: boolean;
  watch_quit: boolean;
}
/**
 * One theme's fine-tuning (Settings → the theme's own section). `None` = the theme's default.
 */
export interface Tuning {
  /**
   * The bar above the window's content.
   */
  bar?: boolean | null;
  /**
   * Window buttons in the bar instead of the system title bar.
   */
  frameless?: boolean;
  /**
   * Nick column width in px at 100% nick text (IRC grid).
   */
  nick_col?: number | null;
  /**
   * Space in px between the nick column and the message (IRC grid; `None` = the theme's).
   */
  nick_gap?: number | null;
  /**
   * Nicks left-aligned, beside the time, rather than right-aligned in their column.
   */
  nick_left?: boolean | null;
  nicklist_w?: number | null;
  /**
   * Message row padding in px (`None` = from `layout`).
   */
  row_pad?: number | null;
  /**
   * Buffer list and member list widths in px, at 100% of their region.
   */
  sidebar_w?: number | null;
  /**
   * Size factors by `region` or `region.part` (ui/src/lib/sizes.ts; absent = 1).
   */
  text?: {
    [k: string]: number;
  };
  /**
   * The theme's texture overlay (Cyber: scanlines).
   */
  texture?: boolean | null;
  /**
   * Space in px between the time and the nick (IRC grid; `None` = the theme's).
   */
  time_gap?: number | null;
}
/**
 * The proxies, and which proxy each network uses.
 */
export interface Proxies {
  default: string;
  /**
   * Network and the proxy it uses (`None`: as `irc.server_default.proxy`, given in
   * `default`).
   */
  networks: [string, string | null][];
  proxies: WeechatProxy[];
}
export interface WeechatProxy {
  address: string;
  /**
   * `auto`, `disable` or `force`.
   */
  ipv6: string;
  /**
   * `http`, `socks4` or `socks5`.
   */
  kind: string;
  name: string;
  /**
   * A password is set (its value is not sent to the page).
   */
  password: boolean;
  port: number;
  username: string;
}
export interface Relay {
  /**
   * `relay.network.allowed_ips`: a regular expression of the addresses let in; empty: any.
   */
  allowed_ips: string;
  clients: RelayClient[];
  /**
   * A password is set (its value is not read).
   */
  password: boolean;
  /**
   * The password is kept in WeeChat's secured data (`${sec.data.…}`).
   */
  password_secured: boolean;
  ports: RelayPort[];
  /**
   * `relay.network.tls_cert_key`: the certificate and key of the `tls.` ports.
   */
  tls_cert_key: string;
  /**
   * A TOTP secret is set: clients give a code besides the password.
   */
  totp: boolean;
}
/**
 * A client of the relay, connected now.
 */
export interface RelayClient {
  /**
   * The address it connects from (`127.0.0.1`), or WeeChat's word for a UNIX socket.
   */
  address: string;
  /**
   * `api`, `weechat` or `irc`.
   */
  protocol: string;
}
/**
 * A port or a UNIX socket the relay listens on.
 */
export interface RelayPort {
  /**
   * As WeeChat names it: `[ipv4.][ipv6.][tls.]<protocol>`, `unix.[tls.]<protocol>`.
   */
  name: string;
  /**
   * Blether is connected through it: it cannot be removed here.
   */
  ours: boolean;
  path: string | null;
  port: number | null;
  /**
   * `api`, `weechat` or `irc.<network>`.
   */
  protocol: string;
  tls: boolean;
}
/**
 * A script of the repository WeeChat installs from (`script.scripts.url`).
 */
export interface RepoScript {
  author: string;
  description: string;
  language: string;
  /**
   * With its extension, as WeeChat's `/script` names it (`go.py`).
   */
  name: string;
  popularity: number;
  tags: string[];
  /**
   * Last update, `YYYY-MM-DD`.
   */
  updated: string;
  version: string;
}
/**
 * The scripts of a WeeChat.
 */
export interface Scripts {
  /**
   * WeeChat may download scripts (`script.scripts.download_enabled`, off until `/script
   * enable`).
   */
  downloads: boolean;
  /**
   * Installed by `/script` (`name.ext`), loaded or not.
   */
  installed: string[];
  /**
   * Running now.
   */
  loaded: Script[];
}
/**
 * Hits, newest first; `truncated` when there were more than the limit.
 */
export interface SearchResults {
  hits: BufferHit[];
  /**
   * Buffers that could not be searched in full (WeeChat did not give their lines, or the
   * connection could not be searched at all): only what was held of them was searched.
   */
  skipped: number;
  truncated: boolean;
}
export interface SecuredData {
  names: string[];
  /**
   * A passphrase encrypts them on disk; `None` when WeeChat's words were not understood.
   */
  passphrase: boolean | null;
  /**
   * `sec.crypt.passphrase_command`: a command WeeChat runs when it starts to get the
   * passphrase.
   */
  passphrase_command: string;
}
export interface Settings {
  /**
   * Full name of the buffer last viewed, per profile id.
   */
  last_buffer: {
    [k: string]: string;
  };
  /**
   * Media previews on (`true`) or off in particular buffers (full names), per profile id.
   */
  media_overrides: {
    [k: string]: {
      [k: string]: boolean;
    };
  };
  /**
   * When the Mentions view was last opened (ms since the epoch), per profile id.
   */
  mentions_seen: {
    [k: string]: number;
  };
  /**
   * Notifications muted or always on in particular buffers (full names), per profile id.
   */
  notify_overrides: {
    [k: string]: {
      [k: string]: NotifyOverride;
    };
  };
  /**
   * The profiles connected (or connecting) when Blether last ran, in the order they were
   * opened: connected again on launch.
   */
  open_profiles: string[];
  /**
   * Pinned buffers (full names), per profile id.
   */
  pins: {
    [k: string]: string[];
  };
  prefs: Prefs;
  profiles: Profile[];
  /**
   * Format version, for one-time migrations ([`Settings::migrate`]).
   */
  version: number;
  /**
   * Watched nicks, per profile id (G17).
   */
  watch: {
    [k: string]: string[];
  };
}
/**
 * How a sign-in went.
 */
export interface SignInResult {
  /**
   * What the server or NickServ said (colours stripped), last lines first.
   */
  messages: string[];
  /**
   * `None`: the server said nothing that tells (no SASL, or no answer in time).
   */
  ok: boolean | null;
}
export interface Trigger {
  arguments: string;
  /**
   * The commands run, separated by `;`.
   */
  command: string;
  conditions: string;
  enabled: boolean;
  /**
   * `signal`, `print`, `command`, `timer`, `modifier`…
   */
  hook: string;
  name: string;
  /**
   * `none`, `disable` or `delete`, after it ran.
   */
  post_action: string;
  /**
   * The text changed (`/regex/replace/var` …).
   */
  regex: string;
  /**
   * `ok`, `ok_eat` or `error`.
   */
  return_code: string;
}
/**
 * The triggers of a WeeChat, and the names of its default ones (`/trigger restore`).
 */
export interface Triggers {
  defaults: string[];
  triggers: Trigger[];
}
