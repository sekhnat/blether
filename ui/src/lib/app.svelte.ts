// Reactive application state (Svelte 5 runes) bridging the Tauri core and the UI.

import { Channel, invoke } from '@tauri-apps/api/core';
import { tick } from 'svelte';
import type { MenuEntry } from '../components/ContextMenu.svelte';
import { announcement, isPinned, isWeechatPinned, linkLabel, mentionItems, mentionsSince, nextHeld, plain, RecentMap, serverMatches, UTF8, type PasteCheck } from './format';
import { ASKS, ignoreMask, ircCommand, NICK_LABELS, nickMenu, onlyLink, quoteText, type NickAction } from './menus';
import { findHits } from './find';
import { layout } from './layout.svelte';
import { closePane, focusPane, openBeside, type Panes } from './split';
import { look, tuningOf, type Look, type Tuned } from './looks';
import { ANDROID } from './platform';
import { applyDeltas, emptyStore, mergeStores, type BufferState, type Store } from './store';
import type { BufferMeta, Completion, Hotlist, ConnectionInfo, Delta, ImportProfile, IrcLink, LineView, IrcSetupForm, ManagedStatus, Mention, Network, NotifyOverride, PageEvent, Prefs, SearchResults, Prepared, Profile, SecurePrompt, Settings, SshPrompt, Status, Target } from './types';

export const IDLE: Status = { state: 'idle', profile_id: null, message: null, retry_in_ms: null, problem: null, weechat_version: null, reason: null, latency_ms: null, offline_history: false };

/** When the automatic update check last ran, and the version whose offer was dismissed. */
const UPDATE_CHECKED = 'blether.update-checked';
const UPDATE_DISMISSED = 'blether.update-dismissed';

export const DEFAULT_PREFS: Prefs = {
  theme: 'system',
  theme_accents: {},
  cyber_accent: 'acid',
  theme_tuning: {},
  layout: 'cozy',
  motion: 'system',
  app_lock: 'off',
  check_updates: false,
  push_notifications: false,
  notifications: true,
  show_join_part: true,
  hide_filtered_lines: true,
  nick_click_query: true,
  swipe_drawer: true,
  show_nicklist: true,
  close_to_tray: false,
  close_to_tray_asked: false,
  font_scale: 1,
  monospace: false,
  time_format_24h: true,
  sync_read_state: true,
  connect_on_launch: true,
  background_connection: false,
  connect_on_boot: false,
  highlights_in_service: false,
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
  sidebar_highlights_on_top: false,
  sidebar_group_by_server: true,
  sidebar_filter_field: false,
  sound: 'off',
  sound_file: null,
  sound_when_focused: false,
  font_family: '',
  mono_font_family: '',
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
  upload_target: 'off',
  upload_confirm: true,
  upload_strip_metadata: true,
  upload_hide_name: true,
  upload_auto_send: false,
  upload_history: true,
  upload_up1_server: 'https://share.riseup.net/',
  upload_up1_api_key: '59Mnk5nY6eCn4bi9GvfOXhMH54E7Bh6EMJXtyJfs',
  media_previews: 'click',
  media_providers: {},
  media_nsfw_guard: true,
  media_iframes_auto: false,
  media_max_mb: 10,
};

/** One open connection: its profile, its status and its buffers. */
export interface Conn {
  profileId: string;
  status: Status;
  store: Store;
}

/** An SSH or `/secure` question, and the connection asking. */
export type ForConn<T> = T & { profileId: string };

class AppState {
  /** The open connections (connected, on their way, or failed), in the profiles' order. */
  conns = $state.raw<Conn[]>([]);
  /** Every connection's buffers as one store (ids are unique across connections). */
  store = $state.raw<Store>(emptyStore());
  /** Buffer id → the profile id of its connection. */
  owner = $state.raw<Record<number, string>>({});
  settings = $state<Settings>({ version: 0, profiles: [], open_profiles: [], prefs: DEFAULT_PREFS, last_buffer: {}, pins: {}, media_overrides: {}, notify_overrides: {}, mentions_seen: {}, watch: {} });
  current = $state<number | null>(null);
  /** What the main area shows: the selected buffer, or the Mentions view (G16). */
  view = $state<'buffer' | 'mentions'>('buffer');
  /** A line to bring into view and flash in its buffer (consumed by its Timeline). */
  reveal = $state<Reveal | null>(null);
  /** The mention history of the open profiles (mentions.jsonl), oldest first. */
  mentionHistory = $state<Mention[]>([]);
  /** The profiles whose mentions and saved messages are loaded. */
  private mentionsProfiles = new Set<string>();
  /** The time, to the minute: the Mentions view's window of recent private messages moves
   * with it, not only when the store changes. */
  private minute = $state(Date.now());
  // What the lists below are made from, each the same object until it changes: a new line
  // (most updates) changes none of them, so the lists are not made again for it.
  private lastMetas: BufferMeta[] = [];
  private lastHotlists: Record<number, Hotlist> = {};
  /** Every buffer in WeeChat order, hidden ones included. */
  allMetas = $derived.by(() => {
    const next = this.store.order.map((id) => this.store.buffers[id]?.meta).filter((m): m is BufferMeta => !!m);
    const prev = this.lastMetas;
    if (next.length === prev.length && next.every((m, i) => m === prev[i])) return prev;
    return (this.lastMetas = next);
  });
  /** Buffers in WeeChat order, without those hidden in WeeChat. */
  metas = $derived(this.allMetas.filter((m) => !m.hidden));
  /** Each buffer's hotlist, by id. */
  hotlists = $derived.by(() => {
    const prev = this.lastHotlists;
    const ids = Object.keys(this.store.buffers);
    let same = ids.length === Object.keys(prev).length;
    const next: Record<number, Hotlist> = {};
    for (const id of ids) {
      const h = this.store.buffers[Number(id)].hotlist;
      next[Number(id)] = h;
      if (prev[Number(id)] !== h) same = false;
    }
    return same ? prev : (this.lastHotlists = next);
  });
  private storeMentions = $derived(this.store.mentions);
  /** Rows of the Mentions view: the history and what the loaded buffers hold. */
  mentions = $derived(mentionItems(this.mentionHistory, Object.values(this.storeMentions).flat(), this.allMetas, this.minute, this.owner));
  /** The Mentions view's list: mentions, or the saved messages. */
  mentionsTab = $state<'mentions' | 'saved'>('mentions');
  /** The saved messages of the open profiles (saved.jsonl), oldest first. */
  saved = $state<Mention[]>([]);
  /** Rows of the Saved list: the saved lines, with their buffers in this session. */
  savedItems = $derived(mentionItems(this.saved, [], this.allMetas, this.minute, this.owner));
  /** Read marker (line id) shown in the current buffer. */
  marker = $state<number | null>(null);
  /** SSH password/passphrase questions waiting for the user, oldest first. */
  sshPrompts = $state<ForConn<SshPrompt>[]>([]);
  /** WeeChat's secured data is still encrypted: its passphrase is asked for. */
  securePrompt = $state<ForConn<SecurePrompt> | null>(null);
  /** The window is being closed for the first time: ask about keeping it in the tray. */
  closeAsk = $state(false);
  focused = $state(true);
  attached = $state(false);

  switcherOpen = $state(false);
  /** In a Flatpak: no WeeChat on this computer, no start at login (`attach`). */
  sandboxed = $state(false);
  settingsOpen = $state(false);
  /** The Settings section to open with (then cleared), else the first. */
  settingsSection = $state<string | null>(null);

  /** The buffer Settings → Logs offers to set a level for (a buffer's Logging…). */
  logsBuffer = $state<string | null>(null);

  /** Open Settings at a section (`Ignores`, `Uploads`…). */
  openSettings(section: string) {
    this.settingsSection = section;
    this.settingsOpen = true;
  }
  /** The shares list (files uploaded from Blether, SharesDialog). */
  sharesOpen = $state(false);
  /** Show the connection manager even while connected. */
  connectOpen = $state(false);
  /** Text to insert into the composer (consumed by it): a mention (`nick: `) or, raw, as is. */
  /** Text for the composer of a buffer: a mention (`nick: `), `raw` text at the caret, or a
   *  `command` that fills an empty composer (else goes at the caret). */
  insertRequest = $state<{ bufferId: number; text: string; raw?: boolean; command?: boolean } | null>(null);
  /** A file waiting for the upload sheet (lazy-loaded) or being uploaded. */
  /** `restore`: put back what the upload would have replaced (pasted text), on cancel. */
  upload = $state<{ file: Prepared; busy: boolean; error: string | null; restore?: () => void; settings?: boolean } | null>(null);

  /** The open context menu (one at a time; drawn by App.svelte). */
  menu = $state<{ x: number; y: number; label: string; items: MenuEntry[] } | null>(null);
  /** Android's font size (1 = default; always 1 on the desktop): the text is scaled by it. */
  systemFontScale = $state(1);
  /** A question before a destructive action (drawn by App.svelte). */
  ask = $state<Ask | null>(null);
  /** Text that would become several messages is about to be sent (PasteSheet). */
  pasteAsk = $state<PasteAsk | null>(null);

  private readMarkers = new Map<number, number>();
  /** Unsent text and sent lines, by profile and buffer full name ([`draftKey`]; names survive
   *  WeeChat restarts). Kept in drafts.json when `keep_drafts` is on. */
  private drafts = new Map<string, string>();
  private sent = new Map<string, string[]>();
  /** Bumped when saved drafts arrive, so an empty composer picks its draft up. */
  draftsLoaded = $state(0);
  private draftsProfiles = new Set<string>();
  private draftsTimers = new Map<string, ReturnType<typeof setTimeout>>();

  /** Round trip of the last keepalive ping (ms), while connected. */
  get latency(): number | null {
    return this.status.state === 'connected' ? (this.status.latency_ms ?? null) : null;
  }

  /** The connection of a buffer (its profile id). */
  profileOf(id: number | null): string | null {
    return id === null ? null : (this.owner[id] ?? null);
  }

  /** The connection the bars and Settings → Connection show: the current buffer's, else the
   *  first with a problem, else the first open. */
  get conn(): Conn | null {
    const mine = this.profileOf(this.current);
    return this.conns.find((c) => c.profileId === mine) ?? this.conns.find((c) => c.status.problem) ?? this.conns[0] ?? null;
  }

  /** The status of [`conn`]: idle when none is open. */
  get status(): Status {
    return this.conn?.status ?? IDLE;
  }

  /** The profile id of [`conn`]. */
  get profileId(): string | null {
    return this.conn?.profileId ?? null;
  }

  /** More than one connection is open: their buffers are grouped, their names shown. */
  get several(): boolean {
    return this.conns.length > 1;
  }

  /** A connection's profile. */
  profileById(id: string | null): Profile | null {
    return this.settings.profiles.find((p) => p.id === id) ?? null;
  }

  get prefs(): Prefs {
    return this.settings.prefs;
  }

  get buffer(): BufferState | null {
    return this.current !== null ? (this.store.buffers[this.current] ?? null) : null;
  }

  /** Some connection has buffers to show (connected, or reconnecting or offline with them). */
  get connected(): boolean {
    return this.conns.some(
      (c) => c.status.state === 'connected' || ((c.status.state === 'reconnecting' || !!c.status.offline_history) && c.store.order.length > 0),
    );
  }

  get profile(): Profile | null {
    return this.profileById(this.profileId);
  }

  async init() {
    const channel = new Channel<PageEvent>();
    channel.onmessage = (e) => this.onEvent(e);
    const info = await invoke<{ statuses: Status[]; settings: Settings; irc_link: IrcLink | null; sandboxed: boolean }>('attach', { channel });
    this.settings = withDefaults(info.settings);
    this.sandboxed = info.sandboxed;
    this.attached = true;
    if (info.irc_link) this.openIrcLink(info.irc_link);
    setInterval(() => (this.minute = Date.now()), 60_000);
    window.addEventListener('focus', () => this.setFocused(true));
    window.addEventListener('blur', () => this.setFocused(false));
    // Interaction proves the user is looking, even if the compositor did not report focus
    // (Wayland focus-stealing prevention, WebKitGTK quirks).
    window.addEventListener('pointerdown', () => this.setFocused(true), true);
    window.addEventListener('keydown', () => this.setFocused(true), true);
    // hasFocus() can be stale on Wayland, so visibility only ever clears focus.
    document.addEventListener('visibilitychange', () => {
      if (document.hidden) this.setFocused(false);
      else if (document.hasFocus()) this.setFocused(true);
    });
    this.focused = document.hasFocus();
    if (ANDROID) {
      invoke<number>('system_font_scale')
        .then((s) => (this.systemFontScale = s > 0 ? s : 1))
        .catch(() => {});
      // Android: being off screen decides about the connection (mobile.rs), and coming back
      // opens the buffer of a notification that was tapped.
      const visible = () => {
        invoke('app_visible', { visible: !document.hidden }).catch(() => {});
        if (!document.hidden) this.checkForUpdate().catch(() => {});
        if (!document.hidden) this.retryIfWaiting();
      };
      document.addEventListener('visibilitychange', visible);
      visible();
      // Network changes are Android's to report (the WebView never fires `online`): see
      // Native.watchNetwork and Core::network_changed.
    }
  }

  // ---- Android: the automatic update check (A6) ----

  /** A newer APK on the channel, offered in a banner (App.svelte) until downloaded or dismissed. */
  updateOffer = $state<{ version: string; url: string } | null>(null);

  /** Settings → About → Check for updates automatically: at most once a day, when Blether
   *  comes on screen. A version dismissed is not offered again. */
  async checkForUpdate() {
    if (!ANDROID || !this.prefs.check_updates) return;
    const last = Number(localStorage.getItem(UPDATE_CHECKED) ?? 0);
    if (Date.now() - last < 24 * 3600_000) return;
    localStorage.setItem(UPDATE_CHECKED, String(Date.now()));
    const u = await invoke<{ newer: string | null; url: string | null }>('android_update', { check: true });
    if (u.newer && u.url && localStorage.getItem(UPDATE_DISMISSED) !== u.newer) this.updateOffer = { version: u.newer, url: u.url };
  }

  dismissUpdate() {
    if (this.updateOffer) localStorage.setItem(UPDATE_DISMISSED, this.updateOffer.version);
    this.updateOffer = null;
  }

  /** Back on screen while waiting to reconnect: try now. */
  private retryIfWaiting() {
    if (this.conns.some((c) => c.status.state === 'reconnecting')) this.retryNow().catch(() => {});
  }

  /** A connection's status: it opens, changes, or (idle with no profile) closes. */
  private onStatus(profileId: string, status: Status) {
    const closed = status.state === 'idle' && !status.profile_id;
    const known = this.conns.find((c) => c.profileId === profileId);
    if (closed) {
      if (!known) return;
      // Shown when it went (reconnecting closes it first): shown again once it is back.
      const shown = this.current !== null && this.owner[this.current] === profileId ? this.store.buffers[this.current]?.meta.name : undefined;
      if (shown) {
        // The latest last: the one being read when it went.
        this.lostViews.delete(profileId);
        this.lostViews.set(profileId, shown);
      }
      this.conns = this.conns.filter((c) => c.profileId !== profileId);
      this.sshPrompts = this.sshPrompts.filter((p) => p.profileId !== profileId);
      if (this.securePrompt?.profileId === profileId) this.securePrompt = null;
      this.mergeConns();
      this.mentionHistory = this.mentionHistory.filter((m) => m.profile !== profileId);
      this.saved = this.saved.filter((m) => m.profile !== profileId);
      this.mentionsProfiles.delete(profileId);
      this.afterBuffersGone();
      return;
    }
    // A connection just asked for: if it needs something (a password, a host key or a
    // certificate to confirm), the connection screen shows the question.
    if (this.connecting.has(profileId) && (status.problem || status.state === 'connected')) {
      this.connecting.delete(profileId);
      if (status.problem) this.connectOpen = true;
    }
    if (known) {
      this.conns = this.conns.map((c) => (c.profileId === profileId ? { ...c, status } : c));
      return;
    }
    this.conns = this.ordered([...this.conns, { profileId, status, store: emptyStore() }]);
    this.mergeConns();
    if (!this.draftsProfiles.has(profileId)) this.loadDrafts(profileId);
    if (!this.mentionsProfiles.has(profileId)) {
      this.mentionsProfiles.add(profileId);
      this.loadMentions(profileId);
      this.loadSaved(profileId);
    }
  }

  /** Connections asked for from the connection screen, until they connect or need something. */
  private connecting = new Set<string>();

  /** The buffer shown when its connection closed, by connection (the latest last), to show
   *  again when it is back. */
  private lostViews = new Map<string, string>();

  /** Connections in the order of their profiles (as Settings lists them). */
  private ordered(conns: Conn[]): Conn[] {
    const pos = (c: Conn) => {
      const i = this.settings.profiles.findIndex((p) => p.id === c.profileId);
      return i < 0 ? Infinity : i;
    };
    return [...conns].sort((a, b) => pos(a) - pos(b));
  }

  /** The connections' stores as one ([`store`], [`owner`]). */
  private mergeConns() {
    const merged = mergeStores(this.conns.map((c) => ({ profile: c.profileId, store: c.store })));
    this.store = merged.store;
    this.owner = merged.owner;
  }

  /** A connection closed: the panes that showed its buffers move on. */
  private afterBuffersGone() {
    if (this.split !== null && !this.store.buffers[this.split]) this.split = null;
    if (this.current !== null && !this.store.buffers[this.current]) {
      const next = this.metas.find((m) => m.kind === 'channel') ?? this.metas[0];
      this.current = null;
      if (next) this.select(next.id);
      else this.notifyView();
    }
  }

  private onEvent(e: PageEvent) {
    const profileId = e.profile_id ?? null;
    switch (e.kind) {
      case 'status':
        if (profileId) this.onStatus(profileId, e.status);
        break;
      case 'deltas':
        if (profileId) this.onDeltas(profileId, e.deltas);
        if (this.pendingOpen && this.store.buffers[this.pendingOpen.buffer_id]) this.openFromNotification(this.pendingOpen);
        break;
      case 'ssh_prompt':
        if (profileId && !this.sshPrompts.some((p) => p.profileId === profileId && p.id === e.prompt.id))
          this.sshPrompts = [...this.sshPrompts, { ...e.prompt, profileId }];
        break;
      case 'ssh_prompt_done':
        this.sshPrompts = this.sshPrompts.filter((p) => !(p.profileId === profileId && p.id === e.id));
        break;
      case 'secure_prompt':
        if (profileId) this.securePrompt = { ...e.prompt, profileId };
        break;
      case 'secure_prompt_done':
        if (this.securePrompt?.profileId === profileId && this.securePrompt?.id === e.id) this.securePrompt = null;
        break;
      case 'close_ask':
        this.closeAsk = true;
        break;
      case 'irc_link':
        this.openIrcLink(e.link);
        break;
      case 'all_read':
        this.markMentionsSeen();
        break;
      case 'open_buffer':
        // From a notification: the window is shown by the backend. Blether may still be
        // connecting (after a while off screen): then once the buffer is there.
        if (this.store.buffers[e.buffer_id]) this.openFromNotification(e);
        else this.pendingOpen = e;
        break;
      case 'share':
        // Android's Share → Blether: the switcher asks which buffer (once connected).
        if (e.unreadable) this.upload = { file: { id: '', name: 'File', size: 0, mime: '', preview: null }, busy: false, error: 'The shared file could not be read.' };
        else this.offerShare({ text: e.text ?? null, path: e.path ?? null });
        break;
      case 'system_font_scale':
        this.systemFontScale = e.scale;
        break;
      case 'mark_read': {
        // From a notification: no "new" marker left there.
        const lines = this.store.buffers[e.buffer_id]?.lines;
        const last = lines?.[lines.length - 1];
        if (last) this.readMarkers.set(e.buffer_id, last.id);
        if (this.current === e.buffer_id) this.marker = null;
        break;
      }
      case 'profile':
        this.settings = { ...this.settings, profiles: this.settings.profiles.map((p) => (p.id === e.profile.id ? e.profile : p)) };
        break;
    }
  }

  /** Answer the first-close question: keep running in the tray, quit, or (`null`) neither. */
  async closeChoice(keep: boolean | null, remember: boolean) {
    this.closeAsk = false;
    const prefs = await invoke<Prefs>('close_choice', { keep, remember });
    this.settings = { ...this.settings, prefs: { ...DEFAULT_PREFS, ...prefs } };
  }

  /** Answer an SSH prompt; `null` cancels it (and the connection attempt). */
  async answerSshPrompt(prompt: ForConn<SshPrompt>, secret: string | null, save: boolean) {
    this.sshPrompts = this.sshPrompts.filter((p) => !(p.profileId === prompt.profileId && p.id === prompt.id));
    await invoke('answer_ssh_prompt', { profileId: prompt.profileId, id: prompt.id, secret, save });
  }

  /** Answer the pop-up for WeeChat's `/secure` passphrase; `null` is "Not now". Throws when
   *  WeeChat does not take it (the pop-up stays). */
  async answerSecurePrompt(prompt: ForConn<SecurePrompt>, passphrase: string | null, save: boolean) {
    await invoke('answer_secure_prompt', { profileId: prompt.profileId, id: prompt.id, passphrase, save });
    if (this.securePrompt?.profileId === prompt.profileId && this.securePrompt?.id === prompt.id) this.securePrompt = null;
  }

  /** Forget the `/secure` passphrase saved for a profile. */
  async forgetSecurePassphrase(id: string) {
    const saved = await invoke<Profile>('forget_secure_passphrase', { id });
    this.settings = { ...this.settings, profiles: this.settings.profiles.map((p) => (p.id === saved.id ? saved : p)) };
    return saved;
  }

  /** Apply a connection's batch of deltas and publish the store once; then react to each, in
   *  order. */
  private onDeltas(profileId: string, deltas: Delta[]) {
    const conn = this.conns.find((c) => c.profileId === profileId);
    if (!conn) return;
    // Buffer ids change when WeeChat restarts: remember the shown buffer by name.
    const shown = this.current !== null && this.owner[this.current] === profileId ? this.store.buffers[this.current]?.meta.name : undefined;
    const store = applyDeltas(conn.store, deltas);
    this.conns = this.conns.map((c) => (c === conn ? { ...c, store } : c));
    this.mergeConns();
    for (const d of deltas) this.afterDelta(profileId, d, shown);
    this.announce(deltas);
  }

  /** What the live region tells a screen reader now (format.ts `announcement`). */
  announcement = $state('');
  private announced = 0;

  /** New lines for a screen reader: the last one worth telling of a batch. */
  private announce(deltas: Delta[]) {
    let said: string | null = null;
    for (const d of deltas) {
      if (d.type !== 'line_added') continue;
      const meta = this.store.buffers[d.buffer_id]?.meta;
      const shown = d.buffer_id === this.current && this.view === 'buffer' && document.hasFocus();
      if (meta) said = announcement(meta, d.line, shown) ?? said;
    }
    // Alternating an invisible mark makes the same text twice a change, so it is told again.
    if (said) this.announcement = said + (++this.announced % 2 ? '' : '\u200b');
  }

  private afterDelta(profileId: string, d: Delta, shownName: string | undefined) {
    if (d.type === 'reset' && this.pendingLink && d.buffers.length) {
      const link = this.pendingLink;
      this.pendingLink = null;
      queueMicrotask(() => this.openIrcLink(link));
    }
    if (d.type === 'reset') {
      this.offerIrcSetup(profileId);
      if (this.split !== null && !this.store.buffers[this.split]) this.split = null;
      const lostName = d.buffers.length ? this.lostViews.get(profileId) : undefined;
      // Shown again if it was the latest read when connections went, or nothing is shown
      // now: not over a buffer of another connection read since.
      const latest = [...this.lostViews.keys()].at(-1) === profileId;
      const gone = this.current === null || !this.store.buffers[this.current];
      const back = lostName !== undefined && (latest || gone) ? this.metas.find((m) => this.owner[m.id] === profileId && m.name === lostName) : undefined;
      if (lostName !== undefined) this.lostViews.delete(profileId);
      if (back) {
        this.select(back.id);
      } else if (this.current === null || !this.store.buffers[this.current]) {
        // The connection's own buffers first: the one shown before, the last one viewed.
        const mine = this.metas.filter((m) => this.owner[m.id] === profileId);
        const byName = (name: string | undefined) => (name ? mine.find((m) => m.name === name) : undefined);
        const last = this.prefs.restore_last_buffer ? byName(this.settings.last_buffer[profileId]) : undefined;
        const first = byName(shownName) ?? last ?? mine.find((m) => m.kind === 'channel') ?? this.metas.find((m) => m.kind === 'channel') ?? this.metas[0];
        if (first) this.select(first.id);
        else this.current = null;
      } else {
        this.notifyView();
      }
    } else if (d.type === 'buffer_opened' && this.pendingJoin?.profileId === profileId && d.buffer.meta.name.toLowerCase() === this.pendingJoin.name) {
      if (Date.now() < this.pendingJoin.until) this.select(d.buffer.meta.id);
      this.pendingJoin = null;
    } else if (d.type === 'line_added' && this.ircSetup && d.line.tags.includes('irc_001')) {
      const meta = this.store.buffers[d.buffer_id]?.meta;
      if (meta && this.ircSetup.profileId === profileId) {
        // A fast server welcomes before setup_irc has answered: kept for runIrcSetup.
        if (meta.name === this.ircSetup.waiting) this.ircSetupDone(profileId, d.buffer_id);
        else this.ircWelcomed.set(meta.name, d.buffer_id);
      }
    } else if (d.type === 'buffer_closed' && d.buffer_id === this.current) {
      const next = this.metas[0];
      this.current = null;
      if (next) this.select(next.id);
    } else if (d.type === 'buffer_closed' && d.buffer_id === this.split) {
      // The pane beside closes with its buffer.
      this.split = null;
      this.notifyView();
    }
  }

  private setFocused(f: boolean) {
    if (this.focused === f) return;
    this.focused = f;
    this.notifyView();
  }

  /** Buffers shown in a pane (none while the Mentions view is). */
  shownIds = $state<ReadonlySet<number>>(new Set());
  /** Shown buffers kept in the sidebar's Highlights section until left (format.ts `nextHeld`). */
  held = $state<ReadonlySet<number>>(new Set());

  /** Tell the core what is shown: the buffer, and in a split view the other pane's. */
  notifyView() {
    // While the Mentions view is shown, no buffer is being read.
    const beside = this.splitBuffer ? this.split : null;
    const shown = this.view === 'mentions' || this.current === null ? [] : beside === null ? [this.current] : [this.current, beside];
    this.held = nextHeld(this.held, this.shownIds, shown, (id) => this.store.buffers[id]?.hotlist.counts);
    this.shownIds = new Set(shown);
    invoke('set_view', { bufferId: this.view === 'mentions' ? null : this.current, beside, focused: this.focused }).catch(() => {});
  }

  // ---- split view (W3, lib/split.ts) ----

  /** The buffer in the pane not typed in, in a split view. */
  split = $state<number | null>(null);
  /** Whether the pane typed in (the current buffer's) is the left one. */
  splitLeft = $state(true);
  /** The other pane's "new" marker, as `marker` is the current one's. */
  splitMarker = $state<number | null>(null);

  /** The other pane's buffer while the split is shown (the buffer view, a wide window). */
  get splitBuffer(): BufferState | null {
    if (this.split === null || this.view !== 'buffer' || !layout.splitFits) return null;
    return this.store.buffers[this.split] ?? null;
  }

  private get panes(): Panes {
    return { current: this.current, split: this.split, left: this.splitLeft, marker: this.marker, splitMarker: this.splitMarker };
  }

  private setPanes(p: Panes) {
    this.current = p.current;
    this.split = p.split;
    this.splitLeft = p.left;
    this.marker = p.marker;
    this.splitMarker = p.splitMarker;
  }

  /** Where a buffer's "new" marker goes when it is shown: after the last line read. */
  private markerFor(id: number): number | null {
    const b = this.store.buffers[id];
    if (!b) return null;
    const marker = this.readMarkers.get(id) ?? b.meta.last_read_line_id;
    const last = b.lines[b.lines.length - 1];
    return last && marker >= 0 && last.id > marker ? marker : null;
  }

  /** The buffer of a pane leaves it: what it had is read from here on. */
  private leaving(id: number | null) {
    if (id === null) return;
    const lines = this.store.buffers[id]?.lines;
    const last = lines?.[lines.length - 1];
    if (last) this.readMarkers.set(id, last.id);
  }

  /** Show a buffer beside the current one ("Open beside", Ctrl+click in the buffer list). */
  openBeside(id: number) {
    if (!this.store.buffers[id] || id === this.current || id === this.split) return;
    if (this.current === null) return this.select(id);
    this.leaving(this.split);
    this.view = 'buffer';
    this.setPanes(openBeside(this.panes, id, this.markerFor(id)));
    this.notifyView();
  }

  /** The other pane is clicked or typed in: it becomes the current buffer. */
  focusPane(id: number) {
    if (id !== this.split) return;
    this.find = null;
    this.setPanes(focusPane(this.panes, id));
    this.notifyView();
  }

  /** A pane's close button: the split ends, the other pane stays. */
  closePane(id: number) {
    if (this.split === null) return;
    this.leaving(id);
    if (id === this.current) this.find = null;
    this.setPanes(closePane(this.panes, id));
    this.notifyView();
  }

  // ---- Adding and editing IRC networks; "Set up your IRC" for the built-in WeeChat (G18) ----

  /** The setup dialog: open, sending, or waiting for the server's welcome (its buffer name),
   *  for a connection's WeeChat. */
  ircSetup = $state<{ profileId: string; waiting: string | null; error: string | null; slow: boolean; edit?: Network | null } | null>(null);
  private ircSetupTimer: ReturnType<typeof setTimeout> | undefined;

  /** After syncing a managed profile not set up yet: offer the setup, unless WeeChat already
   *  has an IRC network (set up before this existed, or by hand). */
  private offerIrcSetup(profileId: string) {
    const p = this.profileById(profileId);
    if (!p || p.target.type !== 'managed' || p.onboarded || this.ircSetup) return;
    if (this.allMetas.some((m) => this.owner[m.id] === profileId && m.plugin === 'irc' && m.kind === 'server')) this.markOnboarded(profileId);
    else this.ircSetup = { profileId, waiting: null, error: null, slow: false };
  }

  /** The shares list (closing Settings, from where it can be opened). */
  openShares() {
    this.settingsOpen = false;
    this.sharesOpen = true;
  }

  /** Add an IRC network to a connection's WeeChat (by default the one shown), or change one
   *  (`edit`), above Settings. */
  openIrcSetup(profileId: string | null = this.profileId, edit: Network | null = null) {
    if (!profileId) return;
    this.ircSetup = { profileId, waiting: null, error: null, slow: false, edit };
  }

  /** The Join dialog: a channel of a network, typed or picked from its list (JoinDialog). */
  joinOpen = $state<{ profileId: string; server: string } | null>(null);
  /** A channel's settings (ChannelDialog): its topic, modes, lists… */
  channelSettings = $state<{ profileId: string; server: string; channel: string; bufferId: number } | null>(null);

  /** Open a channel's settings, for an IRC channel's buffer. */
  openChannelSettings(m: BufferMeta) {
    const profileId = this.owner[m.id];
    const channel = m.local_variables.channel;
    if (!profileId || !m.server || !channel || m.plugin !== 'irc' || m.kind !== 'channel') return;
    this.channelSettings = { profileId, server: m.server, channel, bufferId: m.id };
  }

  /** Join a channel of a network and show it when it opens (shown at once if already open). */
  async joinChannel(profileId: string, server: string, channel: string, key: string | null = null) {
    const name = `irc.${server}.${channel.startsWith('#') || channel.startsWith('&') ? channel : `#${channel}`}`.toLowerCase();
    const open = this.metas.find((m) => m.name.toLowerCase() === name && this.owner[m.id] === profileId);
    if (open) return this.select(open.id);
    this.pendingJoin = { profileId, name, until: Date.now() + 15_000 };
    await invoke('join_channel', { profileId, server, channel, key });
  }

  /** The server buffers (by name) that WeeChat welcomed while the setup ran, and their ids. */
  private ircWelcomed = new Map<string, number>();

  /** The network set up is connected: its buffer is shown (from Settings → Networks,
   *  Settings stays open: behind it). */
  private ircSetupDone(profileId: string, bufferId: number) {
    clearTimeout(this.ircSetupTimer);
    this.ircSetup = null;
    this.ircWelcomed.clear();
    this.select(bufferId);
    this.markOnboarded(profileId);
  }

  /** Close (and with `skip`, don't offer again). */
  closeIrcSetup(skip: boolean) {
    clearTimeout(this.ircSetupTimer);
    const profileId = this.ircSetup?.profileId;
    this.ircSetup = null;
    if (skip && profileId) this.markOnboarded(profileId);
  }

  async runIrcSetup(form: IrcSetupForm) {
    if (!this.ircSetup) return;
    const { profileId, edit } = this.ircSetup;
    this.ircSetup = { profileId, waiting: null, error: null, slow: false, edit };
    this.ircWelcomed.clear();
    try {
      const server = await invoke<string>('setup_irc', { profileId, form });
      if (!this.ircSetup) return;
      const welcomed = this.ircWelcomed.get(server);
      if (welcomed !== undefined) return this.ircSetupDone(profileId, welcomed);
      this.ircSetup = { profileId, waiting: server, error: null, slow: false, edit };
      clearTimeout(this.ircSetupTimer);
      // WeeChat's own errors (nick in use, sign-in refused) are printed in the server buffer.
      this.ircSetupTimer = setTimeout(() => {
        if (this.ircSetup?.waiting) this.ircSetup = { ...this.ircSetup, slow: true };
      }, 20_000);
    } catch (e) {
      if (this.ircSetup) this.ircSetup = { profileId, waiting: null, error: String(e), slow: false, edit };
    }
  }

  /** Show the server buffer the setup is waiting for (and leave the dialog). */
  showIrcSetupServer() {
    const s = this.ircSetup;
    const m = s?.waiting ? this.allMetas.find((b) => b.name === s.waiting && this.owner[b.id] === s.profileId) : undefined;
    this.closeIrcSetup(true);
    if (m) this.select(m.id);
  }

  async markOnboarded(profileId: string) {
    const p = this.profileById(profileId);
    if (!p || p.onboarded) return;
    try {
      const updated = await invoke<Profile>('set_onboarded', { profileId: p.id });
      this.settings = { ...this.settings, profiles: this.settings.profiles.map((x) => (x.id === updated.id ? updated : x)) };
    } catch {
      // Offered again next time.
    }
  }

  // ---- watch list (G17) ----

  /** Watched nicks of the connected profile. */
  /** IRC servers marked away: the irc plugin's `away` local variable on their buffers. */
  get away(): { server: string; message: string; bufferId: number }[] {
    return this.allMetas
      .filter((m) => m.local_variables.type === 'server' && m.local_variables.away)
      .map((m) => ({ server: m.local_variables.server ?? m.short_name, message: m.local_variables.away, bufferId: m.id }));
  }

  /** "/away -all " in the message box, to type why (Enter sets it on every server). */
  setAway() {
    this.insert('/away -all', 'command');
  }

  /** Back on every server, in every WeeChat that has one away. */
  async back() {
    const done = new Set<string>();
    for (const server of this.away) {
      const p = this.owner[server.bufferId];
      if (done.has(p)) continue;
      done.add(p);
      await this.command(server.bufferId, '/away -all');
    }
  }

  /** The words that mention the user besides the nick (WeeChat's `weechat.look.highlight`),
   *  in the WeeChat shown. */
  highlightWords(): Promise<string[]> {
    return invoke<string[]>('highlight_words', { profileId: this.profileId });
  }

  setHighlightWords(words: string[]): Promise<void> {
    return invoke('set_highlight_words', { profileId: this.profileId, words });
  }

  /** Watched nicks of the connection shown, or of `profileId`. */
  watchListOf(profileId: string | null = this.profileId): string[] {
    return (profileId ? this.settings.watch[profileId] : undefined) ?? [];
  }

  get watchList(): string[] {
    return this.watchListOf();
  }

  /** Whether `nick` is watched in the connection of `meta` (else the one shown). */
  isWatched(nick: string, meta?: BufferMeta): boolean {
    const n = nick.toLowerCase();
    return this.watchListOf(meta ? this.profileOf(meta.id) : this.profileId).some((w) => w.toLowerCase() === n);
  }

  async setWatched(nick: string, on: boolean, meta?: BufferMeta) {
    const profileId = meta ? this.profileOf(meta.id) : this.profileId;
    if (!profileId) return;
    const others = this.watchListOf(profileId).filter((w) => w.toLowerCase() !== nick.toLowerCase());
    const nicks = on ? [...others, nick] : others;
    await this.saveForProfile('watch', profileId, nicks, () => invoke('set_watch', { profileId, nicks }));
  }

  // ---- find in the buffer (Ctrl+F, W2) ----

  /** The find bar over the timeline: what is looked for, and the match shown (an index into
   *  `findHits`; past the end, the newest). Null while closed. */
  find = $state<{ query: string; at: number } | null>(null);
  /** Asks the find bar to take the focus (Ctrl+F while it is open). */
  findFocus = $state(0);
  /** The matches among the shown buffer's loaded lines, oldest first. */
  findHits = $derived(
    this.find && this.buffer ? findHits(this.buffer.lines, this.find.query, { showFiltered: !this.prefs.hide_filtered_lines }) : [],
  );
  /** The match shown: by default the newest. */
  get findAt(): number {
    return this.find ? Math.min(this.find.at, this.findHits.length - 1) : -1;
  }

  openFind() {
    this.switcherOpen = false;
    if (this.view === 'mentions') {
      this.view = 'buffer';
      this.notifyView();
    }
    this.find ??= { query: '', at: Infinity };
    this.findFocus++;
  }

  /** A new query: from the newest match. */
  setFindQuery(query: string) {
    this.find = { query, at: Infinity };
  }

  /** To the older (-1) or newer (1) match, round from the end. */
  findStep(dir: -1 | 1) {
    const n = this.findHits.length;
    if (!this.find || !n) return;
    this.find = { ...this.find, at: (this.findAt + dir + n) % n };
  }

  closeFind() {
    this.find = null;
  }

  /** Beyond the loaded lines: the query goes to message search. */
  findOlder() {
    const text = this.find?.query.trim() ?? '';
    this.find = null;
    this.searchForm = { ...this.searchForm, text, all: false };
    this.openSearch();
    this.runSearch().catch(() => {});
  }

  // ---- message search (G15) ----

  /** The search panel beside the timeline, its form and its last results (kept across buffers). */
  searchOpen = $state(false);
  searchForm = $state<SearchForm>({ text: '', all: false, allConnections: false, matchCase: false, nick: '', mentionsOnly: false, since: '' });
  searchResults = $state<SearchResults | null>(null);
  searchBusy = $state(false);
  searchError = $state<string | null>(null);
  private searchSeq = 0;

  openSearch() {
    this.switcherOpen = false;
    if (this.view === 'mentions') {
      this.view = 'buffer';
      this.notifyView();
    }
    this.searchOpen = true;
  }

  /** Search with the form as it is; an answer to an older search is dropped. */
  async runSearch() {
    const f = this.searchForm;
    const seq = ++this.searchSeq;
    if ((!f.text.trim() && !f.nick.trim() && !f.mentionsOnly) || this.current === null) {
      this.searchResults = null;
      this.searchBusy = false;
      this.searchError = null;
      return;
    }
    // "Every buffer": of the current buffer's connection, or of all with `allConnections`.
    const mine = this.profileOf(this.current);
    const bufferIds = f.all ? this.allMetas.filter((m) => f.allConnections || this.owner[m.id] === mine).map((m) => m.id) : [this.current];
    const query = {
      text: f.text,
      match_case: f.matchCase,
      nick: f.nick.trim() || null,
      mentions_only: f.mentionsOnly,
      since_ms: f.since ? new Date(`${f.since}T00:00`).getTime() : null,
    };
    this.searchBusy = true;
    this.searchError = null;
    try {
      const r = await invoke<SearchResults>('search', { bufferIds, query });
      if (seq === this.searchSeq) this.searchResults = r;
    } catch (e) {
      if (seq === this.searchSeq) {
        this.searchError = String(e);
        this.searchResults = null;
      }
    } finally {
      if (seq === this.searchSeq) this.searchBusy = false;
    }
  }

  // ---- mentions (G16) ----

  /** When the Mentions view was last opened (ms): the earliest of the open profiles'. */
  get mentionsSeen(): number {
    const seen = this.conns.map((c) => this.settings.mentions_seen[c.profileId] ?? 0);
    return seen.length ? Math.min(...seen) : 0;
  }

  /** Mentions since the view was last opened (each against its own profile's date). */
  get newMentions(): number {
    let n = 0;
    for (const c of this.conns) {
      const mine = this.mentions.filter((m) => m.profile === c.profileId);
      n += mentionsSince(mine, this.settings.mentions_seen[c.profileId] ?? 0);
    }
    return n;
  }

  /** Whether a connection is open (connected or trying to). */
  private isOpen(profileId: string): boolean {
    return this.conns.some((c) => c.profileId === profileId);
  }

  /** Load the mention history of a profile, or (none given) of every open one. */
  async loadMentions(profileId?: string) {
    const ids = profileId ? [profileId] : this.conns.map((c) => c.profileId);
    for (const id of ids) {
      let list: Mention[] = [];
      try {
        list = await invoke<Mention[]>('mentions', { profileId: id });
      } catch {
        // None shown for it.
      }
      // Closed meanwhile: its mentions went with it.
      if (!this.isOpen(id)) continue;
      this.mentionHistory = byDate([...this.mentionHistory.filter((m) => m.profile !== id), ...list]);
    }
  }

  /** Load the saved messages of a profile, or (none given) of every open one. */
  async loadSaved(profileId?: string) {
    const ids = profileId ? [profileId] : this.conns.map((c) => c.profileId);
    for (const id of ids) {
      let list: Mention[] = [];
      try {
        list = await invoke<Mention[]>('saved_lines', { profileId: id });
      } catch {
        // None shown for it.
      }
      if (!this.isOpen(id)) continue;
      this.saved = byDate([...this.saved.filter((m) => m.profile !== id), ...list]);
    }
  }

  /** The saved messages by profile, buffer and text, for [`savedLine`] (asked of every row). */
  private savedIndex = $derived.by(() => {
    const index = new Map<string, Mention[]>();
    for (const s of this.saved) {
      const k = `${s.profile}\u0000${s.buffer}\u0000${s.text}`;
      let all = index.get(k);
      if (!all) index.set(k, (all = []));
      all.push(s);
    }
    return index;
  });

  /** The saved message that is this line, if it is saved (by profile, buffer, date and text). */
  savedLine(meta: BufferMeta, line: LineView): Mention | undefined {
    if (!this.saved.length) return undefined;
    const profile = this.profileOf(meta.id);
    const same = this.savedIndex.get(`${profile}\u0000${meta.name}\u0000${plain(line.message)}`);
    return same?.find((s) => Math.abs(s.date - line.date) < 1000);
  }

  /** Save a line to come back to, or unsave it. */
  async toggleSaved(meta: BufferMeta, line: LineView) {
    const profile = this.profileOf(meta.id);
    if (!profile) return;
    const saved = this.savedLine(meta, line);
    const entry: Mention = saved ?? { profile, date: line.date, buffer: meta.name, label: meta.label, line_id: line.id, nick: line.nick, text: plain(line.message) };
    await invoke(saved ? 'unsave_line' : 'save_line', { line: entry });
    await this.loadSaved(profile);
  }

  /** Show the Mentions view (its Mentions or Saved list); what it lists counts as seen. */
  openMentions(tab: 'mentions' | 'saved' = 'mentions') {
    this.mentionsTab = tab;
    if (tab === 'saved') this.loadSaved();
    this.view = 'mentions';
    this.switcherOpen = false;
    this.loadMentions();
    this.markMentionsSeen();
    this.notifyView();
  }

  /** What the Mentions view lists now counts as seen, in every open profile. */
  markMentionsSeen() {
    const date = Date.now();
    const seen = { ...this.settings.mentions_seen };
    for (const c of this.conns) {
      seen[c.profileId] = date;
      invoke('set_mentions_seen', { profileId: c.profileId, date }).catch(() => {});
    }
    this.settings = { ...this.settings, mentions_seen: seen };
  }

  /** Keep, or stop keeping, the history of a profile on this computer (G19). */
  async setHistory(profileId: string, on: boolean) {
    const updated = await invoke<Profile>('set_history', { profileId, on });
    this.settings = { ...this.settings, profiles: this.settings.profiles.map((x) => (x.id === updated.id ? updated : x)) };
  }

  /** Delete what the history holds for a profile (G19). */
  async deleteHistory(profileId: string) {
    await invoke('delete_history', { profileId });
  }

  /** Delete the mention history of the connection shown. */
  async clearMentionHistory() {
    const profileId = this.profileId;
    if (!profileId) return;
    await invoke('clear_mentions', { profileId });
    this.mentionHistory = this.mentionHistory.filter((m) => m.profile !== profileId);
  }

  /** Open a buffer at a line (from the Mentions view or a search result). */
  openAt(bufferId: number, line: { lineId: number | null; date: number; text: string }) {
    this.reveal = { bufferId, ...line };
    this.select(bufferId);
  }

  select(id: number) {
    // Gone meanwhile (closed while a menu was open): nothing changes.
    if (!this.store.buffers[id]) return;
    // Shown in the other pane of a split: typed in there.
    if (id === this.split && this.splitBuffer) {
      this.view = 'buffer';
      return this.focusPane(id);
    }
    if (id === this.split) this.split = null;
    const prev = this.current;
    this.leaving(prev);
    this.view = 'buffer';
    if (id !== this.current) this.find = null;
    this.current = id;
    this.marker = this.markerFor(id);
    this.notifyView();
  }

  /** Buffers ordered for keyboard navigation (sidebar order). */
  navOrder(): number[] {
    return this.metas.map((m) => m.id);
  }

  selectRelative(delta: number) {
    const ids = this.navOrder();
    if (!ids.length) return;
    const i = this.current === null ? -1 : ids.indexOf(this.current);
    this.select(ids[(i + delta + ids.length) % ids.length]);
  }

  /** Jump to the buffer with the most important unread activity (like WeeChat's Alt+A). */
  nextActivity() {
    let best: { id: number; score: number } | null = null;
    for (const id of this.navOrder()) {
      if (id === this.current) continue;
      const c = this.store.buffers[id].hotlist.counts;
      const score = c[3] ? 4000 + c[3] : c[2] ? 3000 + c[2] : c[1] ? 2000 + c[1] : c[0] ? 1000 : 0;
      if (score && (!best || score > best.score)) best = { id, score };
    }
    if (best) this.select(best.id);
  }

  /** Send a line to a buffer (by default the one shown). */
  async send(text: string, bufferId: number | null = this.current) {
    if (bufferId === null) return;
    const meta = this.store.buffers[bufferId]?.meta;
    const key = meta && this.draftKey(meta);
    // In the sent lines at once (Up brings it back while WeeChat answers), taken out again if
    // it was not sent; the Composer then puts the text back in the box.
    let added = false;
    if (meta && key) {
      const h = this.sent.get(key) ?? [];
      added = h[h.length - 1] !== text;
      if (added) h.push(text);
      this.sent.set(key, h.slice(-200));
      this.drafts.delete(key);
      this.persistDrafts(this.owner[meta.id]);
    }
    try {
      await invoke('send_input', { bufferId, text });
    } catch (e) {
      const h = key ? this.sent.get(key) : undefined;
      if (added && meta && key && h?.[h.length - 1] === text) {
        this.sent.set(key, h.slice(0, -1));
        this.persistDrafts(this.owner[meta.id]);
      }
      throw e;
    }
  }

  complete(text: string, position: number): Promise<Completion> {
    return invoke<Completion>('complete', { bufferId: this.current, text, position });
  }

  async loadMore(id: number): Promise<boolean> {
    return invoke<boolean>('load_more', { bufferId: id });
  }

  /** Run a WeeChat command (or send text) on a buffer. */
  async command(bufferId: number, text: string) {
    await invoke('send_input', { bufferId, text });
  }

  /** Something shared into Blether (Android's Share), waiting for a buffer to be chosen in
   *  the switcher: text for its message box, or a file to upload. */
  share = $state<{ text: string | null; path: string | null } | null>(null);

  /** Ask where a share goes: the switcher, opened afresh in its share mode. */
  private offerShare(share: { text: string | null; path: string | null }) {
    if (this.switcherOpen) {
      // Open already (Ctrl+K): closed first, as it was opened to jump, not to share.
      this.switcherOpen = false;
      tick().then(() => this.offerShare(share));
      return;
    }
    this.share = share;
    this.switcherOpen = true;
  }

  /** The shared text or file goes to this buffer: the text into its message box, the file to
   *  the upload sheet (or, with uploads off, a word about it with a way to Settings). */
  async shareTo(bufferId: number) {
    const share = this.share;
    this.share = null;
    if (!share) return;
    this.select(bufferId);
    if (share.text) this.insert(share.text, true);
    else if (share.path && this.uploadsOn) await this.uploadPath(share.path);
    else if (share.path) {
      this.upload = {
        file: { id: '', name: 'File', size: 0, mime: '', preview: null },
        busy: false,
        error: 'Uploads are off. Turn them on in Settings → Uploads, then share the file again.',
        settings: true,
      };
    }
  }

  /** A notification's buffer to open once it is known (Blether was still connecting). */
  private pendingOpen: { buffer_id: number; text?: string | null } | null = null;

  /** Show a notification's buffer; with text (a reply that could not be sent from it), that
   *  goes into its message box. */
  private openFromNotification(e: { buffer_id: number; text?: string | null }) {
    this.pendingOpen = null;
    this.select(e.buffer_id);
    if (e.text) this.insert(e.text, true);
  }

  /** Open a context menu at the pointer. */
  openMenu(e: MouseEvent, label: string, items: MenuEntry[]) {
    e.preventDefault();
    e.stopPropagation();
    this.menu = { x: e.clientX, y: e.clientY, label, items };
    // A long press (not a tap on a ⋯ button): the vibration Android's own long presses give.
    if (ANDROID && e.type !== 'click') invoke('haptic').catch(() => {});
  }

  /** The nick menu (nicklist row, nick or avatar in a message). `tags`: of a line by the nick,
   *  for its host (ignore mask). */
  nickMenuItems(meta: BufferMeta, nick: string, tags: readonly string[] = []): MenuEntry[] {
    return nickMenu(meta, this.isWatched(nick, meta)).map((a): MenuEntry => (a === '|' ? { separator: true } : this.nickItem(meta, nick, a, tags)));
  }

  private nickItem(meta: BufferMeta, nick: string, action: NickAction, tags: readonly string[]): MenuEntry {
    const run = (opts: { reason?: string; mask?: string } = {}) => {
      const cmd = ircCommand(action, nick, { ...opts, server: meta.server });
      if (cmd) this.command(meta.id, cmd).catch(() => {});
    };
    const item = { id: `nick-${action}`, label: NICK_LABELS[action], danger: ASKS.has(action) };
    if (action === 'mention') return { ...item, onSelect: () => (this.current === meta.id ? this.insert(nick) : undefined) };
    if (action === 'query') return { ...item, onSelect: () => this.openQuery(meta, nick).catch(() => {}) };
    if (action === 'watch' || action === 'unwatch') return { ...item, icon: 'eye', onSelect: () => this.setWatched(nick, action === 'watch', meta).catch(() => {}) };
    if (action === 'whois') {
      // WeeChat prints the answer in the server buffer: show it there.
      return {
        ...item,
        onSelect: () => {
          run();
          const srv = this.metas.find((m) => m.plugin === 'irc' && m.kind === 'server' && m.server === meta.server && this.owner[m.id] === this.owner[meta.id]);
          if (srv) this.select(srv.id);
        },
      };
    }
    if (action === 'ignores') return { ...item, onSelect: () => this.openSettings('Ignores') };
    if (!ASKS.has(action)) return { ...item, onSelect: () => run() };
    if (action === 'ignore') {
      const mask = ignoreMask(nick, tags);
      return {
        ...item,
        onSelect: () =>
          (this.ask = {
            title: `Ignore ${nick}?`,
            message: `WeeChat will hide what ${mask} says${meta.server ? ` on ${meta.server}` : ''}. Settings → Ignores lists who is ignored, to undo it.`,
            confirmLabel: 'Ignore',
            danger: true,
            onConfirm: () => run({ mask }),
          }),
      };
    }
    const ban = action === 'kickban';
    return {
      ...item,
      onSelect: () =>
        (this.ask = {
          title: ban ? `Kick and ban ${nick}?` : `Kick ${nick}?`,
          message: ban ? `${nick} is removed from ${meta.label} and cannot join again until unbanned.` : `${nick} is removed from ${meta.label}.`,
          confirmLabel: ban ? 'Kick and ban' : 'Kick',
          danger: true,
          field: { label: 'Reason (optional)', placeholder: 'Reason' },
          onConfirm: (reason) => run({ reason }),
        }),
    };
  }

  /** The menu of a message row: copy it, its link, or quote it in the composer. */
  messageMenuItems(meta: BufferMeta, line: LineView, selection = ''): MenuEntry[] {
    const text = plain(line.message);
    const link = onlyLink(line.message);
    const copy = (t: string) => navigator.clipboard.writeText(t).catch(() => {});
    const items: MenuEntry[] = [];
    if (selection.trim()) items.push({ id: 'copy-selection', label: 'Copy selection', icon: 'copy', onSelect: () => copy(selection) });
    items.push({ id: 'copy-message', label: 'Copy message', icon: 'copy', onSelect: () => copy(text) });
    if (link) items.push({ id: 'copy-link', label: 'Copy link', icon: 'link', onSelect: () => copy(link) });
    if (this.current === meta.id) items.push({ id: 'quote', label: 'Quote', icon: 'quote', onSelect: () => this.insert(quoteText(line.nick, text), true) });
    if (this.profileOf(meta.id)) {
      const saved = !!this.savedLine(meta, line);
      items.push({ id: saved ? 'unsave' : 'save', label: saved ? 'Unsave' : 'Save', icon: 'bookmark', onSelect: () => this.toggleSaved(meta, line).catch(() => {}) });
    }
    return items;
  }

  /** Put text into the current buffer's composer (once: the composer consumes the request). */
  insert(text: string, mode: boolean | 'command' = false) {
    if (this.current === null) return;
    this.insertRequest = mode === 'command' ? { bufferId: this.current, text, command: true } : { bufferId: this.current, text, raw: mode };
  }

  /** Where a buffer's draft and sent lines are kept: its profile and full name. */
  private draftKey(meta: BufferMeta): string | null {
    const p = this.owner[meta.id];
    return p ? `${p}\n${meta.name}` : null;
  }

  /** A buffer's unsent input. */
  draft(meta: BufferMeta): string | undefined {
    const key = this.draftKey(meta);
    return key ? this.drafts.get(key) : undefined;
  }

  /** The lines sent in a buffer (in this and earlier sessions), oldest first. */
  sentLines(meta: BufferMeta): string[] {
    const key = this.draftKey(meta);
    return (key && this.sent.get(key)) || [];
  }

  /** Keep a buffer's unsent input (none when empty), by its profile and full name. */
  setDraft(meta: BufferMeta, text: string) {
    const key = this.draftKey(meta);
    if (!key || (this.drafts.get(key) ?? '') === (text.trim() ? text : '')) return;
    if (text.trim()) this.drafts.set(key, text);
    else this.drafts.delete(key);
    this.persistDrafts(this.owner[meta.id]);
  }

  /** Saved drafts and sent lines of a profile (after a restart, or when it opens). */
  private async loadDrafts(profileId: string) {
    this.draftsProfiles.add(profileId);
    let stored: Record<string, { draft?: string; history?: string[] }> = {};
    try {
      stored = await invoke('drafts', { profileId });
    } catch {
      return;
    }
    // Closed meanwhile: read again when it opens.
    if (!this.isOpen(profileId)) {
      this.draftsProfiles.delete(profileId);
      return;
    }
    for (const [name, e] of Object.entries(stored)) {
      const key = `${profileId}\n${name}`;
      if (e.draft && !this.drafts.has(key)) this.drafts.set(key, e.draft);
      if (e.history?.length && !this.sent.has(key)) this.sent.set(key, e.history);
    }
    this.draftsLoaded++;
  }

  /** Write a profile's drafts and sent lines a second after the last change (drafts.json). */
  private persistDrafts(profileId: string | undefined) {
    if (!profileId || !this.prefs.keep_drafts) return;
    clearTimeout(this.draftsTimers.get(profileId));
    this.draftsTimers.set(
      profileId,
      setTimeout(() => this.writeDrafts(profileId), 1000),
    );
  }

  private writeDrafts(profileId: string) {
    this.draftsTimers.delete(profileId);
    const prefix = `${profileId}\n`;
    const entries: Record<string, { draft?: string; history?: string[] }> = {};
    for (const [key, draft] of this.drafts) if (key.startsWith(prefix)) entries[key.slice(prefix.length)] = { draft };
    for (const [key, history] of this.sent) {
      if (!key.startsWith(prefix)) continue;
      const name = key.slice(prefix.length);
      entries[name] = { ...entries[name], history };
    }
    invoke('save_drafts', { profileId, entries }).catch(() => {});
  }

  /** Write the drafts waiting for their second now: the page is going (closed, or put away
   *  by Android, which may end it). */
  flushDrafts() {
    for (const [profileId, t] of [...this.draftsTimers]) {
      clearTimeout(t);
      this.writeDrafts(profileId);
    }
  }

  /** Remove drafts.json (what is typed in this session stays). */
  async deleteSavedDrafts() {
    for (const t of this.draftsTimers.values()) clearTimeout(t);
    this.draftsTimers.clear();
    await invoke('delete_drafts');
  }

  /** The current theme's fine-tuning (sizes, widths, bar, frame, texture), defaults filled in. */
  get tuned(): Tuned {
    return tuningOf(this.prefs);
  }

  /** The Cyber theme is on: its own markup (glyphs, pin mark) applies. */
  get cyber(): boolean {
    return this.prefs.theme === 'cyber';
  }

  /** The current look and what it adds (lib/looks.ts). */
  get look(): Look {
    return look(this.prefs.theme);
  }

  // ---- uploads (off unless an upload target is chosen) ----

  get uploadsOn(): boolean {
    return this.prefs.upload_target !== 'off';
  }

  /** A pasted file (its bytes go to the backend as a raw body). */
  async uploadFile(file: File) {
    if (!this.uploadsOn) return;
    const bytes = new Uint8Array(await file.arrayBuffer());
    await this.offerUpload(() =>
      invoke<Prepared>('upload_prepare', bytes, { headers: { 'x-name': encodeURIComponent(file.name || 'pasted'), 'x-mime': file.type } }),
    );
  }

  /** Pasted text (G14), uploaded as paste.txt. `restore` runs if the upload is cancelled. */
  async uploadText(text: string, restore?: () => void) {
    if (!this.uploadsOn) return restore?.();
    const bytes = UTF8.encode(text);
    await this.offerUpload(
      () => invoke<Prepared>('upload_prepare', bytes, { headers: { 'x-name': 'paste.txt', 'x-mime': 'text/plain; charset=utf-8' } }),
      restore,
    );
  }

  /** A dropped or chosen file. */
  async uploadPath(path: string) {
    if (!this.uploadsOn) return;
    await this.offerUpload(() => invoke<Prepared>('upload_prepare_path', { path }));
  }

  private async offerUpload(prepare: () => Promise<Prepared>, restore?: () => void) {
    if (this.upload?.busy) return restore?.();
    try {
      const file = await prepare();
      this.upload = { file, busy: false, error: null, restore };
      if (!this.prefs.upload_confirm) await this.confirmUpload();
    } catch (e) {
      this.upload = { file: { id: '', name: 'File', size: 0, mime: '', preview: null }, busy: false, error: String(e), restore };
    }
  }

  async confirmUpload() {
    const u = this.upload;
    if (!u || u.busy || !u.file.id) return;
    // The buffer it was made in (by profile and full name, which survive a reconnect): another
    // may be shown by the time the upload is done, and the link must not go there.
    const from = this.current === null ? undefined : this.store.buffers[this.current]?.meta;
    const fromKey = from && this.draftKey(from);
    this.upload = { ...u, busy: true, error: null };
    try {
      const { link } = await invoke<{ link: string; ident: string }>('upload_start', { id: u.file.id });
      // Cancelled while it was uploading: its link goes nowhere.
      if (this.upload?.file.id !== u.file.id) return;
      this.upload = null;
      const meta = fromKey ? this.allMetas.find((m) => this.draftKey(m) === fromKey) : undefined;
      if (!meta) {
        // Its buffer is gone (or there was none): offered in the composer shown, not sent.
        this.insert(link, true);
      } else if (this.prefs.upload_auto_send) {
        await this.send(link, meta.id);
      } else if (meta.id === this.current || meta.id === this.split) {
        this.insertRequest = { bufferId: meta.id, text: link, raw: true };
      } else {
        const draft = this.draft(meta)?.trimEnd();
        this.setDraft(meta, draft ? `${draft} ${link} ` : `${link} `);
      }
    } catch (e) {
      // Cancelled (the sheet is gone, or shows another file): nothing to say.
      if (this.upload?.file.id === u.file.id) this.upload = { ...u, busy: false, error: String(e) };
    }
  }

  /** Close the upload sheet; a file being uploaded stops being uploaded. */
  cancelUpload() {
    const id = this.upload?.file.id;
    const restore = this.upload?.restore;
    this.upload = null;
    restore?.();
    if (id) invoke('upload_cancel', { id }).catch(() => {});
  }

  // ---- channel links ----

  /** A channel joined from a link: selected when its buffer opens in that connection (within
   *  15 s). */
  private pendingJoin: { profileId: string; name: string; until: number } | null = null;

  /** Open an IRC channel from a link: select its buffer, or join it on that server; in the
   *  connection `profileId` (else the current buffer's, else any). */
  async openChannel(server: string, channel: string, profileId: string | null = this.profileOf(this.current)) {
    const name = `irc.${server}.${channel}`.toLowerCase();
    const metas = profileId ? this.metas.filter((m) => this.owner[m.id] === profileId) : this.metas;
    const open = metas.find((m) => m.name.toLowerCase() === name);
    if (open) return this.select(open.id);
    const srv = metas.find((m) => m.plugin === 'irc' && m.kind === 'server' && m.server === server);
    const owner = srv && this.owner[srv.id];
    if (!srv || !owner) return;
    this.pendingJoin = { profileId: owner, name, until: Date.now() + 15_000 };
    await invoke('send_input', { bufferId: srv.id, text: `/join ${channel}` });
  }

  /** Fetch the lines shown again for what WeeChat's filters hide now (changed elsewhere), in
   *  the WeeChat shown. */
  refreshFilters() {
    if (this.profileId) invoke('refresh_filters', { profileId: this.profileId }).catch(() => {});
  }

  /** A private chat with `nick` on `meta`'s server: selected if open, else opened with
   *  `/query` (on `meta`) and selected when its buffer opens. */
  async openQuery(meta: BufferMeta, nick: string) {
    const name = `irc.${meta.server}.${nick}`.toLowerCase();
    const open = this.metas.find((m) => m.name.toLowerCase() === name && this.owner[m.id] === this.owner[meta.id]);
    if (open) return this.select(open.id);
    const owner = this.owner[meta.id];
    if (owner) this.pendingJoin = { profileId: owner, name, until: Date.now() + 15_000 };
    await this.command(meta.id, `/query ${nick}`);
  }

  /** A link that arrived before the buffers did: opened after the next sync. */
  private pendingLink: IrcLink | null = null;

  /** Open an `irc://` link: its channel if open, else join it on the connected server with
   *  that host; with no such server, ask which one. */
  openIrcLink(link: IrcLink) {
    if (!this.store.order.length) {
      this.pendingLink = link;
      return;
    }
    const servers = this.metas.filter((m) => m.plugin === 'irc' && m.kind === 'server' && m.server);
    const match = servers.filter((m) => serverMatches(m, link));
    if (match.length === 1) return this.joinLink(match[0], link);
    if (!servers.length) {
      this.ask = {
        title: 'No IRC server',
        message: `Blether was asked to open ${linkLabel(link)}, but WeeChat has no IRC server. Add one in WeeChat first (/server add).`,
        confirmLabel: 'OK',
        onConfirm: () => {},
      };
      return;
    }
    // None (or several) with that host: let the user choose.
    const items: MenuEntry[] = (match.length ? match : servers).map((m) => ({
      id: `link-server-${m.server}-${m.id}`,
      label: `${link.channels.length ? `Join ${link.channels.join(', ')}` : 'Open'} on ${m.server}${this.several ? ` (${this.profileById(this.owner[m.id])?.name ?? ''})` : ''}`,
      icon: 'server',
      onSelect: () => this.joinLink(m, link),
    }));
    this.menu = { x: window.innerWidth / 2 - 120, y: window.innerHeight / 3, label: `Open ${linkLabel(link)}`, items };
  }

  private async joinLink(server: BufferMeta, link: IrcLink) {
    const [first, ...rest] = link.channels;
    if (!first) return this.select(server.id);
    const profileId = this.owner[server.id] ?? null;
    for (const c of rest) await this.openChannel(server.server!, c, profileId);
    await this.openChannel(server.server!, first, profileId);
  }

  // ---- media previews ----

  /** Previews shown (true) or hidden by the user, per line and link, for the session (the
   *  latest choices: older ones go back to the setting's). */
  embedShown = new RecentMap<string, boolean>(2000);

  /** The buffer's override: previews on/off there, or `null` for the global setting. */
  mediaOverride(meta: BufferMeta): boolean | null {
    const p = this.profileOf(meta.id);
    return (p ? this.settings.media_overrides[p]?.[meta.name] : undefined) ?? null;
  }

  /** Preview mode in a buffer, with its override applied. */
  previewMode(meta: BufferMeta): Prefs['media_previews'] {
    const over = this.mediaOverride(meta);
    if (over === false) return 'off';
    if (over === true && this.prefs.media_previews === 'off') return 'click';
    return this.prefs.media_previews;
  }

  /** Notifications in a buffer: muted, always, or as in settings (null). */
  notifyOverride(meta: BufferMeta): NotifyOverride | null {
    const p = this.profileOf(meta.id);
    return (p ? this.settings.notify_overrides[p]?.[meta.name] : undefined) ?? null;
  }
  async setNotifyOverride(meta: BufferMeta, value: NotifyOverride | null) {
    const profileId = this.profileOf(meta.id);
    if (!profileId) return;
    const name = meta.name;
    const mine = { ...(this.settings.notify_overrides[profileId] ?? {}) };
    if (value === null) delete mine[name];
    else mine[name] = value;
    await this.saveForProfile('notify_overrides', profileId, mine, () => invoke('set_notify_override', { profileId, buffer: name, value }));
  }
  async setMediaOverride(meta: BufferMeta, on: boolean | null) {
    const profileId = this.profileOf(meta.id);
    if (!profileId) return;
    const name = meta.name;
    const mine = { ...(this.settings.media_overrides[profileId] ?? {}) };
    if (on === null) delete mine[name];
    else mine[name] = on;
    await this.saveForProfile('media_overrides', profileId, mine, () => invoke('set_media_override', { profileId, buffer: name, on }));
  }

  /** Up1 servers whose links are previewed (decrypted by Blether). */
  get up1Servers(): string[] {
    return [this.prefs.upload_up1_server, 'https://share.riseup.net/'];
  }

  // ---- pinned buffers ----

  /** Full names of the buffers pinned in Blether for a profile. */
  pinsOf(profileId: string | null): Set<string> {
    return new Set(profileId ? (this.settings.pins[profileId] ?? []) : []);
  }

  isPinned(m: BufferMeta): boolean {
    return isPinned(m, { pins: this.pinsOf(this.profileOf(m.id)), respectWeechatPinned: this.prefs.respect_weechat_pinned });
  }

  async setPinned(m: BufferMeta, on: boolean) {
    const profileId = this.profileOf(m.id);
    if (!profileId) return;
    const name = m.name;
    const current = this.settings.pins[profileId] ?? [];
    const names = on ? [...current.filter((n) => n !== name), name] : current.filter((n) => n !== name);
    await this.saveForProfile('pins', profileId, names, () => invoke('set_pins', { profileId, names }));
  }

  /** Show a profile's new `value` for `key` at once and save it; put back what it was if the
   *  save fails (unless something changed it since). */
  private async saveForProfile<K extends 'watch' | 'notify_overrides' | 'media_overrides' | 'pins'>(
    key: K,
    profileId: string,
    value: Settings[K][string],
    save: () => Promise<unknown>,
  ) {
    const set = (v: Settings[K][string] | undefined) => {
      const all = { ...this.settings[key] } as Settings[K];
      if (v === undefined) delete all[profileId];
      else all[profileId] = v;
      this.settings = { ...this.settings, [key]: all };
    };
    const before = this.settings[key][profileId] as Settings[K][string] | undefined;
    set(value);
    try {
      await save();
    } catch (e) {
      if (this.settings[key][profileId] === value) set(before);
      throw e;
    }
  }

  /** A buffer being unpinned that is also pinned by WeeChat's variable (asks what to do). */
  unpinAsk = $state<BufferMeta | null>(null);

  async togglePin(m: BufferMeta) {
    if (!this.isPinned(m)) return this.setPinned(m, true);
    if (this.pinsOf(this.profileOf(m.id)).has(m.name)) await this.setPinned(m, false);
    if (this.prefs.respect_weechat_pinned && isWeechatPinned(m)) this.unpinAsk = m;
  }

  /** Remove WeeChat's `pinned` local variable (Glowing Bear's pin) from a buffer. */
  async removeWeechatPin(id: number) {
    await invoke('send_input', { bufferId: id, text: '/buffer set localvar_del_pinned' });
  }

  // ---- connection management ----

  /** Connect to a profile, beside the connections open. */
  async connect(profileId: string, opts: { totpCode?: string; password?: string } = {}) {
    this.connectOpen = false;
    this.connecting.add(profileId);
    if (!this.settings.open_profiles.includes(profileId)) this.settings = { ...this.settings, open_profiles: [...this.settings.open_profiles, profileId] };
    await invoke('connect', { profileId, totpCode: opts.totpCode ?? null, password: opts.password ?? null });
  }

  /** Versions and scripts of a connected WeeChat (by default the one shown). */
  connectionInfo(profileId: string | null = this.profileId): Promise<ConnectionInfo> {
    return invoke<ConnectionInfo>('connection_info', { profileId });
  }

  /** Reconnecting: try again now instead of waiting (one connection, or every one). */
  async retryNow(profileId: string | null = null) {
    await invoke('retry_now', { profileId });
  }

  /** Mark every buffer read (and WeeChat's too, when read state is synced). */
  async markAllRead() {
    await invoke('mark_all_read');
  }

  /** Disconnect a profile (by default the one shown); the others stay. */
  async disconnect(profileId: string | null = this.profileId) {
    if (!profileId) return;
    this.settings = { ...this.settings, open_profiles: this.settings.open_profiles.filter((p) => p !== profileId) };
    await invoke('disconnect', { profileId });
  }

  async saveProfile(
    profile: { id?: string; name: string; target: Target; remember_password: boolean },
    password: string | null,
    totpSecret: string | null,
    forgetSshSecret = false,
  ): Promise<Profile> {
    const saved = await invoke<Profile>('save_profile', { profile, password, totpSecret, forgetSshSecret });
    // In its place, as the settings keep it; a new one last.
    const profiles = this.settings.profiles;
    this.settings = {
      ...this.settings,
      profiles: profiles.some((p) => p.id === saved.id) ? profiles.map((p) => (p.id === saved.id ? saved : p)) : [...profiles, saved],
    };
    return saved;
  }

  async deleteProfile(id: string) {
    await invoke('delete_profile', { id });
    this.settings = { ...this.settings, profiles: this.settings.profiles.filter((p) => p.id !== id) };
  }

  /** Pin the certificate the relay just presented; `replace` a different one pinned before. */
  async trustCertificate(profileId: string, fingerprint: string, replace = false) {
    await invoke('trust_certificate', { profileId, fingerprint, replace });
    // Pinned only once Blether kept it, in the profiles as they are now.
    const profiles = this.settings.profiles.map((p) =>
      p.id === profileId && p.target.type === 'remote' ? { ...p, target: { ...p.target, pinned_cert: fingerprint } } : p,
    );
    this.settings = { ...this.settings, profiles };
  }

  /** Write the settings to a file, without secrets (G22). */
  exportSettings(path: string): Promise<void> {
    return invoke('export_settings', { path });
  }

  /** The profiles of a settings file to import, and which exist here. */
  importPreview(path: string): Promise<ImportProfile[]> {
    return invoke<ImportProfile[]>('import_preview', { path });
  }

  /**
   * Import a settings file: new profiles added, `replace` ones replaced, the preferences too
   * when `prefs`. A profile with risky SSH options is imported only if in `acceptRisky`.
   */
  async importSettings(path: string, replace: string[], acceptRisky: string[], prefs: boolean) {
    const settings = await invoke<Settings>('import_settings', { path, replace, acceptRisky, prefs });
    this.settings = withDefaults(settings);
  }

  /**
   * Use these preferences now and keep them. Blether uses them even when they cannot be
   * written to disk (said in the log): nothing for the caller to handle.
   */
  async savePrefs(prefs: Prefs) {
    this.settings = { ...this.settings, prefs };
    await invoke('save_prefs', { prefs }).catch((e) => console.error('saving the preferences failed:', e));
  }

  managedStatus(): Promise<ManagedStatus> {
    return invoke<ManagedStatus>('managed_status');
  }

  /** Start, stop or restart the built-in WeeChat, or (`enable`, `disable`) have it start at
   *  login. Its connection is closed before a stop (else Blether would start it again to
   *  reconnect) and opened again after a start. */
  async managedService(action: 'start' | 'stop' | 'restart' | 'enable' | 'disable', profileId: string | null = null): Promise<ManagedStatus> {
    if (action === 'stop' && profileId && this.conns.some((c) => c.profileId === profileId)) await this.disconnect(profileId);
    const status = await invoke<ManagedStatus>('managed_service', { action });
    if (action === 'start' && profileId && !this.conns.some((c) => c.profileId === profileId)) await this.connect(profileId);
    return status;
  }

  /** The last lines of the built-in WeeChat's journal. */
  managedLog(): Promise<string> {
    return invoke<string>('managed_log');
  }

  async managedSetup(autostart: boolean): Promise<Profile> {
    const p = await invoke<Profile>('managed_setup', { autostart });
    const profiles = this.settings.profiles.filter((x) => x.id !== p.id);
    this.settings = { ...this.settings, profiles: [...profiles, p] };
    return p;
  }
}

/** The search panel's form (G15). `since` is a date input's value (yyyy-mm-dd) or empty. */
export interface SearchForm {
  text: string;
  /** Every buffer, or only the current one. */
  all: boolean;
  /** With `all`, the buffers of every connection, not only the current buffer's. */
  allConnections: boolean;
  matchCase: boolean;
  nick: string;
  mentionsOnly: boolean;
  since: string;
}

/** A line to bring into view (`lineId` null: found by date and text). */
export interface Reveal {
  bufferId: number;
  lineId: number | null;
  date: number;
  text: string;
}

/** The choices of the paste sheet; the composer that asked carries them out. */
export interface PasteAsk extends PasteCheck {
  send: () => void;
  cancel: () => void;
  /** Upload the pasted part and put the link in its place (when `offerUpload`). */
  upload: () => void;
}

/** A question before a destructive action (ConfirmDialog). */
export interface Ask {
  title: string;
  message: string;
  confirmLabel: string;
  danger?: boolean;
  field?: { label: string; value?: string; placeholder?: string };
  onConfirm: (value?: string) => void;
}

/** Settings from Rust, with the defaults of fields an older file may lack. */
function withDefaults(s: Settings): Settings {
  return {
    ...s,
    open_profiles: s.open_profiles ?? [],
    prefs: { ...DEFAULT_PREFS, ...s.prefs },
    last_buffer: s.last_buffer ?? {},
    pins: s.pins ?? {},
    media_overrides: s.media_overrides ?? {},
    notify_overrides: s.notify_overrides ?? {},
    mentions_seen: s.mentions_seen ?? {},
    watch: s.watch ?? {},
  };
}

/** Mentions or saved lines, oldest first. */
function byDate(list: Mention[]): Mention[] {
  return [...list].sort((a, b) => a.date - b.date);
}

export const app = new AppState();

// Drafts typed in the last second are written before the page goes.
if (typeof addEventListener === 'function') addEventListener('pagehide', () => app.flushDrafts());
