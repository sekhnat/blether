// Reactive application state (Svelte 5 runes) bridging the Tauri core and the UI.

import { Channel, invoke } from '@tauri-apps/api/core';
import { isPinned, isWeechatPinned } from './format';
import { look, tuningOf, type Look, type Tuned } from './looks';
import { applyDelta, emptyStore, type BufferState, type Store } from './store';
import type { BufferMeta, Completion, ConnectionInfo, Delta, ManagedStatus, Prefs, Prepared, Profile, Settings, SshPrompt, Status, Target, UiEvent } from './types';

const IDLE: Status = { state: 'idle', profile_id: null, message: null, retry_in_ms: null, problem: null, weechat_version: null, reason: null, latency_ms: null };

export const DEFAULT_PREFS: Prefs = {
  theme: 'system',
  theme_accents: {},
  cyber_accent: 'acid',
  theme_tuning: {},
  layout: 'cozy',
  notifications: true,
  show_join_part: true,
  show_nicklist: true,
  close_to_tray: false,
  close_to_tray_asked: false,
  font_scale: 1,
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
  sound: 'off',
  sound_file: null,
  sound_when_focused: false,
  font_family: '',
  mono_font_family: '',
  custom_css: false,
  link_channels: true,
  colour_swatches: true,
  math: false,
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
  settings = $state<Settings>({ version: 0, profiles: [], last_profile: null, prefs: DEFAULT_PREFS, last_buffer: {}, pins: {}, media_overrides: {} });
  current = $state<number | null>(null);
  /** Read marker (line id) shown in the current buffer. */
  marker = $state<number | null>(null);
  /** SSH password/passphrase questions waiting for the user, oldest first. */
  sshPrompts = $state<SshPrompt[]>([]);
  /** The window is being closed for the first time: ask about keeping it in the tray. */
  closeAsk = $state(false);
  focused = $state(true);
  attached = $state(false);

  switcherOpen = $state(false);
  settingsOpen = $state(false);
  /** Show the connection manager even while connected. */
  connectOpen = $state(false);
  /** Text to insert into the composer (consumed by it): a mention (`nick: `) or, raw, as is. */
  insertRequest = $state<{ bufferId: number; text: string; raw?: boolean } | null>(null);
  /** A file waiting for the upload sheet (lazy-loaded) or being uploaded. */
  upload = $state<{ file: Prepared; busy: boolean; error: string | null } | null>(null);

  private readMarkers = new Map<number, number>();
  drafts = new Map<number, string>();
  history = new Map<number, string[]>();

  /** Round trip of the last keepalive ping (ms), while connected. */
  get latency(): number | null {
    return this.status.state === 'connected' ? (this.status.latency_ms ?? null) : null;
  }

  get prefs(): Prefs {
    return this.settings.prefs;
  }

  get metas(): BufferMeta[] {
    return this.store.order.map((id) => this.store.buffers[id]?.meta).filter((m): m is BufferMeta => !!m && !m.hidden);
  }

  get buffer(): BufferState | null {
    return this.current !== null ? (this.store.buffers[this.current] ?? null) : null;
  }

  get connected(): boolean {
    return this.status.state === 'connected' || (this.status.state === 'reconnecting' && this.store.order.length > 0);
  }

  get profile(): Profile | null {
    return this.settings.profiles.find((p) => p.id === this.status.profile_id) ?? null;
  }

  async init() {
    const channel = new Channel<UiEvent>();
    channel.onmessage = (e) => this.onEvent(e);
    const info = await invoke<{ status: Status; settings: Settings }>('attach', { channel });
    this.settings = { ...info.settings, prefs: { ...DEFAULT_PREFS, ...info.settings.prefs }, last_buffer: info.settings.last_buffer ?? {}, pins: info.settings.pins ?? {}, media_overrides: info.settings.media_overrides ?? {} };
    this.attached = true;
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
  }

  private onEvent(e: UiEvent) {
    switch (e.kind) {
      case 'status':
        this.status = e.status;
        break;
      case 'delta':
        this.onDelta(e.delta);
        break;
      case 'ssh_prompt':
        if (!this.sshPrompts.some((p) => p.id === e.prompt.id)) this.sshPrompts = [...this.sshPrompts, e.prompt];
        break;
      case 'ssh_prompt_done':
        this.sshPrompts = this.sshPrompts.filter((p) => p.id !== e.id);
        break;
      case 'close_ask':
        this.closeAsk = true;
        break;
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

  private onDelta(d: Delta) {
    // Buffer ids change when WeeChat restarts: remember the shown buffer by name.
    const shownName = d.type === 'reset' && this.current !== null ? this.store.buffers[this.current]?.meta.name : undefined;
    this.store = applyDelta(this.store, d);
    if (d.type === 'reset') {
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

  private notifyView() {
    invoke('set_view', { bufferId: this.current, focused: this.focused }).catch(() => {});
  }

  select(id: number) {
    const prev = this.current;
    if (prev !== null) {
      const lines = this.store.buffers[prev]?.lines;
      const last = lines?.[lines.length - 1];
      if (last) this.readMarkers.set(prev, last.id);
    }
    const b = this.store.buffers[id];
    if (!b) return;
    this.current = id;
    const marker = this.readMarkers.get(id) ?? b.meta.last_read_line_id;
    const last = b.lines[b.lines.length - 1];
    this.marker = last && marker >= 0 && last.id > marker ? marker : null;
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
    const h = this.history.get(this.current) ?? [];
    if (h[h.length - 1] !== text) h.push(text);
    this.history.set(this.current, h.slice(-200));
    await invoke('send_input', { bufferId: this.current, text });
  }

  complete(text: string, position: number): Promise<Completion> {
    return invoke<Completion>('complete', { bufferId: this.current, text, position });
  }

  async loadMore(id: number): Promise<boolean> {
    return invoke<boolean>('load_more', { bufferId: id });
  }

  /** Put text into the current buffer's composer (once: the composer consumes the request). */
  insert(text: string, raw = false) {
    if (this.current === null) return;
    this.insertRequest = { bufferId: this.current, text, raw };
  }

  /** Keep a buffer's unsent input (none when empty). */
  setDraft(id: number, text: string) {
    if (text.trim()) this.drafts.set(id, text);
    else this.drafts.delete(id);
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

  /** A dropped or chosen file. */
  async uploadPath(path: string) {
    if (!this.uploadsOn) return;
    await this.offerUpload(() => invoke<Prepared>('upload_prepare_path', { path }));
  }

  private async offerUpload(prepare: () => Promise<Prepared>) {
    if (this.upload?.busy) return;
    try {
      const file = await prepare();
      this.upload = { file, busy: false, error: null };
      if (!this.prefs.upload_confirm) await this.confirmUpload();
    } catch (e) {
      this.upload = { file: { id: '', name: 'File', size: 0, mime: '', preview: null }, busy: false, error: String(e) };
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
    this.upload = null;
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

export const app = new AppState();
