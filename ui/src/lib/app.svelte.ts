// Reactive application state (Svelte 5 runes) bridging the Tauri core and the UI.

import { Channel, invoke } from '@tauri-apps/api/core';
import { tick } from 'svelte';
import type { MenuEntry } from '../components/ContextMenu.svelte';
import { announcement, isPinned, isWeechatPinned, linkLabel, mentionItems, mentionsSince, plain, serverMatches, type PasteCheck } from './format';
import { ASKS, ignoreMask, ircCommand, NICK_LABELS, nickMenu, onlyLink, quoteText, type NickAction } from './menus';
import { findHits } from './find';
import { layout } from './layout.svelte';
import { closePane, focusPane, openBeside, type Panes } from './split';
import { look, tuningOf, type Look, type Tuned } from './looks';
import { ANDROID } from './platform';
import { applyDeltas, emptyStore, type BufferState, type Store } from './store';
import type { BufferMeta, Completion, ConnectionInfo, Delta, ImportProfile, IrcLink, LineView, IrcSetupForm, ManagedStatus, Mention, NotifyOverride, Prefs, SearchResults, Prepared, Profile, SecurePrompt, Settings, SshPrompt, Status, Target, UiEvent } from './types';

const IDLE: Status = { state: 'idle', profile_id: null, message: null, retry_in_ms: null, problem: null, weechat_version: null, reason: null, latency_ms: null, offline_history: false };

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

class AppState {
  store = $state.raw<Store>(emptyStore());
  status = $state<Status>(IDLE);
  settings = $state<Settings>({ version: 0, profiles: [], last_profile: null, prefs: DEFAULT_PREFS, last_buffer: {}, pins: {}, media_overrides: {}, notify_overrides: {}, mentions_seen: {}, watch: {} });
  current = $state<number | null>(null);
  /** What the main area shows: the selected buffer, or the Mentions view (G16). */
  view = $state<'buffer' | 'mentions'>('buffer');
  /** A line to bring into view and flash in its buffer (consumed by its Timeline). */
  reveal = $state<Reveal | null>(null);
  /** The mention history of the connected profile (mentions.jsonl), oldest first. */
  mentionHistory = $state<Mention[]>([]);
  private mentionsProfile: string | null = null;
  /** Rows of the Mentions view: the history and what the loaded buffers hold. */
  mentions = $derived(mentionItems(this.mentionHistory, Object.values(this.store.mentions).flat(), Object.values(this.store.buffers).map((b) => b.meta), Date.now()));
  /** The Mentions view's list: mentions, or the saved messages. */
  mentionsTab = $state<'mentions' | 'saved'>('mentions');
  /** The saved messages of the connected profile (saved.jsonl), oldest first. */
  saved = $state<Mention[]>([]);
  /** Rows of the Saved list: the saved lines, with their buffers in this session. */
  savedItems = $derived(mentionItems(this.saved, [], Object.values(this.store.buffers).map((b) => b.meta), Date.now()));
  /** Read marker (line id) shown in the current buffer. */
  marker = $state<number | null>(null);
  /** SSH password/passphrase questions waiting for the user, oldest first. */
  sshPrompts = $state<SshPrompt[]>([]);
  /** WeeChat's secured data is still encrypted: its passphrase is asked for. */
  securePrompt = $state<SecurePrompt | null>(null);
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
  /** Unsent text and sent lines of the current profile, by buffer full name (names survive
   *  WeeChat restarts). Kept in drafts.json when `keep_drafts` is on. */
  drafts = new Map<string, string>();
  history = new Map<string, string[]>();
  /** Bumped when saved drafts arrive, so an empty composer picks its draft up. */
  draftsLoaded = $state(0);
  private draftsProfile: string | null = null;
  private draftsTimer: ReturnType<typeof setTimeout> | undefined;

  /** Round trip of the last keepalive ping (ms), while connected. */
  get latency(): number | null {
    return this.status.state === 'connected' ? (this.status.latency_ms ?? null) : null;
  }

  get prefs(): Prefs {
    return this.settings.prefs;
  }

  /** Buffers in WeeChat order, without those hidden in WeeChat. */
  get metas(): BufferMeta[] {
    return this.allMetas.filter((m) => !m.hidden);
  }

  /** Every buffer in WeeChat order, hidden ones included. */
  get allMetas(): BufferMeta[] {
    return this.store.order.map((id) => this.store.buffers[id]?.meta).filter((m): m is BufferMeta => !!m);
  }

  get buffer(): BufferState | null {
    return this.current !== null ? (this.store.buffers[this.current] ?? null) : null;
  }

  get connected(): boolean {
    return (
      this.status.state === 'connected' ||
      ((this.status.state === 'reconnecting' || !!this.status.offline_history) && this.store.order.length > 0)
    );
  }

  get profile(): Profile | null {
    return this.settings.profiles.find((p) => p.id === this.status.profile_id) ?? null;
  }

  async init() {
    const channel = new Channel<UiEvent>();
    channel.onmessage = (e) => this.onEvent(e);
    const info = await invoke<{ status: Status; settings: Settings; irc_link: IrcLink | null; sandboxed: boolean }>('attach', { channel });
    this.settings = withDefaults(info.settings);
    this.sandboxed = info.sandboxed;
    this.attached = true;
    if (info.irc_link) this.openIrcLink(info.irc_link);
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
    if (this.status.state === 'reconnecting') this.retryNow().catch(() => {});
  }

  private onEvent(e: UiEvent) {
    switch (e.kind) {
      case 'status':
        this.status = e.status;
        if (e.status.profile_id && e.status.profile_id !== this.draftsProfile) this.loadDrafts(e.status.profile_id);
        if (e.status.profile_id && e.status.profile_id !== this.mentionsProfile) {
          this.loadMentions();
          this.loadSaved();
        }
        break;
      case 'deltas':
        this.onDeltas(e.deltas);
        if (this.pendingOpen && this.store.buffers[this.pendingOpen.buffer_id]) this.openFromNotification(this.pendingOpen);
        break;
      case 'ssh_prompt':
        if (!this.sshPrompts.some((p) => p.id === e.prompt.id)) this.sshPrompts = [...this.sshPrompts, e.prompt];
        break;
      case 'ssh_prompt_done':
        this.sshPrompts = this.sshPrompts.filter((p) => p.id !== e.id);
        break;
      case 'secure_prompt':
        this.securePrompt = e.prompt;
        break;
      case 'secure_prompt_done':
        if (this.securePrompt?.id === e.id) this.securePrompt = null;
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
  async answerSshPrompt(id: number, secret: string | null, save: boolean) {
    this.sshPrompts = this.sshPrompts.filter((p) => p.id !== id);
    await invoke('answer_ssh_prompt', { id, secret, save });
  }

  /** Answer the pop-up for WeeChat's `/secure` passphrase; `null` is "Not now". Throws when
   *  WeeChat does not take it (the pop-up stays). */
  async answerSecurePrompt(id: number, passphrase: string | null, save: boolean) {
    await invoke('answer_secure_prompt', { id, passphrase, save });
    if (this.securePrompt?.id === id) this.securePrompt = null;
  }

  /** Forget the `/secure` passphrase saved for a profile. */
  async forgetSecurePassphrase(id: string) {
    const saved = await invoke<Profile>('forget_secure_passphrase', { id });
    this.settings = { ...this.settings, profiles: this.settings.profiles.map((p) => (p.id === saved.id ? saved : p)) };
    return saved;
  }

  /** Apply a batch of deltas and publish the store once; then react to each, in order. */
  private onDeltas(deltas: Delta[]) {
    // Buffer ids change when WeeChat restarts: remember the shown buffer by name.
    const shownName = this.current !== null ? this.store.buffers[this.current]?.meta.name : undefined;
    this.store = applyDeltas(this.store, deltas);
    for (const d of deltas) this.afterDelta(d, shownName);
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

  private afterDelta(d: Delta, shownName: string | undefined) {
    if (d.type === 'reset' && this.pendingLink && d.buffers.length) {
      const link = this.pendingLink;
      this.pendingLink = null;
      queueMicrotask(() => this.openIrcLink(link));
    }
    if (d.type === 'reset') {
      this.offerIrcSetup();
      if (this.current === null || !this.store.buffers[this.current]) {
        const byName = (name: string | undefined) => (name ? this.metas.find((m) => m.name === name) : undefined);
        const profile = this.status.profile_id;
        const last = this.prefs.restore_last_buffer && profile ? byName(this.settings.last_buffer[profile]) : undefined;
        const first = byName(shownName) ?? last ?? this.metas.find((m) => m.kind === 'channel') ?? this.metas[0];
        if (first) this.select(first.id);
        else this.current = null;
      } else {
        this.notifyView();
      }
    } else if (d.type === 'buffer_opened' && this.pendingJoin && d.buffer.meta.name.toLowerCase() === this.pendingJoin.name) {
      if (Date.now() < this.pendingJoin.until) this.select(d.buffer.meta.id);
      this.pendingJoin = null;
    } else if (d.type === 'line_added' && this.ircSetup?.waiting && d.line.tags.includes('irc_001')) {
      const meta = this.store.buffers[d.buffer_id]?.meta;
      if (meta?.name === this.ircSetup.waiting) {
        this.ircSetup = null;
        this.select(d.buffer_id);
        this.markOnboarded();
      }
    } else if (d.type === 'buffer_closed' && d.buffer_id === this.current) {
      const next = this.metas[0];
      this.current = null;
      if (next) this.select(next.id);
    }
  }

  private setFocused(f: boolean) {
    if (this.focused === f) return;
    this.focused = f;
    this.notifyView();
  }

  /** Tell the core what is shown: the buffer, and in a split view the other pane's. */
  notifyView() {
    // While the Mentions view is shown, no buffer is being read.
    const beside = this.splitBuffer ? this.split : null;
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

  // ---- "Set up your IRC" for This computer (G18) ----

  /** The setup dialog: open, sending, or waiting for the server's welcome (its buffer name). */
  ircSetup = $state<{ waiting: string | null; error: string | null; slow: boolean } | null>(null);
  private ircSetupTimer: ReturnType<typeof setTimeout> | undefined;

  /** After syncing a managed profile not set up yet: offer the setup, unless WeeChat already
   *  has an IRC network (set up before this existed, or by hand). */
  private offerIrcSetup() {
    const p = this.profile;
    if (!p || p.target.type !== 'managed' || p.onboarded || this.ircSetup) return;
    if (this.allMetas.some((m) => m.plugin === 'irc' && m.kind === 'server')) this.markOnboarded();
    else this.ircSetup = { waiting: null, error: null, slow: false };
  }

  /** The shares list (closing Settings, from where it can be opened). */
  openShares() {
    this.settingsOpen = false;
    this.sharesOpen = true;
  }

  openIrcSetup() {
    this.settingsOpen = false;
    this.ircSetup = { waiting: null, error: null, slow: false };
  }

  /** Close (and with `skip`, don't offer again). */
  closeIrcSetup(skip: boolean) {
    clearTimeout(this.ircSetupTimer);
    this.ircSetup = null;
    if (skip) this.markOnboarded();
  }

  async runIrcSetup(form: IrcSetupForm) {
    if (!this.ircSetup) return;
    this.ircSetup = { waiting: null, error: null, slow: false };
    try {
      const server = await invoke<string>('setup_irc', { form });
      if (!this.ircSetup) return;
      this.ircSetup = { waiting: server, error: null, slow: false };
      clearTimeout(this.ircSetupTimer);
      // WeeChat's own errors (nick in use, sign-in refused) are printed in the server buffer.
      this.ircSetupTimer = setTimeout(() => {
        if (this.ircSetup?.waiting) this.ircSetup = { ...this.ircSetup, slow: true };
      }, 20_000);
    } catch (e) {
      if (this.ircSetup) this.ircSetup = { waiting: null, error: String(e), slow: false };
    }
  }

  /** Show the server buffer the setup is waiting for (and leave the dialog). */
  showIrcSetupServer() {
    const name = this.ircSetup?.waiting;
    const m = name ? this.allMetas.find((b) => b.name === name) : undefined;
    this.closeIrcSetup(true);
    if (m) this.select(m.id);
  }

  async markOnboarded() {
    const p = this.profile;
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

  /** Back on every server. */
  async back() {
    const server = this.away[0];
    if (server) await this.command(server.bufferId, '/away -all');
  }

  /** The words that mention the user besides the nick (WeeChat's `weechat.look.highlight`). */
  highlightWords(): Promise<string[]> {
    return invoke<string[]>('highlight_words');
  }

  setHighlightWords(words: string[]): Promise<void> {
    return invoke('set_highlight_words', { words });
  }

  get watchList(): string[] {
    const p = this.status.profile_id;
    return (p ? this.settings.watch[p] : undefined) ?? [];
  }

  isWatched(nick: string): boolean {
    const n = nick.toLowerCase();
    return this.watchList.some((w) => w.toLowerCase() === n);
  }

  async setWatched(nick: string, on: boolean) {
    const profileId = this.status.profile_id;
    if (!profileId) return;
    const others = this.watchList.filter((w) => w.toLowerCase() !== nick.toLowerCase());
    const nicks = on ? [...others, nick] : others;
    this.settings = { ...this.settings, watch: { ...this.settings.watch, [profileId]: nicks } };
    await invoke('set_watch', { profileId, nicks });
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
  searchForm = $state<SearchForm>({ text: '', all: false, matchCase: false, nick: '', mentionsOnly: false, since: '' });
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
    const bufferIds = f.all ? this.allMetas.map((m) => m.id) : [this.current];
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

  /** When the Mentions view was last opened (ms), for the connected profile. */
  get mentionsSeen(): number {
    const p = this.status.profile_id;
    return (p ? this.settings.mentions_seen[p] : 0) ?? 0;
  }

  /** Mentions since the view was last opened. */
  get newMentions(): number {
    return mentionsSince(this.mentions, this.mentionsSeen);
  }

  async loadMentions() {
    const profileId = this.status.profile_id;
    if (!profileId) return;
    this.mentionsProfile = profileId;
    try {
      this.mentionHistory = await invoke<Mention[]>('mentions', { profileId });
    } catch {
      this.mentionHistory = [];
    }
  }

  async loadSaved() {
    const profileId = this.status.profile_id;
    if (!profileId) return;
    try {
      this.saved = await invoke<Mention[]>('saved_lines', { profileId });
    } catch {
      this.saved = [];
    }
  }

  /** The saved message that is this line, if it is saved (by buffer, date and text). */
  savedLine(meta: BufferMeta, line: LineView): Mention | undefined {
    const text = plain(line.message);
    return this.saved.find((s) => s.buffer === meta.name && Math.abs(s.date - line.date) < 1000 && s.text === text);
  }

  /** Save a line to come back to, or unsave it. */
  async toggleSaved(meta: BufferMeta, line: LineView) {
    const profile = this.status.profile_id;
    if (!profile) return;
    const saved = this.savedLine(meta, line);
    const entry: Mention = saved ?? { profile, date: line.date, buffer: meta.name, label: meta.label, line_id: line.id, nick: line.nick, text: plain(line.message) };
    await invoke(saved ? 'unsave_line' : 'save_line', { line: entry });
    await this.loadSaved();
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

  /** What the Mentions view lists now counts as seen. */
  markMentionsSeen() {
    const profileId = this.status.profile_id;
    if (!profileId) return;
    const date = Date.now();
    this.settings = { ...this.settings, mentions_seen: { ...this.settings.mentions_seen, [profileId]: date } };
    invoke('set_mentions_seen', { profileId, date }).catch(() => {});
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

  async clearMentionHistory() {
    const profileId = this.status.profile_id;
    if (!profileId) return;
    await invoke('clear_mentions', { profileId });
    this.mentionHistory = [];
  }

  /** Open a buffer at a line (from the Mentions view or a search result). */
  openAt(bufferId: number, line: { lineId: number | null; date: number; text: string }) {
    this.reveal = { bufferId, ...line };
    this.select(bufferId);
  }

  select(id: number) {
    // Shown in the other pane of a split: typed in there.
    if (id === this.split && this.splitBuffer) {
      this.view = 'buffer';
      return this.focusPane(id);
    }
    if (id === this.split) this.split = null;
    const prev = this.current;
    this.leaving(prev);
    const b = this.store.buffers[id];
    if (!b) return;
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

  async send(text: string) {
    if (this.current === null) return;
    const name = this.store.buffers[this.current]?.meta.name;
    if (name) {
      const h = this.history.get(name) ?? [];
      if (h[h.length - 1] !== text) h.push(text);
      this.history.set(name, h.slice(-200));
      this.drafts.delete(name);
      this.persistDrafts();
    }
    await invoke('send_input', { bufferId: this.current, text });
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
    return nickMenu(meta, this.isWatched(nick)).map((a): MenuEntry => (a === '|' ? { separator: true } : this.nickItem(meta, nick, a, tags)));
  }

  private nickItem(meta: BufferMeta, nick: string, action: NickAction, tags: readonly string[]): MenuEntry {
    const run = (opts: { reason?: string; mask?: string } = {}) => {
      const cmd = ircCommand(action, nick, { ...opts, server: meta.server });
      if (cmd) this.command(meta.id, cmd).catch(() => {});
    };
    const item = { id: `nick-${action}`, label: NICK_LABELS[action], danger: ASKS.has(action) };
    if (action === 'mention') return { ...item, onSelect: () => (this.current === meta.id ? this.insert(nick) : undefined) };
    if (action === 'query') return { ...item, onSelect: () => this.openQuery(meta, nick).catch(() => {}) };
    if (action === 'watch' || action === 'unwatch') return { ...item, icon: 'eye', onSelect: () => this.setWatched(nick, action === 'watch').catch(() => {}) };
    if (action === 'whois') {
      // WeeChat prints the answer in the server buffer: show it there.
      return {
        ...item,
        onSelect: () => {
          run();
          const srv = this.metas.find((m) => m.plugin === 'irc' && m.kind === 'server' && m.server === meta.server);
          if (srv) this.select(srv.id);
        },
      };
    }
    if (!ASKS.has(action)) return { ...item, onSelect: () => run() };
    if (action === 'ignore') {
      const mask = ignoreMask(nick, tags);
      return {
        ...item,
        onSelect: () =>
          (this.ask = {
            title: `Ignore ${nick}?`,
            message: `WeeChat will hide what ${mask} says${meta.server ? ` on ${meta.server}` : ''}. To undo it, run /ignore list, then /ignore del with the ignore's number.`,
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
    if (this.status.profile_id) {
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

  /** Keep a buffer's unsent input (none when empty), by its full name. */
  setDraft(name: string, text: string) {
    if ((this.drafts.get(name) ?? '') === (text.trim() ? text : '')) return;
    if (text.trim()) this.drafts.set(name, text);
    else this.drafts.delete(name);
    this.persistDrafts();
  }

  /** Saved drafts and sent lines of a profile (after a restart, or switching profiles). */
  private async loadDrafts(profileId: string) {
    this.draftsProfile = profileId;
    this.drafts.clear();
    this.history.clear();
    let stored: Record<string, { draft?: string; history?: string[] }> = {};
    try {
      stored = await invoke('drafts', { profileId });
    } catch {
      return;
    }
    if (this.draftsProfile !== profileId) return;
    for (const [name, e] of Object.entries(stored)) {
      if (e.draft && !this.drafts.has(name)) this.drafts.set(name, e.draft);
      if (e.history?.length && !this.history.has(name)) this.history.set(name, e.history);
    }
    this.draftsLoaded++;
  }

  /** Write drafts and sent lines a second after the last change (drafts.json). */
  private persistDrafts() {
    const profileId = this.draftsProfile;
    if (!profileId || !this.prefs.keep_drafts) return;
    clearTimeout(this.draftsTimer);
    this.draftsTimer = setTimeout(() => {
      if (this.draftsProfile !== profileId) return;
      const entries: Record<string, { draft?: string; history?: string[] }> = {};
      for (const [name, draft] of this.drafts) entries[name] = { draft };
      for (const [name, history] of this.history) entries[name] = { ...entries[name], history };
      invoke('save_drafts', { profileId, entries }).catch(() => {});
    }, 1000);
  }

  /** Remove drafts.json (what is typed in this session stays). */
  async deleteSavedDrafts() {
    clearTimeout(this.draftsTimer);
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
    const bytes = new TextEncoder().encode(text);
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
    this.upload = { ...u, busy: true, error: null };
    try {
      const { link } = await invoke<{ link: string; ident: string }>('upload_start', { id: u.file.id });
      this.upload = null;
      if (this.prefs.upload_auto_send && this.current !== null) await this.send(link);
      else this.insert(link, true);
    } catch (e) {
      this.upload = { ...u, busy: false, error: String(e) };
    }
  }

  cancelUpload() {
    const id = this.upload?.file.id;
    const restore = this.upload?.restore;
    this.upload = null;
    restore?.();
    if (id) invoke('upload_cancel', { id }).catch(() => {});
  }

  // ---- channel links ----

  /** A channel joined from a link: selected when its buffer opens (within 15 s). */
  private pendingJoin: { name: string; until: number } | null = null;

  /** Open an IRC channel from a link: select its buffer, or join it on that server. */
  async openChannel(server: string, channel: string) {
    const name = `irc.${server}.${channel}`.toLowerCase();
    const open = this.metas.find((m) => m.name.toLowerCase() === name);
    if (open) return this.select(open.id);
    const srv = this.metas.find((m) => m.plugin === 'irc' && m.kind === 'server' && m.server === server);
    if (!srv) return;
    this.pendingJoin = { name, until: Date.now() + 15_000 };
    await invoke('send_input', { bufferId: srv.id, text: `/join ${channel}` });
  }

  /** Fetch the lines shown again for what WeeChat's filters hide now (changed elsewhere). */
  refreshFilters() {
    invoke('refresh_filters').catch(() => {});
  }

  /** A private chat with `nick` on `meta`'s server: selected if open, else opened with
   *  `/query` (on `meta`) and selected when its buffer opens. */
  async openQuery(meta: BufferMeta, nick: string) {
    const name = `irc.${meta.server}.${nick}`.toLowerCase();
    const open = this.metas.find((m) => m.name.toLowerCase() === name);
    if (open) return this.select(open.id);
    this.pendingJoin = { name, until: Date.now() + 15_000 };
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
      id: `link-server-${m.server}`,
      label: `${link.channels.length ? `Join ${link.channels.join(', ')}` : 'Open'} on ${m.server}`,
      icon: 'server',
      onSelect: () => this.joinLink(m, link),
    }));
    this.menu = { x: window.innerWidth / 2 - 120, y: window.innerHeight / 3, label: `Open ${linkLabel(link)}`, items };
  }

  private async joinLink(server: BufferMeta, link: IrcLink) {
    const [first, ...rest] = link.channels;
    if (!first) return this.select(server.id);
    for (const c of rest) await this.openChannel(server.server!, c);
    await this.openChannel(server.server!, first);
  }

  // ---- media previews ----

  /** Previews shown (true) or hidden by the user, per line and link, for the session. */
  embedShown = new Map<string, boolean>();

  /** The buffer's override: previews on/off there, or `null` for the global setting. */
  mediaOverride(name: string): boolean | null {
    const p = this.status.profile_id;
    return (p ? this.settings.media_overrides[p]?.[name] : undefined) ?? null;
  }

  /** Preview mode in a buffer, with its override applied. */
  previewMode(name: string): Prefs['media_previews'] {
    const over = this.mediaOverride(name);
    if (over === false) return 'off';
    if (over === true && this.prefs.media_previews === 'off') return 'click';
    return this.prefs.media_previews;
  }

  /** Notifications in a buffer (by full name) of the connected profile: muted, always, or as in settings (null). */
  notifyOverride(name: string): NotifyOverride | null {
    const p = this.status.profile_id;
    return (p ? this.settings.notify_overrides[p]?.[name] : undefined) ?? null;
  }
  async setNotifyOverride(name: string, value: NotifyOverride | null) {
    const profileId = this.status.profile_id;
    if (!profileId) return;
    const mine = { ...(this.settings.notify_overrides[profileId] ?? {}) };
    if (value === null) delete mine[name];
    else mine[name] = value;
    this.settings = { ...this.settings, notify_overrides: { ...this.settings.notify_overrides, [profileId]: mine } };
    await invoke('set_notify_override', { profileId, buffer: name, value });
  }
  async setMediaOverride(name: string, on: boolean | null) {
    const profileId = this.status.profile_id;
    if (!profileId) return;
    const mine = { ...(this.settings.media_overrides[profileId] ?? {}) };
    if (on === null) delete mine[name];
    else mine[name] = on;
    this.settings = { ...this.settings, media_overrides: { ...this.settings.media_overrides, [profileId]: mine } };
    await invoke('set_media_override', { profileId, buffer: name, on });
  }

  /** Up1 servers whose links are previewed (decrypted by Blether). */
  get up1Servers(): string[] {
    return [this.prefs.upload_up1_server, 'https://share.riseup.net/'];
  }

  // ---- pinned buffers ----

  /** Full names of the buffers pinned in Blether for the current profile. */
  get pins(): Set<string> {
    const p = this.status.profile_id;
    return new Set(p ? (this.settings.pins[p] ?? []) : []);
  }

  isPinned(m: BufferMeta): boolean {
    return isPinned(m, { pins: this.pins, respectWeechatPinned: this.prefs.respect_weechat_pinned });
  }

  async setPinned(name: string, on: boolean) {
    const profileId = this.status.profile_id;
    if (!profileId) return;
    const current = this.settings.pins[profileId] ?? [];
    const names = on ? [...current.filter((n) => n !== name), name] : current.filter((n) => n !== name);
    this.settings = { ...this.settings, pins: { ...this.settings.pins, [profileId]: names } };
    await invoke('set_pins', { profileId, names });
  }

  /** A buffer being unpinned that is also pinned by WeeChat's variable (asks what to do). */
  unpinAsk = $state<BufferMeta | null>(null);

  async togglePin(m: BufferMeta) {
    if (!this.isPinned(m)) return this.setPinned(m.name, true);
    if (this.pins.has(m.name)) await this.setPinned(m.name, false);
    if (this.prefs.respect_weechat_pinned && isWeechatPinned(m)) this.unpinAsk = m;
  }

  /** Remove WeeChat's `pinned` local variable (Glowing Bear's pin) from a buffer. */
  async removeWeechatPin(id: number) {
    await invoke('send_input', { bufferId: id, text: '/buffer set localvar_del_pinned' });
  }

  // ---- connection management ----

  async connect(profileId: string, opts: { totpCode?: string; password?: string } = {}) {
    this.connectOpen = false;
    await invoke('connect', { profileId, totpCode: opts.totpCode ?? null, password: opts.password ?? null });
  }

  /** Versions and scripts of the connected WeeChat. */
  connectionInfo(): Promise<ConnectionInfo> {
    return invoke<ConnectionInfo>('connection_info');
  }

  /** Reconnecting: try again now instead of waiting. */
  async retryNow() {
    await invoke('retry_now');
  }

  /** Mark every buffer read (and WeeChat's too, when read state is synced). */
  async markAllRead() {
    await invoke('mark_all_read');
  }

  async disconnect() {
    await invoke('disconnect');
    this.current = null;
  }

  async saveProfile(
    profile: { id?: string; name: string; target: Target; remember_password: boolean },
    password: string | null,
    totpSecret: string | null,
    forgetSshSecret = false,
  ): Promise<Profile> {
    const saved = await invoke<Profile>('save_profile', { profile, password, totpSecret, forgetSshSecret });
    const profiles = this.settings.profiles.filter((p) => p.id !== saved.id);
    this.settings = { ...this.settings, profiles: [...profiles, saved] };
    return saved;
  }

  async deleteProfile(id: string) {
    await invoke('delete_profile', { id });
    this.settings = { ...this.settings, profiles: this.settings.profiles.filter((p) => p.id !== id) };
  }

  async trustCertificate(profileId: string, fingerprint: string) {
    const profiles = this.settings.profiles.map((p) =>
      p.id === profileId && p.target.type === 'remote' ? { ...p, target: { ...p.target, pinned_cert: fingerprint } } : p,
    );
    this.settings = { ...this.settings, profiles };
    await invoke('trust_certificate', { profileId, fingerprint });
  }

  /** Write the settings to a file, without secrets (G22). */
  exportSettings(path: string): Promise<void> {
    return invoke('export_settings', { path });
  }

  /** The profiles of a settings file to import, and which exist here. */
  importPreview(path: string): Promise<ImportProfile[]> {
    return invoke<ImportProfile[]>('import_preview', { path });
  }

  /** Import a settings file: new profiles added, `replace` ones replaced, the preferences too when `prefs`. */
  async importSettings(path: string, replace: string[], prefs: boolean) {
    const settings = await invoke<Settings>('import_settings', { path, replace, prefs });
    this.settings = withDefaults(settings);
  }

  async savePrefs(prefs: Prefs) {
    this.settings = { ...this.settings, prefs };
    await invoke('save_prefs', { prefs });
  }

  managedStatus(): Promise<ManagedStatus> {
    return invoke<ManagedStatus>('managed_status');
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
    prefs: { ...DEFAULT_PREFS, ...s.prefs },
    last_buffer: s.last_buffer ?? {},
    pins: s.pins ?? {},
    media_overrides: s.media_overrides ?? {},
    notify_overrides: s.notify_overrides ?? {},
    mentions_seen: s.mentions_seen ?? {},
    watch: s.watch ?? {},
  };
}

export const app = new AppState();
